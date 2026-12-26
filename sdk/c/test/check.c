/* Prints what the library makes of its input, for sdk.test.ts to compare.
 *   check decode    one frame per line, as hex
 *   check follow    a link per argument: follows it, sends "boo" after each reading, stops after two */
#include "../hrmonitor.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void quote(const char *text) {
    putchar('"');
    for (; *text; text++) {
        if (*text == '"' || *text == '\\') putchar('\\');
        putchar(*text);
    }
    putchar('"');
}

static void print(const hrm_message *m) {
    static const char *alerts[] = {"null", "\"low\"", "\"high\""};
    const hrm_reading *r = &m->reading;
    int i;
    switch (m->type) {
    case HRM_HELLO:
        printf("{\"type\":\"hello\",\"version\":%u,\"alert_low\":%u,\"alert_high\":%u,\"name\":", (unsigned)m->hello.version,
            (unsigned)m->hello.alert_low, (unsigned)m->hello.alert_high);
        quote(m->hello.name);
        printf(",\"zones\":{\"max_hr\":%u,\"limits\":[", (unsigned)m->hello.max_hr);
        for (i = 1; i < 5; i++) printf("%s%u", i > 1 ? "," : "", m->hello.zones[i].from);
        printf("],\"colors\":[");
        for (i = 0; i < 5; i++) {
            const hrm_zone *zone = &m->hello.zones[i];
            printf("%s\"#%02x%02x%02x\"", i ? "," : "", zone->red, zone->green, zone->blue);
        }
        printf("],\"names\":[");
        for (i = 0; i < 5; i++) {
            if (i) putchar(',');
            quote(m->hello.zones[i].name);
        }
        printf("]}}\n");
        break;
    case HRM_READING:
        printf("{\"type\":\"reading\",\"device_id\":%llu,\"bpm\":%u,\"min\":%u,\"avg\":%u,\"max\":%u,\"percent\":%u,\"zone\":%u,"
            "\"alert\":%s,\"age_ms\":%llu,\"hrv\":%d,\"battery\":%d}\n",
            (unsigned long long)r->device_id, (unsigned)r->bpm, (unsigned)r->min, (unsigned)r->avg, (unsigned)r->max,
            (unsigned)r->percent, r->zone, alerts[r->alert], (unsigned long long)r->age_ms, (int)r->hrv, (int)r->battery);
        break;
    case HRM_EVENT:
        printf("{\"type\":\"event\",\"name\":");
        quote(m->name);
        printf(",\"text\":");
        quote(m->text);
        printf("}\n");
        break;
    case HRM_PROBLEM:
        printf("{\"type\":\"error\",\"message\":");
        quote(m->text);
        printf("}\n");
        break;
    default: {
        static const char *names[] = {"nothing", "", "", "idle", "", "", "pong", "connected", "disconnected"};
        printf("{\"type\":\"%s\"}\n", names[m->type]);
    }
    }
    fflush(stdout);
}

static int decode(void) {
    static hrm_message message;
    static char line[9000], text[9000];
    while (fgets(line, sizeof line, stdin)) {
        size_t size = strcspn(line, "\n") / 2, i, length;
        /* Exactly as large as the data, so that reading too far is noticed. */
        uint8_t *data = (uint8_t *)malloc(size ? size : 1), *back;
        for (i = 0; i < size; i++) {
            char digits[3] = {line[i * 2], line[i * 2 + 1], 0};
            data[i] = (uint8_t)strtoul(digits, NULL, 16);
        }
        hrm_decode(&message, data, size);
        print(&message);
        length = hrm_to_base91(text, data, size);
        puts(text);
        back = (uint8_t *)malloc(length + 1);
        if (length >= HRM_BASE91_SIZE(size) || hrm_from_base91(back, text, length) != size || memcmp(back, data, size) != 0) {
            puts("Base91 is broken");
        }
        free(back);
        free(data);
    }
    return 0;
}

static int follow(const char *link) {
    static hrm_message message;
    hrm_client *heart = hrm_open(link);
    int readings = 0;
    if (!heart) return 1;
    if (hrm_signal(heart, "boo") == 0) puts("sent without a connection");
    while (readings < 2) {
        if (hrm_poll(heart, &message, 1000) < 0) return 1;
        if (message.type == HRM_NOTHING) continue;
        print(&message);
        if (message.type == HRM_READING) {
            readings++;
            if (hrm_signal(heart, "boo") != 0) puts("not sent");
        }
    }
    hrm_close(heart);
    return 0;
}

int main(int argc, char **argv) {
    static const char *bad_links[] = {"", "https://a.example/", "ws://", "ws://a", "ws://:1/", "ws://a:x/", "ws://a:123456/", "ws://[::1/", "ws://a/ b"};
    uint8_t frame[HRM_SIGNAL_SIZE];
    size_t i;
    for (i = 0; i < sizeof bad_links / sizeof *bad_links; i++) {
        if (hrm_open(bad_links[i])) printf("%s is no link\n", bad_links[i]);
    }
    if (hrm_encode_signal(frame, "No spaces") || hrm_encode_signal(frame, "") || hrm_encode_signal(frame, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")) puts("bad name");
    if (hrm_from_base91(frame, "'", 1) != (size_t)-1) puts("bad Base91");
    if (argc == 2 && strcmp(argv[1], "decode") == 0) return decode();
    if (argc == 3 && strcmp(argv[1], "follow") == 0) return follow(argv[2]);
    return 2;
}
