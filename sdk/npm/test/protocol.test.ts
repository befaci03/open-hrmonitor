import { expect, test } from "bun:test";
import vectors from "../../vectors.json";
import { Decoder, HeartRate, PING, encodeSignal, fromBase91, toBase91 } from "../src/index";

const bytes = (hex: string) => Uint8Array.from(Buffer.from(hex, "hex"));
const camel = (key: string) => key.replace(/_(\w)/g, (_, letter: string) => letter.toUpperCase());

function expected(message: Record<string, any>): Record<string, unknown> {
  const { zones, ...rest } = message;
  const plain = Object.fromEntries(Object.entries(rest).map(([key, value]) => [camel(key), value]));
  if (!zones) return plain;
  const from = [0, ...zones.limits];
  return { ...plain, maxHr: zones.max_hr, zones: from.map((from, index) => ({ from, name: zones.names[index], color: zones.colors[index] })) };
}

test("frames mean what the server says", () => {
  const decoder = new Decoder();
  for (const { hex, base91, message } of vectors.to_app) {
    expect(decoder.decode(bytes(hex))).toEqual(expected(message) as never);
    expect(fromBase91(base91)).toEqual(bytes(hex));
    expect(toBase91(bytes(hex))).toBe(base91);
    // Later versions may add something at the end.
    expect(decoder.decode(bytes(`${hex}00ff`))).toEqual(expected(message) as never);
  }
  expect([encodeSignal("boo"), PING]).toEqual(vectors.from_app.map(({ hex }) => bytes(hex)));
});

test("nonsense is skipped", () => {
  const decoder = new Decoder();
  expect(decoder.decode(bytes(vectors.to_app[1]!.hex))).toBeUndefined();
  decoder.decode(bytes(vectors.to_app[0]!.hex));
  for (const hex of vectors.nonsense) expect(decoder.decode(bytes(hex))).toBeUndefined();
  expect(() => encodeSignal("No spaces")).toThrow();
  expect(() => fromBase91("'")).toThrow();
});

test("a broken line comes back", async () => {
  let visits = 0;
  const server = Bun.serve({
    port: 0,
    fetch: (request, server) => (server.upgrade(request) ? undefined : new Response("", { status: 400 })),
    websocket: {
      open(socket) {
        visits++;
        socket.send(bytes(vectors.to_app[0]!.hex));
        socket.send(bytes(vectors.to_app[1]!.hex));
        if (visits === 1) setTimeout(() => socket.terminate(), 50);
      },
      message() {},
    },
  });
  const heart = new HeartRate(`ws://localhost:${server.port}/`);
  const seen: string[] = [];
  heart.on("connected", () => seen.push("connected"));
  heart.on("disconnected", () => seen.push(`disconnected, reading ${heart.reading}`));
  const stop = heart.on("reading", ({ bpm }) => seen.push(`${bpm}`));
  while (seen.length < 5) await Bun.sleep(20);
  expect(seen).toEqual(["connected", "128", "disconnected, reading null", "connected", "128"]);
  stop();
  heart.close();
  expect(heart.connected).toBe(false);
  await Bun.sleep(900);
  expect(visits).toBe(2);
  server.stop(true);
});
