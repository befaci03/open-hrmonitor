namespace OpenHrMonitor;

/// <summary>Anything that the server sends.</summary>
public abstract record Message;

/// <summary>One of the five effort zones.</summary>
/// <param name="Name">What the owner calls it.</param>
/// <param name="Color">Such as <c>#2fae8f</c>.</param>
/// <param name="From">Percent of the maximum heart rate at which it begins.</param>
public sealed record Zone(string Name, string Color, int From);

/// <summary>Zones and limits. First after connecting, and again when they change.</summary>
/// <param name="Version">Version of the protocol.</param>
/// <param name="Name">What the owner called this integration.</param>
/// <param name="AlertLow">Lower limit in BPM, or 0 when it is off.</param>
/// <param name="AlertHigh">Upper limit in BPM, or 0 when it is off.</param>
/// <param name="MaxHr">Maximum heart rate.</param>
/// <param name="Zones">All five of them, the easiest first.</param>
public sealed record Hello(int Version, string Name, int AlertLow, int AlertHigh, int MaxHr, IReadOnlyList<Zone> Zones) : Message;

/// <summary>Whether a heart rate is beyond one of the limits.</summary>
public enum Alert
{
    /// <summary>All is well.</summary>
    None,
    /// <summary>Below the lower limit.</summary>
    Low,
    /// <summary>Above the upper limit.</summary>
    High,
}

/// <summary>A heart rate with everything worked out.</summary>
public sealed record Reading : Message
{
    /// <summary>Which device measured it.</summary>
    public required long DeviceId { get; init; }
    /// <summary>The heart rate.</summary>
    public required int Bpm { get; init; }
    /// <summary>Lowest since the measurement began.</summary>
    public required int Min { get; init; }
    /// <summary>Average since the measurement began.</summary>
    public required int Avg { get; init; }
    /// <summary>Highest since the measurement began.</summary>
    public required int Max { get; init; }
    /// <summary>Percent of the maximum heart rate.</summary>
    public required int Percent { get; init; }
    /// <summary>1 (easiest) to 5 (hardest).</summary>
    public required int Zone { get; init; }
    /// <summary>What the owner calls the zone.</summary>
    public required string ZoneName { get; init; }
    /// <summary>Such as <c>#2fae8f</c>.</summary>
    public required string ZoneColor { get; init; }
    /// <summary>Whether it is beyond one of the limits.</summary>
    public required Alert Alert { get; init; }
    /// <summary>How old it was when it was sent.</summary>
    public required TimeSpan Age { get; init; }
    /// <summary>Heart rate variability in milliseconds, if the sensor can tell.</summary>
    public int? Hrv { get; init; }
    /// <summary>Percent, if the device can tell.</summary>
    public int? Battery { get; init; }
}

/// <summary>Nobody is measuring.</summary>
public sealed record Idle : Message;

/// <summary>Something that an automation sent.</summary>
/// <param name="Name">Name of the event.</param>
/// <param name="Text">Its text, with all placeholders filled in.</param>
public sealed record AutomationEvent(string Name, string Text) : Message;

/// <summary>What the server did not like. The connection stays open.</summary>
/// <param name="Text">The reason, in English.</param>
public sealed record Problem(string Text) : Message;

/// <summary>Answer to a ping.</summary>
public sealed record Pong : Message;
