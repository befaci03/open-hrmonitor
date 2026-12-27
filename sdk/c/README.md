# hrmonitor for C and C++

Follow a heart rate from [Open HR Monitor](https://github.com/befaci03/open-hrmonitor), live. Copy `hrmonitor.h` and `hrmonitor.c`
into your project, that is all. For C99 and newer, on Linux, macOS and Windows (link `ws2_32` there).

```c
#include "hrmonitor.h"
#include <stdio.h>

int main(void) {
    static hrm_message message;
    hrm_client *heart = hrm_open("ws://localhost:7373/ws/integration/<token>");
    while (hrm_poll(heart, &message, 1000) >= 0) {
        if (message.type == HRM_READING) {
            const char *zone = message.hello.zones[message.reading.zone - 1].name;
            printf("%u BPM, %s\n", (unsigned)message.reading.bpm, zone);
        }
        if (message.type == HRM_IDLE) printf("Nobody is measuring.\n");
        if (message.type == HRM_EVENT) printf("An automation says %s: %s\n", message.name, message.text);
        /* Starts the automations that wait for the signal "boo". */
        if (message.type == HRM_CONNECTED) hrm_signal(heart, "boo");
        fflush(stdout);
    }
    hrm_close(heart);
    return 0;
}
```

[How to get the link](https://github.com/befaci03/open-hrmonitor/blob/HEAD/docs/SDK.md#get-a-link)

- `hrm_poll` connects again by itself. In a game, call it with a timeout of 0 in every frame, best in a thread of its own,
  because connecting can take up to three seconds.
- A client belongs to one thread at a time.
- It speaks `ws://` and not `wss://`. For an encrypted connection, bring your own WebSocket and pass what arrives to
  `hrm_decode`.
- Add `?text` to the link where binary messages do not get through.
- `hrm_message` is about 2 kB. Keep it `static` or in your own structure if your stack is small.
