# Your own app

Libraries that follow your heart rate live, for programs of your own. They connect again by themselves when the
line breaks, work out zones and colors, and can start your automations.

| Language | Library | Install |
| --- | --- | --- |
| JavaScript and TypeScript, in browsers, Bun and Node.js | [sdk/npm](../sdk/npm/README.md) | `bun add open-hrmonitor`, from [npm](https://www.npmjs.com/package/open-hrmonitor) |
| Go | [sdk/go](../sdk/go/README.md) | `go get github.com/befaci03/open-hrmonitor/sdk/go` |
| C# | [sdk/csharp](../sdk/csharp/README.md) | `dotnet add package OpenHrMonitor`, from [NuGet](https://www.nuget.org/packages/OpenHrMonitor) |
| Python | [sdk/python](../sdk/python/README.md) | `pip install open-hrmonitor`, from [PyPI](https://pypi.org/project/open-hrmonitor/) |
| Rust | [sdk/rust](../sdk/rust/README.md) | `cargo add open-hrmonitor`, from [crates.io](https://crates.io/crates/open-hrmonitor) |
| C and C++ | [sdk/c](../sdk/c/README.md) | Copy two files |

## Get a link

1. On the **Automations** page, choose **Add integration** and the type **Custom**.
2. Keep **SDK Protocol WebSockets (recommended)** and save.
3. Copy the link. Whoever has it can follow your heart rate, so do not publish it with your code.

For the way back, create an automation with **Another app sends a signal** and enter the name that your app sends.

**SDK Protocol WebRTC** is for web pages with the npm package. In the other languages, use WebSockets, or bring
your own WebRTC and use the `Decoder` of the library for what arrives on the data channel.

## The format

For a library of your own. Every message is one binary WebSocket message or one message on a data channel. The
first byte is its type:

| Type | From the server | Then |
| --- | --- | --- |
| `01` | Hello | version (1), name, lower limit, upper limit, maximum heart rate, start of zones 2 to 5 in percent, five colors, five zone names |
| `02` | Reading | flags, device ID, BPM, lowest, average, highest, age in milliseconds, then variability and battery if the flags say so |
| `03` | Nobody is measuring | |
| `04` | An automation sent something | name, text |
| `05` | Something was wrong | text |
| `06` | Answer to a ping | |

| Type | From the app | Then |
| --- | --- | --- |
| `11` | Signal | name |
| `12` | Ping | |

- **Numbers** have seven bits per byte, the lowest first. The top bit is set when more bytes follow.
- **Texts** are UTF-8, after their length in bytes as a number.
- **Colors** are three bytes: red, green, blue.
- **Limits** are 0 when they are off.
- **Flags** are one byte: bits 0 and 1 are 1 below the lower limit and 2 above the upper one, bit 2 says that there
  is a variability, bit 3 that there is a battery, and bits 4 to 6 hold the zone from 1 to 5.

Hello comes first, and again when settings change. Look up the name and color of the zone in there. The percentage of
the maximum heart rate is `(bpm * 100 + max / 2) / max` in whole numbers.

Skip types that you do not know and whatever comes after the fields above: later versions may add some. The version only
goes up when old apps would break.

A reading from the tests, 13 bytes instead of 187 as JSON:

```
02 2c 01 80 01 47 68 8f 01 a4 03 2a 50
│  │  │  │     │  │  │     │     │  battery 80 %
│  │  │  │     │  │  │     │     variability 42 ms
│  │  │  │     │  │  │     420 ms old
│  │  │  │     │  │  highest 143
│  │  │  │     │  average 104
│  │  │  │     lowest 71
│  │  │  128 BPM
│  │  device 1
│  zone 2, with variability and battery
reading
```

There is no compression on top, because it would make messages of this size larger.
[sdk/vectors.json](../sdk/vectors.json) has more examples of every kind to test with.

### Where only text gets through

Some proxies and tools cannot handle binary messages. Add `?text` to the WebSocket link, and both sides send the same
frames as [Base91](https://base91.sourceforge.net) text instead, which is about 23 % larger. Every library has an option for
that.
