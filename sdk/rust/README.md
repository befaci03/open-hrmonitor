# open-hrmonitor for Rust

Follow a heart rate from [Open HR Monitor](https://github.com/befaci03/open-hrmonitor), live.

```no_run
use open_hrmonitor::{HeartRate, Message};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut heart = HeartRate::connect("ws://localhost:7373/ws/integration/<token>")?;
    while let Some(message) = heart.next().await {
        match message {
            // Starts the automations that wait for the signal "boo".
            Message::Hello(_) => heart.signal("boo")?,
            Message::Reading(reading) => println!("{} BPM, {}", reading.bpm, reading.zone_name()),
            Message::Idle => println!("Nobody is measuring."),
            Message::Event { name, text } => println!("An automation says {name}: {text}"),
            _ => {}
        }
    }
    Ok(())
}
```

[How to get the link](https://github.com/befaci03/open-hrmonitor/blob/HEAD/docs/SDK.md#get-a-link)

`next` waits through interruptions, and a new `Hello` says that there is a new connection. `signals()` gives you a
handle to send signals from elsewhere. `Options { text: true }` helps where binary messages do not get through.

| Feature | |
| --- | --- |
| `client` | On by default. Without it, only the format is left, for a transport of your own. |
| `tls` | For `wss://` links |

## Install

Until it is on crates.io:

```sh
cargo add open-hrmonitor --git https://github.com/befaci03/open-hrmonitor
cargo add tokio --features macros,rt-multi-thread
```
