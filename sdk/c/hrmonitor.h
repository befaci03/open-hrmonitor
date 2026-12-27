/*
 * Follow a heart rate from Open HR Monitor, live. MIT License.
 *
 * Copy hrmonitor.h and hrmonitor.c into your project, there is nothing else to install. On Windows, link
 * ws2_32. Works from C99 on, and from C++.
 *
 *     hrm_client *heart = hrm_open("ws://localhost:7373/ws/integration/...");
 *     hrm_message message;
 *     while (hrm_poll(heart, &message, 1000) >= 0) {
 *         if (message.type == HRM_READING) printf("%u BPM\n", message.reading.bpm);
 *     }
 *     hrm_close(heart);
 *
 * It speaks ws:// and not wss://. For an encrypted connection, bring your own WebSocket and only use the
 * second half of this file.
 */
#ifndef HRMONITOR_H
#define HRMONITOR_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Longer texts are cut off, between two characters. */
#define HRM_NAME_SIZE 128
#define HRM_TEXT_SIZE 1024

typedef enum {
    HRM_NOTHING = 0,
    HRM_HELLO,        /* zones and limits: first after connecting, and again when they change */
    HRM_READING,      /* a new heart rate */
    HRM_IDLE,         /* nobody is measuring */
    HRM_EVENT,        /* an automation sent name and text */
    HRM_PROBLEM,      /* the server did not like something, and text says what */
    HRM_PONG,         /* answer to a ping, only seen when you decode frames yourself */
    HRM_CONNECTED,    /* the line is there */
    HRM_DISCONNECTED  /* the line is gone, and comes back by itself */
} hrm_type;

typedef enum { HRM_ALERT_NONE = 0, HRM_ALERT_LOW, HRM_ALERT_HIGH } hrm_alert;

typedef struct {
    char name[HRM_NAME_SIZE];
    uint8_t red, green, blue;
    uint8_t from; /* percent of the maximum heart rate at which it begins */
} hrm_zone;

typedef struct {
    uint32_t version;
    char name[HRM_NAME_SIZE];       /* what the owner called this integration */
    uint32_t alert_low, alert_high; /* in BPM, or 0 when they are off */
    uint32_t max_hr;
    hrm_zone zones[5]; /* the easiest first */
} hrm_hello;

typedef struct {
    uint64_t device_id;
    uint32_t bpm;
    uint32_t min, avg, max; /* since the measurement began */
    uint32_t percent;       /* of the maximum heart rate */
    uint8_t zone;           /* 1 (easiest) to 5 (hardest); hrm_hello.zones[zone - 1] has its name and color */
    hrm_alert alert;
    uint64_t age_ms; /* how old it was when it was sent */
    int32_t hrv;     /* variability in milliseconds, or -1 if the sensor cannot tell */
    int32_t battery; /* percent, or -1 if the device cannot tell */
} hrm_reading;

typedef struct {
    hrm_type type;
    hrm_hello hello;          /* the latest one, with every message */
    hrm_reading reading;      /* HRM_READING */
    char name[HRM_NAME_SIZE]; /* HRM_EVENT */
    char text[HRM_TEXT_SIZE]; /* HRM_EVENT and HRM_PROBLEM */
} hrm_message;

/* The client. Use one from a single thread at a time. */

typedef struct hrm_client hrm_client;

/* Prepares a client for the link that the dashboard shows for an integration with the SDK protocol for
 * WebSockets. Returns NULL for other links. It connects during hrm_poll. */
hrm_client *hrm_open(const char *link);

/* Waits up to timeout_ms for something to happen, and connects again whenever the line breaks. Returns 1 with a
 * message, 0 when there was none, and -1 for bad arguments. Call it again and again. While it connects, it can
 * take up to 3 seconds longer. */
int hrm_poll(hrm_client *client, hrm_message *message, int timeout_ms);

/* Starts the automations that wait for this signal. Returns 0, or -1 without a connection or for a bad name:
 * up to 32 lowercase letters, digits, dashes and underscores. */
int hrm_signal(hrm_client *client, const char *name);

void hrm_close(hrm_client *client);

/* The format, for a connection of your own. docs/SDK.md in the repository describes it. */

/* Reads a frame. Returns 1, or 0 for frames that are damaged or from the future, which are fine to skip. Start
 * with a message full of zeros and pass the same one each time, because readings refer to the zones that came
 * before them. */
int hrm_decode(hrm_message *message, const uint8_t *frame, size_t size);

#define HRM_SIGNAL_SIZE 34
#define HRM_PING 0x12 /* the whole frame that asks for an HRM_PONG */

/* Writes the frame for a signal. Returns its size, or 0 for a bad name. */
size_t hrm_encode_signal(uint8_t frame[HRM_SIGNAL_SIZE], const char *name);

/* Base91, for what lies in between and only lets text through. Add "?text" to the link to get it. */

#define HRM_BASE91_SIZE(size) ((size) * 16 / 13 + 3)

/* Writes a text with a zero at its end. It needs room for HRM_BASE91_SIZE(size). Returns its length. */
size_t hrm_to_base91(char *text, const uint8_t *data, size_t size);

/* Writes the bytes behind a text, never more than its length. Returns how many, or (size_t)-1 if that is not
 * Base91. data may be the text itself. */
size_t hrm_from_base91(uint8_t *data, const char *text, size_t length);

#ifdef __cplusplus
}
#endif

#endif
