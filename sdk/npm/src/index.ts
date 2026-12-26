import { Decoder, PING, encodeSignal } from "./protocol.js";
import type { AutomationEvent, Hello, Idle, Problem, Reading } from "./protocol.js";
import { overWebRtc, overWebSocket } from "./transport.js";
import type { Line } from "./transport.js";

export * from "./protocol.js";

export interface Options {
  /** Send text instead of binary, for proxies and the like that only let text through. WebSockets only. */
  text?: boolean;
  /** What to use for WebRTC outside of browsers, which bring it along. */
  RTCPeerConnection?: typeof RTCPeerConnection;
}

export interface Events {
  /** Zones and limits. First after connecting, and again when they change. */
  hello: Hello;
  reading: Reading;
  /** Nobody is measuring. */
  idle: Idle;
  /** Something that an automation sent. */
  event: AutomationEvent;
  /** What the server did not like. */
  error: Problem;
  connected: void;
  /** The line is gone. It comes back by itself, unless you closed it. */
  disconnected: void;
}

const PING_EVERY = 15_000;
const DEAD_AFTER = 40_000;
const FIRST_PAUSE = 500;
const LONGEST_PAUSE = 30_000;

/** Follows a heart rate, and connects again whenever the line breaks. */
export class HeartRate {
  /** The latest reading, or nothing while nobody is measuring. */
  reading: Reading | null = null;
  readonly #link: string;
  readonly #options: Options;
  readonly #listeners = new Map<keyof Events, Set<(payload: never) => void>>();
  #line?: Line;
  #isConnected = false;
  #isClosed = false;
  #pause = FIRST_PAUSE;
  #retry?: ReturnType<typeof setTimeout>;
  #watch?: ReturnType<typeof setInterval>;

  /** `link` is what the dashboard shows for an integration with one of the SDK protocols. */
  constructor(link: string, options: Options = {}) {
    const { protocol } = new URL(link);
    if (!["ws:", "wss:", "http:", "https:"].includes(protocol)) throw new TypeError("Use the link that the dashboard shows for your integration.");
    this.#link = link;
    this.#options = options;
    if (protocol.startsWith("http") && !this.#peer) throw new TypeError("There is no WebRTC here. Use WebSockets, or pass an RTCPeerConnection.");
    this.#connect();
  }

  get connected(): boolean {
    return this.#isConnected;
  }

  /** Listen to something. Returns a function that stops it. */
  on<Name extends keyof Events>(name: Name, listener: (payload: Events[Name]) => void): () => void {
    const all = this.#listeners.get(name) ?? new Set();
    this.#listeners.set(name, all.add(listener));
    return () => { all.delete(listener); };
  }

  /** Start the automations that wait for this signal. Returns false when there is no connection. */
  signal(name: string): boolean {
    const frame = encodeSignal(name);
    if (this.#isConnected) this.#line?.send(frame);
    return this.#isConnected;
  }

  /** Leave for good. */
  close(): void {
    this.#isClosed = true;
    clearTimeout(this.#retry);
    this.#line?.close();
  }

  get #peer(): typeof RTCPeerConnection | undefined {
    return this.#options.RTCPeerConnection ?? globalThis.RTCPeerConnection;
  }

  #emit<Name extends keyof Events>(name: Name, payload: Events[Name]): void {
    for (const listener of [...this.#listeners.get(name) ?? []]) (listener as (payload: Events[Name]) => void)(payload);
  }

  #connect(): void {
    const decoder = new Decoder();
    let lastHeard = Date.now();
    const ears = {
      opened: () => {
        lastHeard = Date.now();
        this.#isConnected = true;
        this.#emit("connected", undefined);
      },
      heard: (frame: Uint8Array) => {
        lastHeard = Date.now();
        // Only now: a server that hangs up right away should not be asked all the time.
        this.#pause = FIRST_PAUSE;
        const message = decoder.decode(frame);
        if (!message || message.type === "pong") return;
        if (message.type === "reading") this.reading = message;
        if (message.type === "idle") this.reading = null;
        this.#emit(message.type, message as never);
      },
      closed: () => {
        clearInterval(this.#watch);
        this.reading = null;
        const wasConnected = this.#isConnected;
        this.#isConnected = false;
        if (!this.#isClosed) {
          // Spread out, so that many apps do not come back in the same moment.
          this.#retry = setTimeout(() => this.#connect(), this.#pause * (0.75 + Math.random() / 2));
          this.#pause = Math.min(this.#pause * 2, LONGEST_PAUSE);
        }
        if (wasConnected) this.#emit("disconnected", undefined);
      },
    };
    const isWebRtc = this.#link.startsWith("http");
    const line = isWebRtc ? overWebRtc(this.#link, this.#peer!, ears) : overWebSocket(this.#link, this.#options.text ?? false, ears);
    this.#line = line;
    this.#watch = setInterval(() => {
      if (Date.now() - lastHeard > DEAD_AFTER) line.close();
      else line.send(PING);
    }, PING_EVERY);
  }
}
