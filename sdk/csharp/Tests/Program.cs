// Plain checks without a test framework, so that there is nothing to download. Run with: dotnet run --project Tests
using System.Net;
using System.Net.WebSockets;
using System.Runtime.CompilerServices;
using System.Text.Json;
using OpenHrMonitor;

using var file = JsonDocument.Parse(File.ReadAllText(Path.Combine(Here(), "../../vectors.json")));
var vectors = file.RootElement;
var frames = vectors.GetProperty("to_app").EnumerateArray().Select(one => Bytes(one.GetProperty("hex"))).ToArray();
var failures = 0;

FramesMeanWhatTheServerSays();
NonsenseIsSkipped();
await ABrokenLineComesBack();
Console.WriteLine(failures == 0 ? "All fine." : $"{failures} checks failed.");
return failures;

void FramesMeanWhatTheServerSays()
{
    var decoder = new Decoder();
    foreach (var one in vectors.GetProperty("to_app").EnumerateArray())
    {
        var data = Bytes(one.GetProperty("hex"));
        var (wanted, got) = (one.GetProperty("message"), decoder.Decode(data));
        Check(Describe(got) == Wanted(wanted), $"{Describe(got)} is not {Wanted(wanted)}");
        // Later versions may add something at the end.
        Check(Describe(decoder.Decode([.. data, 0, 0xff])) == Wanted(wanted), "additions are skipped");
        var text = one.GetProperty("base91").GetString()!;
        Check(Base91.Encode(data) == text && Base91.Decode(text).SequenceEqual(data), "Base91");
    }
    var fromApp = vectors.GetProperty("from_app").EnumerateArray().Select(one => Bytes(one.GetProperty("hex"))).ToArray();
    Check(Frames.Signal("boo").SequenceEqual(fromApp[0]) && Frames.Ping.ToArray().SequenceEqual(fromApp[1]), "frames for the server");
}

void NonsenseIsSkipped()
{
    var decoder = new Decoder();
    Check(decoder.Decode(frames[1]) is null, "a reading needs zones");
    decoder.Decode(frames[0]);
    foreach (var one in vectors.GetProperty("nonsense").EnumerateArray()) Check(decoder.Decode(Bytes(one)) is null, $"{one} is nonsense");
    foreach (var name in new[] { "", "No spaces", new string('x', 33) }) Check(Throws<ArgumentException>(() => Frames.Signal(name)), $"{name} is no name");
    Check(Throws<FormatException>(() => Base91.Decode("'")), "that is not Base91");
}

async Task ABrokenLineComesBack()
{
    using var server = new HttpListener();
    server.Prefixes.Add("http://localhost:7497/");
    server.Start();
    var heard = new List<byte[]>();
    var serving = Task.Run(async () =>
    {
        for (var visit = 0; visit < 2; visit++)
        {
            var socket = (await (await server.GetContextAsync()).AcceptWebSocketAsync(null)).WebSocket;
            foreach (var frame in frames[..2]) await socket.SendAsync(frame, WebSocketMessageType.Binary, true, default);
            var buffer = new byte[100];
            heard.Add(buffer[..(await socket.ReceiveAsync(buffer, default)).Count]);
            // Hangs up for good: this listener keeps the line open after Abort().
            await socket.CloseOutputAsync(WebSocketCloseStatus.EndpointUnavailable, null, default);
        }
    });

    var seen = new List<string>();
    using var stop = new CancellationTokenSource(TimeSpan.FromSeconds(10));
    var heart = new HeartRate("ws://localhost:7497/");
    Check(!await heart.SignalAsync("boo"), "no signals without a connection");
    heart.Connected += () => seen.Add("connected");
    heart.Received += reading =>
    {
        seen.Add($"{reading.Bpm}");
        heart.SignalAsync("boo").ContinueWith(sent => Check(sent.Result, "signal was sent"));
    };
    heart.Disconnected += () =>
    {
        seen.Add($"disconnected {heart.Latest}");
        if (seen.Count == 6) stop.Cancel();
    };
    await heart.RunAsync(stop.Token);
    await serving;
    Check(string.Join(", ", seen) == "connected, 128, disconnected , connected, 128, disconnected ", string.Join(", ", seen));
    Check(heard.Count == 2 && heard.All(frame => frame.SequenceEqual(Frames.Signal("boo"))), "the server heard both signals");
}

void Check(bool isFine, string what)
{
    if (isFine) return;
    Interlocked.Increment(ref failures);
    Console.Error.WriteLine($"FAILED: {what}");
}

static bool Throws<T>(Action action) where T : Exception
{
    try { action(); } catch (T) { return true; }
    return false;
}

static byte[] Bytes(JsonElement hex) => Convert.FromHexString(hex.GetString()!);
static string Here([CallerFilePath] string path = "") => Path.GetDirectoryName(path)!;

static string Describe(Message? message) => message switch
{
    Hello one => $"hello {one.Version} {one.Name} {one.AlertLow} {one.AlertHigh} {one.MaxHr} {string.Join(";", one.Zones.Select(zone => $"{zone.From}{zone.Color}{zone.Name}"))}",
    Reading one => $"reading {one.DeviceId} {one.Bpm} {one.Min} {one.Avg} {one.Max} {one.Percent} {one.Zone} {one.ZoneName} {one.ZoneColor} {(one.Alert == Alert.None ? "" : one.Alert.ToString().ToLowerInvariant())} {one.Age.TotalMilliseconds} {one.Hrv} {one.Battery}",
    Idle => "idle",
    AutomationEvent one => $"event {one.Name} {one.Text}",
    Problem one => $"error {one.Text}",
    Pong => "pong",
    _ => "nothing",
};

static string Wanted(JsonElement message)
{
    string Get(string key) => message.GetProperty(key).ToString();
    switch (Get("type"))
    {
        case "hello":
            var zones = message.GetProperty("zones");
            string[] from = ["0", .. zones.GetProperty("limits").EnumerateArray().Select(one => one.ToString())];
            var parts = from.Select((start, index) => $"{start}{zones.GetProperty("colors")[index]}{zones.GetProperty("names")[index]}");
            return $"hello {Get("version")} {Get("name")} {Get("alert_low")} {Get("alert_high")} {zones.GetProperty("max_hr")} {string.Join(";", parts)}";
        case "reading":
            string[] keys = ["type", "device_id", "bpm", "min", "avg", "max", "percent", "zone", "zone_name", "zone_color", "alert", "age_ms", "hrv", "battery"];
            return string.Join(" ", keys.Select(Get));
        case "event": return $"event {Get("name")} {Get("text")}";
        case "error": return $"error {Get("message")}";
        default: return Get("type");
    }
}
