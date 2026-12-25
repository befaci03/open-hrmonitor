// Runs the Worker in Cloudflare's own local runtime and talks to it like the dashboard does.
import { afterAll, beforeAll, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const PORT = 8790;
const BASE = `http://127.0.0.1:${PORT}`;
const ROOT = join(import.meta.dir, "..");
const TOKEN = "only for tests";
const state = mkdtempSync(join(tmpdir(), "gallery-"));
const env = { ...process.env, WRANGLER_SEND_METRICS: "false", CI: "1" };
let worker: Bun.Subprocess;

beforeAll(async () => {
  const wrangler = join(ROOT, "node_modules/.bin/wrangler");
  const migrated = Bun.spawnSync([wrangler, "d1", "migrations", "apply", "gallery", "--local", "--persist-to", state], { cwd: ROOT, env });
  if (!migrated.success) throw new Error(migrated.stderr.toString());
  worker = Bun.spawn(
    [wrangler, "dev", "--ip", "127.0.0.1", "--port", String(PORT), "--persist-to", state, "--var", "SUBMISSIONS:on", "--var", `ADMIN_TOKEN:${TOKEN}`],
    { cwd: ROOT, env, stdout: "ignore", stderr: "ignore" },
  );
  for (let i = 0; i < 150; i++) {
    if (await fetch(BASE).then((response) => response.ok, () => false)) return;
    await Bun.sleep(200);
  }
  throw new Error("The Worker did not start.");
}, 60_000);

afterAll(async () => {
  worker?.kill();
  await worker?.exited;
  rmSync(state, { recursive: true, force: true });
});

const PICTURE = `/i/${"a1".repeat(16)}`;
const file = (changes = {}) => ({ format: "open-hrmonitor-widget", version: 1, name: "Glow", config: { mode: "preset" }, pictures: {}, ...changes });
// Every test is another visitor, so that the limit for one does not get in the way of the others.
const send = (body: unknown, visitor: string) => fetch(`${BASE}/widgets`, {
  method: "POST",
  headers: { "CF-Connecting-IP": visitor },
  body: typeof body === "string" ? body : JSON.stringify(body),
});
const admin = (method: string, path = "", token = TOKEN) => fetch(`${BASE}/admin/widgets${path}`, { method, headers: { Authorization: `Bearer ${token}` } });
const listed = async () => (await fetch(`${BASE}/gallery.json`)).json() as Promise<{ format: string; submissions: boolean; widgets: { id: string; name: string }[] }>;

test("a widget shows up once somebody approved it", async () => {
  const sent = file({
    name: "Glow\u0000 ", author: "yuki", description: "Calm", tags: ["calm", 3, ""], secret: "x",
    config: { mode: "preset", code: { js: "steal()" } }, pictures: { [PICTURE]: "data:image/png;base64,AAAA" },
  });
  expect((await send(sent, "192.0.2.1")).status).toBe(201);
  expect(await listed()).toMatchObject({ format: "open-hrmonitor-gallery", submissions: true, widgets: [] });

  const [waiting] = await (await admin("GET")).json() as { id: string }[];
  expect(waiting).toMatchObject({ name: "Glow", author: "yuki", tags: ["calm"], code: false, approved: false });
  const path = `/${waiting!.id}`;
  expect((await fetch(`${BASE}/widgets${path}.json`)).status).toBe(404);
  expect((await admin("GET", path)).status).toBe(200);
  expect((await admin("POST", path)).status).toBe(200);

  expect((await listed()).widgets).toEqual([expect.objectContaining({ id: waiting!.id, name: "Glow" })]);
  const kept = await (await fetch(`${BASE}/widgets${path}.json`)).json() as Record<string, unknown>;
  expect(kept.config).toEqual({ mode: "preset" });
  expect(kept).not.toHaveProperty("secret");

  expect((await admin("DELETE", path)).status).toBe(200);
  expect((await listed()).widgets).toEqual([]);
});

test("moderating takes the token", async () => {
  for (const token of ["", "wrong"]) {
    for (const method of ["GET", "POST", "DELETE"]) expect((await admin(method, "/x", token)).status).toBe(401);
    expect((await admin("GET", "", token)).status).toBe(401);
  }
});

test("only widgets are taken", async () => {
  const bad = ["nonsense", file({ format: "x" }), file({ name: " " }), file({ config: { mode: "virus" } }), file({ pictures: { "/i/x": "data:image/png;base64,AAAA" } }), file({ pictures: { [PICTURE]: "https://a.example/x.png" } })];
  for (const [index, body] of bad.entries()) {
    const response = await send(body, `192.0.2.${10 + index}`);
    expect(response.status).toBe(400);
    expect(await response.json()).toHaveProperty("error");
  }
  expect((await send(file({ name: "x".repeat(1_600_000) }), "192.0.2.30")).status).toBe(413);
});

test("nobody can send in widgets without end", async () => {
  const results = [];
  for (let i = 0; i < 5; i++) results.push((await send(file(), "192.0.2.40")).status);
  expect(results).toEqual([201, 201, 201, 429, 429]);
});
