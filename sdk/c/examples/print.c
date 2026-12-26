/* cc -o print examples/print.c hrmonitor.c && ./print ws://localhost:7373/ws/integration/... */
#include "../hrmonitor.h"

#include <stdio.h>

int main(int argc, char **argv) {
    hrm_client *heart = argc > 1 ? hrm_open(argv[1]) : NULL;
    static hrm_message message;
    if (!heart) {
        fprintf(stderr, "Pass the link of your integration.\n");
        return 1;
    }
    while (hrm_poll(heart, &message, 1000) >= 0) {
        if (message.type == HRM_READING) {
            printf("%u BPM, %s\n", (unsigned)message.reading.bpm, message.hello.zones[message.reading.zone - 1].name);
        } else if (message.type == HRM_IDLE) {
            printf("Nobody is measuring.\n");
        } else if (message.type == HRM_EVENT) {
            printf("An automation says %s: %s\n", message.name, message.text);
        }
        fflush(stdout);
    }
    hrm_close(heart);
    return 0;
}
