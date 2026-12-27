using System.Text;

namespace OpenHrMonitor;

/// <summary>
/// Reads frames. Keep one per connection, because readings refer to the zones that came before them.
/// docs/SDK.md in the repository describes the format.
/// </summary>
public sealed class Decoder
{
    private static readonly UTF8Encoding Utf8 = new(false, throwOnInvalidBytes: true);
    private Hello? _hello;

    /// <summary>
    /// Returns nothing for frames that are damaged or from the future. Those are fine to skip.
    /// </summary>
    public Message? Decode(ReadOnlySpan<byte> data)
    {
        try
        {
            return Read(new Frame(data));
        }
        catch (Exception error) when (error is FormatException or DecoderFallbackException or OverflowException)
        {
            return null;
        }
    }

    private Message? Read(Frame frame)
    {
        switch (frame.Byte())
        {
            case 0x01:
                var (version, name) = (frame.Int(), frame.Text());
                var (low, high, max) = (frame.Int(), frame.Int(), frame.Int());
                int[] from = [0, frame.Int(), frame.Int(), frame.Int(), frame.Int()];
                var colors = new string[from.Length];
                for (var i = 0; i < colors.Length; i++) colors[i] = $"#{Convert.ToHexString(frame.Take(3)).ToLowerInvariant()}";
                var zones = new Zone[from.Length];
                for (var i = 0; i < zones.Length; i++) zones[i] = new Zone(frame.Text(), colors[i], from[i]);
                return _hello = new Hello(version, name, low, high, max, zones);
            case 0x02:
                var flags = frame.Byte();
                var zone = flags >> 4;
                if (_hello is null || zone is < 1 or > 5) return null;
                var (device, bpm) = (frame.Number(), frame.Int());
                return new Reading
                {
                    DeviceId = device,
                    Bpm = bpm,
                    Min = frame.Int(),
                    Avg = frame.Int(),
                    Max = frame.Int(),
                    Age = TimeSpan.FromMilliseconds(frame.Int()),
                    Percent = (bpm * 100 + _hello.MaxHr / 2) / Math.Max(_hello.MaxHr, 1),
                    Zone = zone,
                    ZoneName = _hello.Zones[zone - 1].Name,
                    ZoneColor = _hello.Zones[zone - 1].Color,
                    Alert = (flags & 3) switch { 1 => Alert.Low, 2 => Alert.High, _ => Alert.None },
                    Hrv = (flags & 4) != 0 ? frame.Int() : null,
                    Battery = (flags & 8) != 0 ? frame.Int() : null,
                };
            case 0x03: return new Idle();
            case 0x04: return new AutomationEvent(frame.Text(), frame.Text());
            case 0x05: return new Problem(frame.Text());
            case 0x06: return new Pong();
            default: return null;
        }
    }

    private ref struct Frame(ReadOnlySpan<byte> rest)
    {
        private ReadOnlySpan<byte> _rest = rest;

        public ReadOnlySpan<byte> Take(int size)
        {
            if (size > _rest.Length) throw new FormatException("The frame is too short.");
            var part = _rest[..size];
            _rest = _rest[size..];
            return part;
        }

        public byte Byte() => Take(1)[0];

        public long Number()
        {
            var value = 0L;
            for (var shift = 0; shift < 63; shift += 7)
            {
                var part = Byte();
                value |= (long)(part & 0x7f) << shift;
                if (part < 0x80) return value;
            }
            throw new FormatException("The number is too large.");
        }

        public int Int() => checked((int)Number());

        public string Text() => Utf8.GetString(Take(Int()));
    }
}

/// <summary>Frames for the server.</summary>
public static class Frames
{
    /// <summary>Asks for a <see cref="Pong"/>.</summary>
    public static ReadOnlyMemory<byte> Ping { get; } = new byte[] { 0x12 };

    /// <summary>Starts the automations that wait for this signal.</summary>
    /// <exception cref="ArgumentException">A signal cannot be called that.</exception>
    public static byte[] Signal(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (name.Length is 0 or > 32 || !name.All(letter => char.IsAsciiLetterLower(letter) || char.IsAsciiDigit(letter) || letter is '-' or '_'))
            throw new ArgumentException("A signal needs a name of up to 32 lowercase letters, digits, dashes and underscores.", nameof(name));
        return [0x11, (byte)name.Length, .. Encoding.ASCII.GetBytes(name)];
    }
}
