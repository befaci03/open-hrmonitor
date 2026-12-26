import { beforeAll, expect, test } from "bun:test";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import vectors from "../../vectors.json";

const ROOT = join(import.meta.dir, "..");
const program = join(mkdtempSync(join(tmpdir(), "hrmonitor-c-")), "check");
const bytes = (hex: string) => Uint8Array.from(Buffer.from(hex, "hex"));
const compile = (...options: string[]) => {
  const { success, stderr } = Bun.spawnSync(["cc", "-Wall", "-Wextra", "-Wpedantic", "-Wshadow", "-Werror", ...options], { cwd: ROOT });
  if (!success) throw new Error(stderr.toString());
};

beforeAll(() => {
  compile("-std=c99", "-g", "-fsanitize=address,undefined", "-fno-sanitize-recover", "test/check.c", "hrmonitor.c", "-o", program);
  compile("-std=c11", "-fsyntax-only", "examples/print.c", "hrmonitor.c");
});

async function decode(frames: string[]): Promise<string[]> {
  const check = Bun.spawn([program, "decode"], { stdin: new Blob([frames.map((frame) => `${frame}\n`).join("")]), stdout: "pipe" });
  const output = await new Response(check.stdout).text();
  expect(await check.exited).toBe(0);
  expect(output).not.toMatch(/bad|broken|no link/);
  return output.trimEnd().split("\n");
}

/** The library leaves names to the zones, and uses -1 for what is missing. */
function expected({ zone_name: _name, zone_color: _color, ...message }: Record<string, unknown>) {
  return message.type === "reading" ? { ...message, hrv: message.hrv ?? -1, battery: message.battery ?? -1 } : message;
}

test("frames mean what the server says", async () => {
  // Later versions may add something at the end.
  const lines = await decode(vectors.to_app.flatMap(({ hex }) => [hex, `${hex}00ff`]));
  for (const [index, { base91, message }] of vectors.to_app.entries()) {
    expect(JSON.parse(lines[index * 4]!)).toEqual(expected(message));
    expect(JSON.parse(lines[index * 4 + 2]!)).toEqual(expected(message));
    expect(lines[index * 4 + 1]).toBe(base91);
  }
});

test("nonsense is skipped", async () => {
  const [hello, reading] = vectors.to_app;
  const lines = await decode([reading!.hex, hello!.hex, ...vectors.nonsense]);
  const kinds = lines.filter((_, index) => index % 2 === 0).map((line) => JSON.parse(line).type);
  expect(kinds).toEqual(["nothing", "hello", ...vectors.nonsense.map(() => "nothing")]);
});

test("nothing that comes in can do harm", async () => {
  let seed = 7;
  const random = (below: number) => { seed = (seed * 48271) % 2147483647; return seed % below; };
  const frames = Array.from({ length: 20_000 }, () => {
    const frame = bytes(vectors.to_app[random(vectors.to_app.length)]!.hex).slice(0, 1 + random(120));
    for (let changes = random(4); changes > 0; changes--) frame[random(frame.length)] = random(256);
    return Buffer.from(frame).toString("hex");
  });
  // Far more text than there is room for, cut off between two characters.
  const long = (text: string) => { const size = Buffer.byteLength(text); return Buffer.concat([Buffer.from([0x05, (size & 0x7f) | 0x80, size >> 7]), Buffer.from(text)]).toString("hex"); };
  const lines = await decode([...frames, long("♥".repeat(1000))]);
  expect(JSON.parse(lines.at(-2)!).message).toBe("♥".repeat(341));
});

for (const text of [false, true]) {
  test(`a broken line comes back, with ${text ? "text" : "binary"}`, async () => {
    const heard: unknown[] = [];
    const [signal, ping] = vectors.from_app;
    const pick = ({ hex, base91 }: { hex: string; base91: string }) => (text ? base91 : bytes(hex));
    const server = Bun.serve({
      port: 0,
      fetch: (request, server) => (server.upgrade(request) ? undefined : new Response("", { status: 400 })),
      websocket: {
        open(socket) {
          socket.ping("x");
          for (const one of vectors.to_app.slice(0, 2)) socket.send(pick(one));
        },
        message(socket, data) {
          heard.push(typeof data === "string" ? data : new Uint8Array(data));
          socket.close();
        },
        pong(_, data) { heard.push(data.toString()); },
      },
    });
    const check = Bun.spawn([program, "follow", `ws://localhost:${server.port}/${text ? "?text" : ""}`], { stdout: "pipe" });
    const output = await new Response(check.stdout).text();
    expect(await check.exited).toBe(0);
    const kinds = output.trimEnd().split("\n").map((line) => JSON.parse(line).type);
    expect(kinds).toEqual(["connected", "hello", "reading", "disconnected", "connected", "hello", "reading"]);
    await Bun.sleep(100);
    expect(heard).toEqual(["x", pick(signal!), "x", pick(signal!)]);
    expect(ping!.hex).toBe("12");
    server.stop(true);
  });
}
