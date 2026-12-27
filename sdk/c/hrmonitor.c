/* Follow a heart rate from Open HR Monitor, live. MIT License. See hrmonitor.h. */
#if !defined(_WIN32) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE
#endif
#if defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)
#define _DARWIN_C_SOURCE
#endif

#include "hrmonitor.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
typedef SOCKET hrm_socket;
#define NO_SOCKET INVALID_SOCKET
#define close_socket closesocket
#define poll WSAPoll
#else
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>
typedef int hrm_socket;
#define NO_SOCKET (-1)
#define close_socket close
#endif

/* The format */

typedef struct {
    const uint8_t *at, *end;
    int failed;
} reader;

static uint8_t read_byte(reader *r) {
    if (r->at == r->end) {
        r->failed = 1;
        return 0;
    }
    return *r->at++;
}

static uint64_t read_number(reader *r) {
    uint64_t value = 0;
    int shift;
    for (shift = 0; shift < 63; shift += 7) {
        uint8_t byte = read_byte(r);
        value |= (uint64_t)(byte & 0x7f) << shift;
        if (byte < 0x80) return value;
    }
    r->failed = 1;
    return 0;
}

static uint32_t read_small(reader *r) {
    uint64_t value = read_number(r);
    if (value > INT32_MAX) {
        r->failed = 1;
        return 0;
    }
    return (uint32_t)value;
}

static void read_text(reader *r, char *text, size_t room) {
    uint64_t length = read_number(r);
    size_t size;
    if (length > (uint64_t)(r->end - r->at)) r->failed = 1;
    if (r->failed) {
        text[0] = 0;
        return;
    }
    size = (size_t)length;
    if (size >= room) {
        size = room - 1;
        /* Not in the middle of a character. */
        while (size > 0 && (r->at[size] & 0xc0) == 0x80) size--;
    }
    memcpy(text, r->at, size);
    text[size] = 0;
    r->at += length;
}

int hrm_decode(hrm_message *message, const uint8_t *frame, size_t size) {
    reader r;
    int i;
    if (!message || !frame) return 0;
    r.at = frame;
    r.end = frame + size;
    r.failed = 0;
    message->type = HRM_NOTHING;
    switch (read_byte(&r)) {
    case 0x01: {
        hrm_hello hello;
        memset(&hello, 0, sizeof hello);
        hello.version = read_small(&r);
        read_text(&r, hello.name, sizeof hello.name);
        hello.alert_low = read_small(&r);
        hello.alert_high = read_small(&r);
        hello.max_hr = read_small(&r);
        for (i = 1; i < 5; i++) hello.zones[i].from = (uint8_t)read_small(&r);
        for (i = 0; i < 5; i++) {
            hello.zones[i].red = read_byte(&r);
            hello.zones[i].green = read_byte(&r);
            hello.zones[i].blue = read_byte(&r);
        }
        for (i = 0; i < 5; i++) read_text(&r, hello.zones[i].name, sizeof hello.zones[i].name);
        if (r.failed || hello.max_hr == 0) return 0;
        message->hello = hello;
        message->type = HRM_HELLO;
        return 1;
    }
    case 0x02: {
        uint8_t flags = read_byte(&r);
        hrm_reading reading;
        memset(&reading, 0, sizeof reading);
        reading.zone = flags >> 4;
        reading.alert = (flags & 3) == 1 ? HRM_ALERT_LOW : (flags & 3) == 2 ? HRM_ALERT_HIGH : HRM_ALERT_NONE;
        reading.device_id = read_number(&r);
        reading.bpm = read_small(&r);
        reading.min = read_small(&r);
        reading.avg = read_small(&r);
        reading.max = read_small(&r);
        reading.age_ms = read_number(&r);
        reading.hrv = flags & 4 ? (int32_t)read_small(&r) : -1;
        reading.battery = flags & 8 ? (int32_t)read_small(&r) : -1;
        if (r.failed || message->hello.max_hr == 0 || reading.zone < 1 || reading.zone > 5) return 0;
        reading.percent = (uint32_t)(((uint64_t)reading.bpm * 100 + message->hello.max_hr / 2) / message->hello.max_hr);
        message->reading = reading;
        message->type = HRM_READING;
        return 1;
    }
    case 0x03:
        if (!r.failed) message->type = HRM_IDLE;
        break;
    case 0x04:
        read_text(&r, message->name, sizeof message->name);
        read_text(&r, message->text, sizeof message->text);
        if (!r.failed) message->type = HRM_EVENT;
        break;
    case 0x05:
        read_text(&r, message->text, sizeof message->text);
        if (!r.failed) message->type = HRM_PROBLEM;
        break;
    case 0x06:
        message->type = HRM_PONG;
        break;
    default:
        break;
    }
    return message->type != HRM_NOTHING;
}

