# OpenHrMonitor for C#

Follow a heart rate from [Open HR Monitor](https://github.com/befaci03/open-hrmonitor), live. For .NET 8 and newer, without any
dependencies.

```csharp
using OpenHrMonitor;

var heart = new HeartRate("ws://localhost:7373/ws/integration/<token>");
heart.Received += reading => Console.WriteLine($"{reading.Bpm} BPM, {reading.ZoneName}");
heart.WentIdle += () => Console.WriteLine("Nobody is measuring.");
heart.Triggered += what => Console.WriteLine($"An automation says {what.Name}: {what.Text}");

// Starts the automations that wait for the signal "boo".
heart.Connected += async () => await heart.SignalAsync("boo");

await heart.RunAsync();
```

[How to get the link](https://github.com/befaci03/open-hrmonitor/blob/HEAD/docs/SDK.md#get-a-link)

`RunAsync` connects again whenever the line breaks, until you cancel its token. Events are not raised on the thread of a
window, so use its dispatcher to change what it shows. `Latest` has the latest reading, and `Greeted` tells you the
zones and limits. `new HeartRate(link, text: true)` helps where binary messages do not get through.

## Install

Until it is on NuGet, reference the project from the repository:

```sh
dotnet add reference path/to/open-hrmonitor/sdk/csharp/OpenHrMonitor
```
