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
const UNUSED = `/i/${"b2".repeat(16)}`;
const file = (changes = {}) => ({ format: "open-hrmonitor-widget", version: 1, name: "Glow", config: { mode: "preset" }, pictures: {}, ...changes });
const key = (password: string) => new Bun.CryptoHasher("sha256").update(password).digest("hex");

let visitors = 0;
/** Somebody with a browser. Everybody is another visitor, so that the limits for one do not get in the way of the others. */
class Person {
  cookies = new Map<string, string>();
  headers: Record<string, string> = { Origin: BASE, "CF-Connecting-IP": `192.0.2.${++visitors}` };

  async call(method: string, path: string, body?: unknown) {
    const cookie = [...this.cookies].map(([name, value]) => `${name}=${value}`).join("; ");
    const response = await fetch(BASE + path, {
      method,
      headers: { ...this.headers, ...(cookie && { Cookie: cookie }) },
      body: body === undefined || typeof body === "string" ? body : JSON.stringify(body),
    });
    for (const line of response.headers.getSetCookie()) {
      expect(line).toMatch(/^__Host-\w+=\w*; Path=\/; Max-Age=\d+; Secure; HttpOnly; SameSite=Strict$/);
      const [, name, value] = /^([^=]+)=(\w*)/.exec(line)!;
      if (value) this.cookies.set(name!, value);
      else this.cookies.delete(name!);
    }
    return { status: response.status, body: await response.json() as any };
  }
}

async function member(name: string) {
  const person = new Person();
  const { status, body } = await person.call("POST", "/api/accounts", { name, password: key(name) });
  expect(status).toBe(201);
  return Object.assign(person, { recovery: body.recovery as string });
}

async function owner() {
  const person = new Person();
  expect((await person.call("POST", "/api/admin/session", { token: TOKEN })).status).toBe(200);
  return person;
}

const listed = async () => (await new Person().call("GET", "/gallery.json")).body;
const idOf = async (person: Person, name: string) => (await person.call("GET", "/api/mine")).body.find((one: any) => one.name === name).id as string;

test("a widget shows up once the owner approved it", async () => {
  const [yuki, admin] = [await member("yuki"), await owner()];
  const sent = file({
    name: "Glow\u0000 ", author: "somebody else", description: "Calm", tags: ["calm", 3, ""], secret: "x",
    config: { mode: "preset", preset: { heart_image: PICTURE }, code: { js: "steal()" }, layout: { elements: [{ text: "forgotten" }] } },
    pictures: { [PICTURE]: "data:image/png;base64,AAAA", [UNUSED]: "data:image/png;base64,BBBB" },
  });
  expect((await yuki.call("POST", "/widgets", sent)).status).toBe(201);
  expect(await listed()).toMatchObject({ format: "open-hrmonitor-gallery", submissions: true, accounts: true, widgets: [] });

  const id = await idOf(yuki, "Glow");
  const waiting = (await admin.call("GET", "/api/admin/widgets")).body.find((one: any) => one.id === id);
  expect(waiting).toMatchObject({ name: "Glow", author: "yuki", tags: ["calm"], code: false, state: "waiting" });
  expect((await yuki.call("GET", `/widgets/${id}.json`)).status).toBe(404);
  expect((await admin.call("GET", `/api/admin/widgets/${id}`)).status).toBe(200);
  expect((await admin.call("POST", `/api/admin/widgets/${id}/approve`)).status).toBe(200);

  expect((await listed()).widgets).toEqual([{ id, name: "Glow", author: "yuki", description: "Calm", tags: ["calm"], code: false }]);
  const { body: kept } = await new Person().call("GET", `/widgets/${id}.json`);
  expect(kept).toEqual(file({
    author: "yuki", description: "Calm", tags: ["calm"],
    config: { mode: "preset", preset: { heart_image: PICTURE } }, pictures: { [PICTURE]: "data:image/png;base64,AAAA" },
  }));

  expect((await admin.call("POST", `/api/admin/widgets/${id}/refuse`, { reason: "Too bright." })).status).toBe(200);
  expect((await listed()).widgets).toEqual([]);
  expect((await yuki.call("GET", "/api/mine")).body[0]).toMatchObject({ state: "refused", refusal: "Too bright." });

  const other = await member("mallory");
  for (const method of ["GET", "DELETE"]) expect((await other.call(method, `/api/mine/${id}`)).status).toBe(404);
  expect((await yuki.call("DELETE", `/api/mine/${id}`)).status).toBe(200);
  expect((await yuki.call("GET", "/api/mine")).body).toEqual([]);
});