size_t hrm_encode_signal(uint8_t frame[HRM_SIGNAL_SIZE], const char *name) {
    size_t length;
    if (!name) return 0;
    length = strspn(name, "abcdefghijklmnopqrstuvwxyz0123456789-_");
    if (length < 1 || length > 32 || name[length]) return 0;
    frame[0] = 0x11;
    frame[1] = (uint8_t)length;
    memcpy(frame + 2, name, length);
    return length + 2;
}

static const char ALPHABET[] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&()*+,./:;<=>?@[]^_`{|}~\"";

size_t hrm_to_base91(char *text, const uint8_t *data, size_t size) {
    uint32_t queue = 0, value;
    int bits = 0, width;
    size_t i, length = 0;
    for (i = 0; i < size; i++) {
        queue |= (uint32_t)data[i] << bits;
        bits += 8;
        if (bits > 13) {
            width = (queue & 8191) > 88 ? 13 : 14;
            value = queue & ((1u << width) - 1);
            queue >>= width;
            bits -= width;
            text[length++] = ALPHABET[value % 91];
            text[length++] = ALPHABET[value / 91];
        }
    }
    if (bits > 0) {
        text[length++] = ALPHABET[queue % 91];
        if (bits > 7 || queue > 90) text[length++] = ALPHABET[queue / 91];
    }
    text[length] = 0;
    return length;
}

size_t hrm_from_base91(uint8_t *data, const char *text, size_t length) {
    uint32_t queue = 0, value;
    int bits = 0, low = -1;
    size_t i, size = 0;
    for (i = 0; i < length; i++) {
        const char *digit = text[i] ? strchr(ALPHABET, text[i]) : NULL;
        if (!digit) return (size_t)-1;
        if (low < 0) {
            low = (int)(digit - ALPHABET);
            continue;
        }
        value = (uint32_t)low + (uint32_t)(digit - ALPHABET) * 91;
        low = -1;
        queue |= value << bits;
        for (bits += (value & 8191) > 88 ? 13 : 14; bits > 7; bits -= 8) {
            data[size++] = (uint8_t)queue;
            queue >>= 8;
        }
    }
    if (low >= 0) data[size++] = (uint8_t)(queue | (uint32_t)low << bits);
    return size;
}

/* The client */

#define MAX_FRAME (64 * 1024)
#define PING_EVERY 15000
#define DEAD_AFTER 40000
#define PATIENCE 3000
#define FIRST_PAUSE 500
#define LONGEST_PAUSE 30000

struct hrm_client {
    char host[256], port[6], path[512];
    hrm_socket socket;
    int is_text;
    uint64_t retry_at, ping_at, dead_at;
    uint32_t pause, random;
    hrm_message message;
    size_t filled;
    uint8_t buffer[MAX_FRAME + 16];
};

static uint64_t now_ms(void) {
#ifdef _WIN32
    return GetTickCount64();
#else
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (uint64_t)now.tv_sec * 1000 + (uint64_t)now.tv_nsec / 1000000;
#endif
}

/* Only keeps proxies from getting confused and apps from connecting in step, so this is good enough. */
static uint32_t next_random(hrm_client *client) {
    uint32_t value = client->random;
    value ^= value << 13;
    value ^= value >> 17;
    value ^= value << 5;
    return client->random = value;
}

/* Waits until a socket is ready. Returns 0 when time is up. */
static int wait_for(hrm_socket socket, short what, uint64_t until) {
    for (;;) {
        struct pollfd one;
        uint64_t now = now_ms();
        int result;
        one.fd = socket;
        one.events = what;
        one.revents = 0;
        result = poll(&one, 1, now < until ? (int)(until - now) : 0);
#ifndef _WIN32
        if (result < 0 && errno == EINTR) continue;
#endif
        return result > 0;
    }
}

static int would_block(void) {
#ifdef _WIN32
    return WSAGetLastError() == WSAEWOULDBLOCK;
#else
    return errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR || errno == EINPROGRESS;
#endif
}

static int send_all(hrm_socket socket, const uint8_t *data, size_t size) {
    uint64_t until = now_ms() + PATIENCE;
#ifdef MSG_NOSIGNAL
    const int flags = MSG_NOSIGNAL;
#else
    const int flags = 0;
#endif
    while (size > 0) {
        long sent = (long)send(socket, (const char *)data, (int)size, flags);
        if (sent > 0) {
            data += sent;
            size -= (size_t)sent;
        } else if (!would_block() || !wait_for(socket, POLLOUT, until)) {
            return 0;
        }
    }
    return 1;
}

/* Frames from us are small, and masked as the standard wants it. */
static int send_frame(hrm_client *client, uint8_t opcode, const uint8_t *data, size_t size) {
    uint8_t frame[6 + 125];
    uint32_t mask = next_random(client);
    size_t i;
    if (client->socket == NO_SOCKET || size > 125) return 0;
    frame[0] = 0x80 | opcode;
    frame[1] = (uint8_t)(0x80 | size);
    memcpy(frame + 2, &mask, 4);
    for (i = 0; i < size; i++) frame[6 + i] = data[i] ^ frame[2 + i % 4];
    return send_all(client->socket, frame, size + 6);
}

static int send_message(hrm_client *client, const uint8_t *data, size_t size) {
    char text[HRM_BASE91_SIZE(HRM_SIGNAL_SIZE)];
    if (!client->is_text) return send_frame(client, 2, data, size);
    size = hrm_to_base91(text, data, size);
    return send_frame(client, 1, (const uint8_t *)text, size);
}

static hrm_socket dial(const char *host, const char *port, uint64_t until) {
    struct addrinfo wanted, *all = NULL, *one;
    hrm_socket found = NO_SOCKET;
    memset(&wanted, 0, sizeof wanted);
    wanted.ai_socktype = SOCK_STREAM;
    if (getaddrinfo(host, port, &wanted, &all) != 0) return NO_SOCKET;
    for (one = all; one && found == NO_SOCKET; one = one->ai_next) {
        int on = 1, error = 0;
        socklen_t size = sizeof error;
        hrm_socket s = socket(one->ai_family, one->ai_socktype, one->ai_protocol);
        if (s == NO_SOCKET) continue;
#ifdef _WIN32
        {
            u_long yes = 1;
            ioctlsocket(s, FIONBIO, &yes);
        }
#else
        fcntl(s, F_SETFL, fcntl(s, F_GETFL) | O_NONBLOCK);
        fcntl(s, F_SETFD, FD_CLOEXEC);
#endif
#ifdef SO_NOSIGPIPE
        setsockopt(s, SOL_SOCKET, SO_NOSIGPIPE, &on, sizeof on);
#endif
        setsockopt(s, IPPROTO_TCP, TCP_NODELAY, (const char *)&on, sizeof on);
        if ((connect(s, one->ai_addr, (int)one->ai_addrlen) == 0 || would_block()) && wait_for(s, POLLOUT, until) &&
            getsockopt(s, SOL_SOCKET, SO_ERROR, (char *)&error, &size) == 0 && error == 0) {
            found = s;
        } else {
            close_socket(s);
        }
    }
    freeaddrinfo(all);
    return found;
}

static void hang_up(hrm_client *client) {
    if (client->socket != NO_SOCKET) close_socket(client->socket);
    client->socket = NO_SOCKET;
    client->filled = 0;
    /* Between 0.75 and 1.25 times the pause, so that many apps do not come back in the same moment. */
    client->retry_at = now_ms() + client->pause * 3 / 4 + next_random(client) % (client->pause / 2);
    client->pause = client->pause * 2 < LONGEST_PAUSE ? client->pause * 2 : LONGEST_PAUSE;
}

/* Opens the connection and says hello. What comes after the answer stays in the buffer. */
static int connect_now(hrm_client *client) {
    static const char letters[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    uint64_t until = now_ms() + PATIENCE;
    char request[1200], key[25];
    const char *bracket = strchr(client->host, ':') ? "[" : "";
    int i, length;
    client->socket = dial(client->host, client->port, until);
    if (client->socket == NO_SOCKET) return 0;
    for (i = 0; i < 21; i++) key[i] = letters[next_random(client) >> 26];
    memcpy(key + 21, "A==", 4);
    length = snprintf(request, sizeof request,
        "GET %s HTTP/1.1\r\nHost: %s%s%s:%s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
        "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n",
        client->path, bracket, client->host, *bracket ? "]" : "", client->port, key);
    if (length < 0 || (size_t)length >= sizeof request) return 0;
    if (!send_all(client->socket, (const uint8_t *)request, (size_t)length)) return 0;
    client->filled = 0;
    for (;;) {
        long got;
        size_t end;
        if (client->filled >= 8192 || !wait_for(client->socket, POLLIN, until)) return 0;
        got = (long)recv(client->socket, (char *)client->buffer + client->filled, (int)(8192 - client->filled), 0);
        if (got == 0) return 0;
        if (got < 0) {
            if (would_block()) continue;
            return 0;
        }
        client->filled += (size_t)got;
        for (end = 4; end <= client->filled; end++) {
            if (memcmp(client->buffer + end - 4, "\r\n\r\n", 4) != 0) continue;
            if (memcmp(client->buffer, "HTTP/1.1 101", 12) != 0) return 0;
            client->filled -= end;
            memmove(client->buffer, client->buffer + end, client->filled);
            return 1;
        }
    }
}

/* Takes one frame out of the buffer. Returns 1 with a message, 0 when there is no whole frame, 2 when there was one
 * without anything to tell, and -1 when the connection is over. */
static int next_frame(hrm_client *client) {
    uint8_t *data = client->buffer, opcode;
    size_t head = 2, size;
    int result = 2;
    if (client->filled < 2) return 0;
    opcode = data[0] & 0x0f;
    size = data[1] & 0x7f;
    /* The server does not mask its frames and does not split messages. */
    if (data[1] & 0x80 || !(data[0] & 0x80) || opcode == 0 || size == 127) return -1;
    if (size == 126) {
        if (client->filled < 4) return 0;
        head = 4;
        size = (size_t)data[2] << 8 | data[3];
    }
    if (client->filled < head + size) return 0;
    data += head;
    if (opcode == 8) return -1;
    if (opcode == 9 && !send_frame(client, 10, data, size)) return -1;
    if (opcode == 1 || opcode == 2) {
        size_t length = opcode == 1 ? hrm_from_base91(data, (const char *)data, size) : size;
        if (length != (size_t)-1 && hrm_decode(&client->message, data, length) && client->message.type != HRM_PONG) result = 1;
        client->pause = FIRST_PAUSE;
    }
    client->filled -= head + size;
    memmove(client->buffer, client->buffer + head + size, client->filled);
    return result;
}

static int tell(hrm_client *client, hrm_message *message, hrm_type type) {
    client->message.type = type;
    *message = client->message;
    return 1;
}

int hrm_poll(hrm_client *client, hrm_message *message, int timeout_ms) {
    uint64_t until;
    if (!client || !message) return -1;
    until = now_ms() + (timeout_ms > 0 ? (uint64_t)timeout_ms : 0);
    message->type = HRM_NOTHING;
    for (;;) {
        uint64_t now = now_ms(), next = until;
        long got;
        int result;
        if (client->socket == NO_SOCKET) {
            if (now < client->retry_at) {
                next = client->retry_at < until ? client->retry_at : until;
#ifdef _WIN32
                Sleep((DWORD)(next - now));
#else
                poll(NULL, 0, (int)(next - now));
#endif
                if (now_ms() >= until) return 0;
                continue;
            }
            if (!connect_now(client)) {
                hang_up(client);
                if (now_ms() >= until) return 0;
                continue;
            }
            now = now_ms();
            client->ping_at = now + PING_EVERY;
            client->dead_at = now + DEAD_AFTER;
            memset(&client->message.hello, 0, sizeof client->message.hello);
            return tell(client, message, HRM_CONNECTED);
        }
        while ((result = next_frame(client)) == 2) {}
        if (result == 1) {
            *message = client->message;
            return 1;
        }
        if (now >= client->ping_at) {
            const uint8_t ping = HRM_PING;
            client->ping_at = now + PING_EVERY;
            if (!send_message(client, &ping, 1)) result = -1;
        }
        if (result < 0 || now >= client->dead_at) {
            hang_up(client);
            return tell(client, message, HRM_DISCONNECTED);
        }
        if (client->ping_at < next) next = client->ping_at;
        if (!wait_for(client->socket, POLLIN, next)) {
            if (now_ms() >= until) return 0;
            continue;
        }
        got = (long)recv(client->socket, (char *)client->buffer + client->filled, (int)(sizeof client->buffer - client->filled), 0);
        if (got > 0) {
            client->filled += (size_t)got;
            client->dead_at = now_ms() + DEAD_AFTER;
        } else if (got == 0 || !would_block()) {
            hang_up(client);
            return tell(client, message, HRM_DISCONNECTED);
        }
    }
}

int hrm_signal(hrm_client *client, const char *name) {
    uint8_t frame[HRM_SIGNAL_SIZE];
    size_t size = hrm_encode_signal(frame, name);
    if (!client || size == 0) return -1;
    return send_message(client, frame, size) ? 0 : -1;
}

hrm_client *hrm_open(const char *link) {
    hrm_client *client;
    const char *host, *end, *path, *port = NULL, *c;
    size_t host_size, port_size;
    if (!link || strncmp(link, "ws://", 5) != 0) return NULL;
    /* Would otherwise end up in the request. */
    for (c = link; *c; c++) {
        if ((unsigned char)*c <= ' ' || (unsigned char)*c == 0x7f) return NULL;
    }
    host = link + 5;
    path = host + strcspn(host, "/");
    if (*host == '[') {
        end = strchr(++host, ']');
        if (!end || end > path) return NULL;
        if (end[1] == ':') port = end + 2;
        else if (end + 1 != path) return NULL;
    } else {
        end = host + strcspn(host, ":/");
        if (*end == ':') port = end + 1;
    }
    host_size = (size_t)(end - host);
    port_size = port ? (size_t)(path - port) : 0;
    if (host_size == 0 || host_size >= sizeof client->host || port_size >= sizeof client->port) return NULL;
    if (port && (port_size == 0 || strspn(port, "0123456789") != port_size)) return NULL;
    if (*path != '/' || strlen(path) >= sizeof client->path) return NULL;
#ifdef _WIN32
    {
        WSADATA data;
        if (WSAStartup(MAKEWORD(2, 2), &data) != 0) return NULL;
    }
#endif
    client = (hrm_client *)calloc(1, sizeof *client);
    if (!client) return NULL;
    memcpy(client->host, host, host_size);
    if (port) memcpy(client->port, port, port_size);
    else memcpy(client->port, "80", 3);
    memcpy(client->path, path, strlen(path) + 1);
    client->is_text = strstr(path, "?text") || strstr(path, "&text");
    client->socket = NO_SOCKET;
    client->pause = FIRST_PAUSE;
    client->random = (uint32_t)now_ms() ^ (uint32_t)(uintptr_t)client ^ 0x9e3779b9u;
    if (client->random == 0) client->random = 1;
    return client;
}

void hrm_close(hrm_client *client) {
    if (!client) return;
    if (client->socket != NO_SOCKET) {
        send_frame(client, 8, NULL, 0);
        close_socket(client->socket);
    }
    free(client);
#ifdef _WIN32
    WSACleanup();
#endif
}
