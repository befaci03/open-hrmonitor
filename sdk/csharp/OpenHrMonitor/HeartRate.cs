using System.Net.WebSockets;
using System.Text;

namespace OpenHrMonitor;

/// <summary>
/// Follows a heart rate, and connects again whenever the line breaks. Events are raised one at a time, on the
/// thread that <see cref="RunAsync"/> happens to run on.
/// </summary>
public sealed class HeartRate
{
    private const int LargestMessage = 1 << 20;
    private static readonly TimeSpan PingEvery = TimeSpan.FromSeconds(15);
    private static readonly TimeSpan DeadAfter = TimeSpan.FromSeconds(40);
    private static readonly TimeSpan Patience = TimeSpan.FromSeconds(10);
    private static readonly TimeSpan FirstPause = TimeSpan.FromMilliseconds(500);
    private static readonly TimeSpan LongestPause = TimeSpan.FromSeconds(30);

    private readonly Uri _link;
    private readonly bool _text;
    private readonly SemaphoreSlim _sending = new(1, 1);
    private volatile ClientWebSocket? _socket;

    /// <param name="link">What the dashboard shows for an integration with the SDK protocol for WebSockets.</param>
    /// <param name="text">Send text instead of binary, for proxies and the like that only let text through.</param>
    public HeartRate(string link, bool text = false)
    {
        if (!Uri.TryCreate(link, UriKind.Absolute, out var uri) || uri.Scheme is not ("ws" or "wss"))
            throw new ArgumentException("Use the link of an integration with the SDK protocol for WebSockets.", nameof(link));
        _link = text ? new UriBuilder(uri) { Query = uri.Query.Length > 1 ? $"{uri.Query}&text" : "text" }.Uri : uri;
        _text = text;
    }

    /// <summary>Zones and limits. First after connecting, and again when they change.</summary>
    public event Action<Hello>? Greeted;
    /// <summary>A new heart rate.</summary>
    public event Action<Reading>? Received;
    /// <summary>Nobody is measuring anymore.</summary>
    public event Action? WentIdle;
    /// <summary>An automation sent something.</summary>
    public event Action<AutomationEvent>? Triggered;
    /// <summary>The server did not like something.</summary>
    public event Action<Problem>? Complained;
    /// <summary>The line is there.</summary>
    public event Action? Connected;
    /// <summary>The line is gone. It comes back by itself, unless you stopped.</summary>
    public event Action? Disconnected;

    /// <summary>The latest reading, or nothing while nobody is measuring.</summary>
    public Reading? Latest { get; private set; }

    /// <summary>Whether there is a connection right now.</summary>
    public bool IsConnected => _socket is not null;

    /// <summary>Stay connected until you cancel. Returns then, without throwing.</summary>
    public async Task RunAsync(CancellationToken cancellation = default)
    {
        var pause = FirstPause;
        while (!cancellation.IsCancellationRequested)
        {
            if (await FollowAsync(cancellation).ConfigureAwait(false)) pause = FirstPause;
            // Spread out, so that many apps do not come back in the same moment.
            await Task.Delay(pause * (0.75 + Random.Shared.NextDouble() / 2), cancellation)
                .ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing);
            pause = pause * 2 < LongestPause ? pause * 2 : LongestPause;
        }
    }

    /// <summary>Start the automations that wait for this signal. Returns false when there is no connection.</summary>
    public async Task<bool> SignalAsync(string name, CancellationToken cancellation = default)
    {
        var frame = Frames.Signal(name);
        return _socket is { } socket && await SendAsync(socket, frame, cancellation).ConfigureAwait(false);
    }

    private async Task<bool> SendAsync(ClientWebSocket socket, ReadOnlyMemory<byte> frame, CancellationToken cancellation)
    {
        var (data, type) = _text
            ? (Encoding.ASCII.GetBytes(Base91.Encode(frame.Span)), WebSocketMessageType.Text)
            : (frame, WebSocketMessageType.Binary);
        await _sending.WaitAsync(cancellation).ConfigureAwait(false);
        try
        {
            await socket.SendAsync(data, type, true, cancellation).ConfigureAwait(false);
            return true;
        }
        catch (Exception error) when (error is WebSocketException or ObjectDisposedException or InvalidOperationException)
        {
            return false;
        }
        finally
        {
            _sending.Release();
        }
    }

    /// <summary>Keep one connection. Tells whether the server had anything to say.</summary>
    private async Task<bool> FollowAsync(CancellationToken cancellation)
    {
        var heard = false;
        using var socket = new ClientWebSocket();
        using var over = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
        var pinging = Task.CompletedTask;
        try
        {
            over.CancelAfter(Patience);
            await socket.ConnectAsync(_link, over.Token).ConfigureAwait(false);
            _socket = socket;
            Connected?.Invoke();
            pinging = PingAsync(socket, over.Token);
            var decoder = new Decoder();
            var buffer = new byte[4096];
            while (true)
            {
                over.CancelAfter(DeadAfter);
                using var message = new MemoryStream();
                ValueWebSocketReceiveResult part;
                do
                {
                    part = await socket.ReceiveAsync(buffer.AsMemory(), over.Token).ConfigureAwait(false);
                    if (part.MessageType == WebSocketMessageType.Close || message.Length > LargestMessage) return heard;
                    message.Write(buffer, 0, part.Count);
                } while (!part.EndOfMessage);
                heard = true;
                if (Read(decoder, message.ToArray(), part.MessageType) is { } known) Tell(known);
            }
        }
        catch (Exception error) when (error is WebSocketException or OperationCanceledException)
        {
            return heard;
        }
        finally
        {
            var wasConnected = _socket is not null;
            _socket = null;
            Latest = null;
            over.Cancel();
            await pinging.ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing);
            if (wasConnected) Disconnected?.Invoke();
        }
    }

    private async Task PingAsync(ClientWebSocket socket, CancellationToken cancellation)
    {
        using var timer = new PeriodicTimer(PingEvery);
        while (await timer.WaitForNextTickAsync(cancellation).ConfigureAwait(false))
            await SendAsync(socket, Frames.Ping, cancellation).ConfigureAwait(false);
    }

    private static Message? Read(Decoder decoder, byte[] data, WebSocketMessageType type)
    {
        if (type == WebSocketMessageType.Binary) return decoder.Decode(data);
        try
        {
            return decoder.Decode(Base91.Decode(Encoding.UTF8.GetString(data)));
        }
        catch (FormatException)
        {
            return null;
        }
    }

    private void Tell(Message message)
    {
        switch (message)
        {
            case Hello hello:
                Greeted?.Invoke(hello);
                break;
            case Reading reading:
                Latest = reading;
                Received?.Invoke(reading);
                break;
            case Idle:
                Latest = null;
                WentIdle?.Invoke();
                break;
            case AutomationEvent happened:
                Triggered?.Invoke(happened);
                break;
            case Problem problem:
                Complained?.Invoke(problem);
                break;
        }
    }
}
