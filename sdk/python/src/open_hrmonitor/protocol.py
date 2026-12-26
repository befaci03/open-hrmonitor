"""The format on the wire. docs/SDK.md in the repository describes it."""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Literal


@dataclass(frozen=True, slots=True)
class Zone:
    name: str
    color: str
    """Such as ``#2fae8f``."""
    start: int
    """Percent of the maximum heart rate at which it begins."""


@dataclass(frozen=True, slots=True)
class Hello:
    """Zones and limits. First after connecting, and again when they change."""

    version: int
    name: str
    """What the owner called this integration."""
    alert_low: int
    """Limits in BPM, or 0 when they are off."""
    alert_high: int
    max_hr: int
    zones: tuple[Zone, ...]
    """All five of them, the easiest first."""


@dataclass(frozen=True, slots=True)
class Reading:
    device_id: int
    bpm: int
    min: int
    """Since the measurement began, like ``avg`` and ``max``."""
    avg: int
    max: int
    percent: int
    """Percent of the maximum heart rate."""
    zone: int
    """1 (easiest) to 5 (hardest)."""
    zone_name: str
    zone_color: str
    alert: Literal["low", "high"] | None
    age_ms: int
    """How old it was when it was sent."""
    hrv: int | None
    """Heart rate variability in milliseconds, if the sensor can tell."""
    battery: int | None
    """Percent, if the device can tell."""


@dataclass(frozen=True, slots=True)
class Idle:
    """Nobody is measuring."""


@dataclass(frozen=True, slots=True)
class Event:
    """Something that an automation sent."""

    name: str
    text: str


@dataclass(frozen=True, slots=True)
class Problem:
    """What the server did not like. The connection stays open."""

    message: str


@dataclass(frozen=True, slots=True)
class Pong:
    """Answer to a ping."""


Message = Hello | Reading | Idle | Event | Problem | Pong


class _Frame:
    def __init__(self, data: bytes) -> None:
        self._data = data
        self._at = 0

    def take(self, size: int) -> bytes:
        part = self._data[self._at : self._at + size]
        if len(part) < size:
            raise ValueError("The frame is too short.")
        self._at += size
        return part

    def byte(self) -> int:
        return self.take(1)[0]

    def number(self) -> int:
        value = 0
        for shift in range(0, 63, 7):
            byte = self.byte()
            value |= (byte & 0x7F) << shift
            if byte < 0x80:
                return value
        raise ValueError("The number is too large.")

    def text(self) -> str:
        return self.take(self.number()).decode()


class Decoder:
    """Reads frames. Keep one per connection, because readings refer to the zones that came before them."""

    def __init__(self) -> None:
        self._hello: Hello | None = None

    def decode(self, data: bytes) -> Message | None:
        """Returns nothing for frames that are damaged or from the future. Those are fine to skip."""
        try:
            return self._read(_Frame(data))
        except ValueError:
            return None

    def _read(self, frame: _Frame) -> Message | None:
        match frame.byte():
            case 0x01:
                version, name = frame.number(), frame.text()
                alert_low, alert_high, max_hr = (frame.number() for _ in range(3))
                starts = [0, *(frame.number() for _ in range(4))]
                colors = ["#" + frame.take(3).hex() for _ in starts]
                zones = tuple([Zone(frame.text(), color, start) for color, start in zip(colors, starts)])
                self._hello = Hello(version, name, alert_low, alert_high, max_hr, zones)
                return self._hello
            case 0x02:
                flags = frame.byte()
                hello, zone = self._hello, flags >> 4
                if hello is None or not 1 <= zone <= 5:
                    return None
                device_id, bpm, low, avg, high, age_ms = (frame.number() for _ in range(6))
                alerts: tuple[Literal["low", "high"] | None, ...] = (None, "low", "high", None)
                return Reading(
                    device_id=device_id,
                    bpm=bpm,
                    min=low,
                    avg=avg,
                    max=high,
                    percent=(bpm * 100 + hello.max_hr // 2) // max(hello.max_hr, 1),
                    zone=zone,
                    zone_name=hello.zones[zone - 1].name,
                    zone_color=hello.zones[zone - 1].color,
                    alert=alerts[flags & 3],
                    age_ms=age_ms,
                    hrv=frame.number() if flags & 4 else None,
                    battery=frame.number() if flags & 8 else None,
                )
            case 0x03:
                return Idle()
            case 0x04:
                return Event(frame.text(), frame.text())
            case 0x05:
                return Problem(frame.text())
            case 0x06:
                return Pong()
        return None


PING = b"\x12"


def encode_signal(name: str) -> bytes:
    if not re.fullmatch(r"[a-z0-9_-]{1,32}", name):
        raise ValueError("A signal needs a name of up to 32 lowercase letters, digits, dashes and underscores.")
    return bytes([0x11, len(name)]) + name.encode()


# Base91, for what lies in between and only lets text through.

_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&()*+,./:;<=>?@[]^_`{|}~\""
_DIGITS = {char: digit for digit, char in enumerate(_ALPHABET)}


def to_base91(data: bytes) -> str:
    text: list[str] = []
    queue = bits = 0
    for byte in data:
        queue |= byte << bits
        bits += 8
        if bits > 13:
            size = 13 if queue & 8191 > 88 else 14
            high, low = divmod(queue & ((1 << size) - 1), 91)
            queue >>= size
            bits -= size
            text += _ALPHABET[low], _ALPHABET[high]
    if bits:
        text.append(_ALPHABET[queue % 91])
        if bits > 7 or queue > 90:
            text.append(_ALPHABET[queue // 91])
    return "".join(text)


def from_base91(text: str) -> bytes:
    data = bytearray()
    queue = bits = 0
    low: int | None = None
    for char in text:
        digit = _DIGITS.get(char)
        if digit is None:
            raise ValueError("That is not Base91.")
        if low is None:
            low = digit
            continue
        value = low + digit * 91
        low = None
        queue |= value << bits
        bits += 13 if value & 8191 > 88 else 14
        while bits > 7:
            data.append(queue & 255)
            queue >>= 8
            bits -= 8
    if low is not None:
        data.append((queue | low << bits) & 255)
    return bytes(data)