test("moderating takes a session of the owner", async () => {
  const stranger = await member("stranger");
  expect((await stranger.call("POST", "/api/admin/session", { token: "wrong" })).status).toBe(401);
  // The token itself opens nothing but the door.
  stranger.headers.Authorization = `Bearer ${TOKEN}`;
  const paths = [["GET", "widgets"], ["GET", "widgets/x"], ["POST", "widgets/x/approve"], ["DELETE", "widgets/x"], ["GET", "people"], ["POST", "people/1/block"], ["DELETE", "people/1"], ["DELETE", "sessions"]];
  for (const [method, path] of paths) expect((await stranger.call(method!, `/api/admin/${path}`)).status).toBe(401);

  const [admin, phone] = [await owner(), await owner()];
  expect((await admin.call("GET", "/api/state")).body.admin).toBe(true);
  const stolen = new Map(admin.cookies);
  expect((await admin.call("DELETE", "/api/admin/session")).status).toBe(200);
  admin.cookies = stolen;
  expect((await admin.call("GET", "/api/admin/widgets")).status).toBe(401);
  expect((await phone.call("GET", "/api/admin/widgets")).status).toBe(200);

  const laptop = await owner();
  expect((await laptop.call("DELETE", "/api/admin/sessions")).status).toBe(200);
  expect((await phone.call("GET", "/api/admin/widgets")).status).toBe(401);
});

test("other websites cannot use a session", async () => {
  const admin = await owner();
  admin.headers.Origin = "https://evil.example";
  expect((await admin.call("DELETE", "/api/admin/sessions")).status).toBe(403);
  delete admin.headers.Origin;
  expect((await admin.call("DELETE", "/api/admin/sessions")).status).toBe(401);
  admin.headers.Origin = BASE;
  expect((await admin.call("GET", "/api/admin/widgets")).status).toBe(200);
});

test("names are unique and nobody can pass as us", async () => {
  await member("Taken");
  const person = new Person();
  const attempt = async (name: string, password = key("x")) => {
    person.headers["CF-Connecting-IP"] = `198.51.100.${++visitors}`;
    return (await person.call("POST", "/api/accounts", { name, password })).status;
  };
  expect(await attempt("tAKEN")).toBe(409);
  for (const name of ["admin", "Open-HRMonitor", "x", "a b c", "yuki\u200b", "-dash"]) expect(await attempt(name)).toBe(400);
  expect(await attempt("plain", "a password that was not turned into a key")).toBe(400);
});

test("a recovery code works once and ends all sessions", async () => {
  const person = await member("forgetful");
  const fresh = new Person();
  expect((await fresh.call("POST", "/api/session", { name: "forgetful", password: key("wrong") })).status).toBe(401);
  expect((await fresh.call("POST", "/api/session", { name: "nobody-here", password: key("wrong") })).status).toBe(401);
  expect((await fresh.call("POST", "/api/session", { name: "FORGETFUL", password: key("forgetful") })).body).toEqual({ name: "forgetful" });

  const recover = (code: string) => fresh.call("POST", "/api/recover", { name: "forgetful", code, password: key("new") });
  expect((await recover("AAAA-AAAA-AAAA-AAAA-AAAA")).status).toBe(401);
  const { status, body } = await recover(` ${person.recovery.toLowerCase().replaceAll("-", " ")}`);
  expect([status, body.recovery === person.recovery]).toEqual([200, false]);
  expect((await recover(person.recovery)).status).toBe(401);
  expect((await person.call("GET", "/api/mine")).status).toBe(401);
  expect((await fresh.call("GET", "/api/mine")).status).toBe(200);

  expect((await fresh.call("PUT", "/api/password", { current: key("forgetful"), password: key("newer") })).status).toBe(403);
  expect((await fresh.call("PUT", "/api/password", { current: key("new"), password: key("newer") })).status).toBe(200);
  expect((await fresh.call("DELETE", "/api/account", { current: key("newer") })).status).toBe(200);
  expect((await fresh.call("GET", "/api/state")).body.account).toBeNull();
});

