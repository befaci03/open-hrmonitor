# open-hrmonitor for Python

Follow a heart rate from [Open HR Monitor](https://github.com/befaci03/open-hrmonitor), live. For Python 3.10 and newer.

```python
import asyncio
from open_hrmonitor import Event, HeartRate, Hello, Idle, Reading

async def main():
    heart = HeartRate("ws://localhost:7373/ws/integration/<token>")
    async for message in heart:
        match message:
            case Hello():
                # Starts the automations that wait for the signal "boo".
                await heart.signal("boo")
            case Reading(bpm=bpm, zone_name=zone):
                print(f"{bpm} BPM, {zone}")
            case Idle():
                print("Nobody is measuring.")
            case Event(name=name, text=text):
                print(f"An automation says {name}: {text}")

asyncio.run(main())
```

[How to get the link](https://github.com/befaci03/open-hrmonitor/blob/HEAD/docs/SDK.md#get-a-link)

The loop goes on through interruptions, and a `Hello` with zones and limits says that there is a new connection.
`heart.close()` ends it. `heart.reading` has the latest reading. `signal` returns `False` without a connection.

`HeartRate(link, text=True)` helps where binary messages do not get through.

## Install

Until it is on PyPI:

```sh
pip install "open-hrmonitor @ git+https://github.com/befaci03/open-hrmonitor#subdirectory=sdk/python"
```
