/** The format on the wire. docs/SDK.md in the repository describes it. */

export interface Zone {
  name: string;
  /** Such as `#2fae8f`. */
  color: string;
  /** Percent of the maximum heart rate at which it begins. */
  from: number;
}

export interface Hello {
  type: "hello";
  version: number;
  /** What the owner called this integration. */
  name: string;
  /** Limits in BPM, or 0 when they are off. */
  alertLow: number;
  alertHigh: number;
  maxHr: number;
  /** All five of them, the easiest first. */
  zones: Zone[];
}

export interface Reading {
  type: "reading";
  deviceId: number;
  bpm: number;
  /** Since the measurement began. */
  min: number;
  avg: number;
  max: number;
  /** Percent of the maximum heart rate. */
  percent: number;
  /** 1 (easiest) to 5 (hardest). */
  zone: number;
  zoneName: string;
  zoneColor: string;
  alert: "low" | "high" | null;
  /** How old it was when it was sent. */
  ageMs: number;
  /** Heart rate variability in milliseconds, if the sensor can tell. */
  hrv: number | null;
  /** Percent, if the device can tell. */
  battery: number | null;
}

/** Nobody is measuring. */
export interface Idle { type: "idle" }
/** Something that an automation sent. */
export interface AutomationEvent { type: "event"; name: string; text: string }
/** What the server did not like. The connection stays open. */
export interface Problem { type: "error"; message: string }
export interface Pong { type: "pong" }

export type Message = Hello | Reading | Idle | AutomationEvent | Problem | Pong;

const utf8 = new TextDecoder("utf-8", { fatal: true });

class Frame {
  #at = 0;
  constructor(readonly bytes: Uint8Array) {}

  byte(): number {
    const byte = this.bytes[this.#at++];
    if (byte === undefined) throw new RangeError("The frame is too short.");
    return byte;
  }

  number(): number {
    let value = 0;
    // No shifts: those would only do for 32 bits.
    for (let scale = 1; scale < 2 ** 53; scale *= 128) {
      const byte = this.byte();
      value += (byte & 0x7f) * scale;
      if (byte < 0x80) return value;
    }
    throw new RangeError("The number is too large.");
  }

  text(): string {
    const end = this.number() + this.#at;
    if (end > this.bytes.length) throw new RangeError("The frame is too short.");
    const text = utf8.decode(this.bytes.subarray(this.#at, end));
    this.#at = end;
    return text;
  }

  color(): string {
    return `#${[this.byte(), this.byte(), this.byte()].map((part) => part.toString(16).padStart(2, "0")).join("")}`;
  }
}

/** Reads frames. Keep one per connection, because readings refer to the zones that came before them. */
export class Decoder {
  #hello?: Hello;

  /** Returns nothing for frames that are damaged or from the future. Those are fine to skip. */
  decode(bytes: Uint8Array): Message | undefined {
    try {
      return this.#read(new Frame(bytes));
    } catch {
      return undefined;
    }
  }

  #read(frame: Frame): Message | undefined {
    switch (frame.byte()) {
      case 0x01: {
        const [version, name, alertLow, alertHigh, maxHr] = [frame.number(), frame.text(), frame.number(), frame.number(), frame.number()];
        const from = [0, frame.number(), frame.number(), frame.number(), frame.number()];
        const colors = from.map(() => frame.color());
        const zones = from.map((from, index) => ({ from, color: colors[index]!, name: frame.text() }));
        this.#hello = { type: "hello", version, name, alertLow, alertHigh, maxHr, zones };
        return this.#hello;
      }
      case 0x02: {
        const flags = frame.byte();
        const zone = flags >> 4;
        const known = this.#hello?.zones[zone - 1];
        if (!this.#hello || !known) return undefined;
        const [deviceId, bpm, min, avg, max, ageMs] = [frame.number(), frame.number(), frame.number(), frame.number(), frame.number(), frame.number()];
        const { maxHr } = this.#hello;
        return {
          type: "reading", deviceId, bpm, min, avg, max, ageMs, zone,
          percent: Math.floor((bpm * 100 + Math.floor(maxHr / 2)) / maxHr),
          zoneName: known.name,
          zoneColor: known.color,
          alert: ([null, "low", "high"] as const)[flags & 3] ?? null,
          hrv: flags & 4 ? frame.number() : null,
          battery: flags & 8 ? frame.number() : null,
        };
      }
      case 0x03: return { type: "idle" };
      case 0x04: return { type: "event", name: frame.text(), text: frame.text() };
      case 0x05: return { type: "error", message: frame.text() };
      case 0x06: return { type: "pong" };
      default: return undefined;
    }
  }
}

export const PING = new Uint8Array([0x12]);

/** Whether a signal may be called that. */
export const isSignalName = (name: string): boolean => /^[a-z0-9_-]{1,32}$/.test(name);

export function encodeSignal(name: string): Uint8Array {
  if (!isSignalName(name)) throw new TypeError("A signal needs a name of up to 32 lowercase letters, digits, dashes and underscores.");
  return new Uint8Array([0x11, name.length, ...new TextEncoder().encode(name)]);
}

// Base91, for what lies in between and only lets text through.

const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&()*+,./:;<=>?@[]^_`{|}~\"";

export function toBase91(bytes: Uint8Array): string {
  let text = "";
  let queue = 0;
  let bits = 0;
  for (const byte of bytes) {
    queue |= byte << bits;
    bits += 8;
    if (bits > 13) {
      const size = (queue & 8191) > 88 ? 13 : 14;
      const value = queue & ((1 << size) - 1);
      queue >>= size;
      bits -= size;
      text += ALPHABET[value % 91]! + ALPHABET[Math.floor(value / 91)]!;
    }
  }
  if (bits > 0) {
    text += ALPHABET[queue % 91]!;
    if (bits > 7 || queue > 90) text += ALPHABET[Math.floor(queue / 91)]!;
  }
  return text;
}

export function fromBase91(text: string): Uint8Array {
  const bytes: number[] = [];
  let queue = 0;
  let bits = 0;
  let low = -1;
  for (const char of text) {
    const digit = ALPHABET.indexOf(char);
    if (digit < 0) throw new TypeError("That is not Base91.");
    if (low < 0) {
      low = digit;
      continue;
    }
    const value = low + digit * 91;
    low = -1;
    queue |= value << bits;
    bits += (value & 8191) > 88 ? 13 : 14;
    while (bits > 7) {
      bytes.push(queue & 255);
      queue >>= 8;
      bits -= 8;
    }
  }
  if (low >= 0) bytes.push((queue | (low << bits)) & 255);
  return new Uint8Array(bytes);
}