test("a dashboard sends widgets for somebody who confirmed its code", async () => {
  const person = await member("streamer");
  const dashboard = new Person();
  delete dashboard.headers.Origin;
  const { body: { code, secret } } = await dashboard.call("POST", "/api/connect");
  const finish = () => dashboard.call("POST", "/api/connect/finish", { secret });
  expect((await finish()).status).toBe(202);
  expect((await dashboard.call("POST", "/api/connect/approve", { code })).status).toBe(401);
  expect((await person.call("POST", "/api/connect/approve", { code: "AAAA-AAAA" })).status).toBe(404);
  expect((await person.call("POST", "/api/connect/approve", { code: code.toLowerCase() })).status).toBe(200);
  const { body } = await finish();
  expect(body).toEqual({ name: "streamer", token: expect.stringMatching(/^[0-9a-f]{64}$/) });
  expect((await finish()).status).toBe(410);

  dashboard.headers.Authorization = `Bearer ${body.token}`;
  expect((await dashboard.call("POST", "/widgets", file({ name: "From home" }))).status).toBe(201);
  const id = await idOf(person, "From home");
  for (const [method, path] of [["DELETE", `/api/mine/${id}`], ["GET", "/api/dashboards"], ["DELETE", "/api/account"]]) {
    expect((await dashboard.call(method!, path!, method === "GET" ? undefined : { current: key("streamer") })).status).toBe(401);
  }

  const [connected] = (await person.call("GET", "/api/dashboards")).body;
  expect((await person.call("DELETE", `/api/dashboards/${connected.id}`)).status).toBe(200);
  expect((await dashboard.call("POST", "/widgets", file())).status).toBe(401);
});

test("blocking somebody hides their widgets and locks them out", async () => {
  const [person, admin] = [await member("spammer"), await owner()];
  await person.call("POST", "/widgets", file({ name: "Buy this" }));
  const id = await idOf(person, "Buy this");
  await admin.call("POST", `/api/admin/widgets/${id}/approve`);
  const isListed = async () => (await listed()).widgets.some((one: any) => one.id === id);
  expect(await isListed()).toBe(true);

  const account = (await admin.call("GET", "/api/admin/people")).body.find((one: any) => one.name === "spammer");
  expect(account).toMatchObject({ blocked: false, widgets: 1, listed: 1 });
  expect((await admin.call("POST", `/api/admin/people/${account.id}/block`)).status).toBe(200);
  expect(await isListed()).toBe(false);
  expect((await new Person().call("GET", `/widgets/${id}.json`)).status).toBe(404);
  expect((await person.call("POST", "/widgets", file())).status).toBe(401);
  const signIn = () => person.call("POST", "/api/session", { name: "spammer", password: key("spammer") });
  expect((await signIn()).status).toBe(403);

  expect((await admin.call("POST", `/api/admin/people/${account.id}/unblock`)).status).toBe(200);
  expect([await isListed(), (await signIn()).status]).toEqual([true, 200]);
  expect((await admin.call("DELETE", `/api/admin/people/${account.id}`)).status).toBe(200);
  expect(await isListed()).toBe(false);
});

test("only widgets are taken, and only from people with an account", async () => {
  expect((await new Person().call("POST", "/widgets", file())).status).toBe(401);
  const bad: [unknown, number][] = [
    ["nonsense", 400], [file({ format: "x" }), 400], [file({ name: " " }), 400], [file({ config: { mode: "virus" } }), 400],
    [file({ pictures: { "/i/x": "data:image/png;base64,AAAA" } }), 400], [file({ pictures: { [PICTURE]: "https://a.example/x.png" } }), 400],
    [file({ name: "x".repeat(1_600_000) }), 413],
  ];
  const people = [await member("tester-1"), await member("tester-2"), await member("tester-3")];
  for (const [index, [body, status]] of bad.entries()) {
    const response = await people[Math.floor(index / 3)]!.call("POST", "/widgets", body);
    expect(response).toEqual({ status, body: { error: expect.any(String) } });
  }
});

test("nobody can try or send without end", async () => {
  const person = await member("eager");
  const sent = [];
  for (let i = 0; i < 5; i++) sent.push((await person.call("POST", "/widgets", file())).status);
  expect(sent).toEqual([201, 201, 201, 429, 429]);

  // Another address each time, but always the same connection.
  const guesses = [];
  for (let i = 0; i < 12; i++) {
    const guesser = new Person();
    guesser.headers["CF-Connecting-IP"] = i % 2 ? `2001:db8::${i}` : `2001:db8:0:0:${i}::1`;
    guesses.push((await guesser.call("POST", "/api/admin/session", { token: `guess ${i}` })).status);
  }
  expect(guesses.filter((status) => status === 429)).toHaveLength(2);
});

test("pages run nothing but our own code", async () => {
  for (const path of ["/", "/account", "/admin"]) {
    const response = await fetch(BASE + path);
    expect(response.headers.get("Content-Type")).toStartWith("text/html");
    const policy = response.headers.get("Content-Security-Policy");
    expect(policy).toContain("default-src 'none'; script-src 'self'; style-src 'self';");
    expect(policy).toContain("frame-ancestors 'none'");
  }
  expect((await fetch(`${BASE}/assets/widget-view.js`)).ok).toBe(true);
});
