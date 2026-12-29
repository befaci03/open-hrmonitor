/**
 * Accounts of people who send in widgets. There is no email address, so a recovery code is the only way back
 * in after a forgotten password.
 */
import { type Env, Refused, answer, fieldsOf, limit, visitor } from "./http";
import { accountOf, cookie, endSession, hash, isAdmin, isSame, needAccount, randomText, startSession } from "./sessions";

const NAME = /^[A-Za-z0-9][A-Za-z0-9_-]{2,23}$/;
/** Names that somebody could pass off as ours. */
const RESERVED = /^(admin|administrator|moderator|mod|official|owner|staff|support|system|gallery|open-?hr-?monitor|anonymous|deleted)$/i;
/** What public/js/password.js makes out of a password. */
const KEY = /^[0-9a-f]{64}$/;
const CONNECT_FOR = 10 * 60_000;
const LETTERS = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

interface Secrets {
  id: number;
  name: string;
  salt: string;
  password: string;
  recovery: string;
  blocked: number;
}

const find = (env: Env, name: string) => env.DB.prepare("SELECT * FROM accounts WHERE name = ?").bind(name).first<Secrets>();

function checkKey(key: string): void {
  if (!KEY.test(key)) throw new Refused("This page is out of date. Reload it.");
}

function randomCode(length: number): string {
  const letters = Array.from(crypto.getRandomValues(new Uint8Array(length)), (byte) => LETTERS[byte % LETTERS.length]);
  return letters.join("").replace(/.{4}(?=.)/g, "$&-");
}

/** So that spaces, dashes and small letters do not matter. */
const cleanCode = (code: string) => code.toUpperCase().replace(/[^A-Z0-9]/g, "").replace(/.{4}(?=.)/g, "$&-");

async function signUp(request: Request, env: Env): Promise<Response> {
  if (env.SUBMISSIONS !== "on") throw new Refused("This gallery does not take widgets, so it has no accounts.", 403);
  await limit(env.SUBMIT_LIMIT, `account ${visitor(request)}`);
  const { name, password } = await fieldsOf(request, "name", "password");
  if (!NAME.test(name)) throw new Refused("Choose a name with 3 to 24 letters, digits, dashes and underscores.");
  if (RESERVED.test(name)) throw new Refused("That name is reserved. Choose another one.");
  checkKey(password);
  const [salt, recovery] = [randomText(16), randomCode(20)];
  const added = await env.DB
    .prepare("INSERT INTO accounts (name, salt, password, recovery, created_at) VALUES (?, ?, ?, ?, ?) ON CONFLICT DO NOTHING RETURNING id")
    .bind(name, salt, await hash(salt + password), await hash(salt + recovery), Date.now())
    .first<{ id: number }>();
  if (!added) throw new Refused("That name is taken. Choose another one.", 409);
  return answer({ name, recovery }, 201, cookie("web", await startSession(env, "web", added.id)));
}

async function guarded(request: Request, env: Env, name: string): Promise<void> {
  await limit(env.LOGIN_LIMIT, `visitor ${visitor(request)}`);
  await limit(env.LOGIN_LIMIT, `name ${name.toLowerCase().slice(0, 30)}`);
}

async function signIn(request: Request, env: Env): Promise<Response> {
  const { name, password } = await fieldsOf(request, "name", "password");
  await guarded(request, env, name);
  const account = await find(env, name);
  const isRight = await isSame(await hash((account?.salt ?? "") + password), account?.password ?? "");
  if (!account || !isRight) throw new Refused("Name or password is wrong.", 401);
  if (account.blocked) throw new Refused("The owner of this gallery has blocked this account.", 403);
  return answer({ name: account.name }, 200, cookie("web", await startSession(env, "web", account.id)));
}

/** A new password ends every session, because it often follows a leak. */
async function setPassword(env: Env, id: number, password: string): Promise<{ recovery: string; headers: Record<string, string> }> {
  checkKey(password);
  const [salt, recovery] = [randomText(16), randomCode(20)];
  await env.DB.batch([
    env.DB.prepare("UPDATE accounts SET salt = ?, password = ?, recovery = ? WHERE id = ?")
      .bind(salt, await hash(salt + password), await hash(salt + recovery), id),
    env.DB.prepare("DELETE FROM sessions WHERE account_id = ?").bind(id),
  ]);
  return { recovery, headers: cookie("web", await startSession(env, "web", id)) };
}

async function recover(request: Request, env: Env): Promise<Response> {
  const { name, code, password } = await fieldsOf(request, "name", "code", "password");
  await guarded(request, env, name);
  const account = await find(env, name);
  const isRight = await isSame(await hash((account?.salt ?? "") + cleanCode(code)), account?.recovery ?? "");
  if (!account || !isRight || account.blocked) throw new Refused("Name or recovery code is wrong.", 401);
  const { recovery, headers } = await setPassword(env, account.id, password);
  return answer({ name: account.name, recovery }, 200, headers);
}

/** The account of this session, once its password was entered again. */
async function confirmed(request: Request, env: Env, current: string): Promise<Secrets> {
  const { name } = await needAccount(request, env, "web");
  await guarded(request, env, name);
  const account = await find(env, name);
  if (!account || !await isSame(await hash(account.salt + current), account.password)) throw new Refused("The current password is wrong.", 403);
  return account;
}

async function changePassword(request: Request, env: Env): Promise<Response> {
  const { current, password } = await fieldsOf(request, "current", "password");
  const account = await confirmed(request, env, current);
  const { recovery, headers } = await setPassword(env, account.id, password);
  return answer({ recovery }, 200, headers);
}

async function removeAccount(request: Request, env: Env): Promise<Response> {
  const { current } = await fieldsOf(request, "current");
  const account = await confirmed(request, env, current);
  // Takes widgets and sessions with it.
  await env.DB.prepare("DELETE FROM accounts WHERE id = ?").bind(account.id).run();
  return answer({}, 200, cookie("web", ""));
}

// Dashboards. They show a code, their owner confirms it here, and only then do they get a token. That way,
// nobody has to type a password into something that is not this website.

async function startConnection(request: Request, env: Env): Promise<Response> {
  await limit(env.LOGIN_LIMIT, `connect ${visitor(request)}`);
  const [secret, code, now] = [randomText(), randomCode(8), Date.now()];
  await env.DB.batch([
    env.DB.prepare("DELETE FROM connections WHERE expires_at <= ?").bind(now),
    env.DB.prepare("INSERT INTO connections (hash, code, expires_at) VALUES (?, ?, ?)").bind(await hash(secret), code, now + CONNECT_FOR),
  ]);
  return answer({ code, secret }, 201);
}

async function approveConnection(request: Request, env: Env): Promise<Response> {
  const account = await needAccount(request, env, "web");
  await limit(env.LOGIN_LIMIT, `approve ${account.id}`);
  const { code } = await fieldsOf(request, "code");
  const { meta } = await env.DB
    .prepare("UPDATE connections SET account_id = ? WHERE code = ? AND account_id IS NULL AND expires_at > ?")
    .bind(account.id, cleanCode(code), Date.now())
    .run();
  if (!meta.changes) throw new Refused("That code is wrong or too old. Start again on your dashboard.", 404);
  return answer({});
}

async function finishConnection(request: Request, env: Env): Promise<Response> {
  const { secret } = await fieldsOf(request, "secret");
  const key = await hash(secret);
  const done = await env.DB
    .prepare("DELETE FROM connections WHERE hash = ? AND account_id IS NOT NULL AND expires_at > ? RETURNING account_id AS id")
    .bind(key, Date.now())
    .first<{ id: number }>();
  if (done) {
    const account = await env.DB.prepare("SELECT name FROM accounts WHERE id = ? AND NOT blocked").bind(done.id).first<{ name: string }>();
    if (account) return answer({ name: account.name, token: await startSession(env, "app", done.id) });
  }
  const waits = await env.DB.prepare("SELECT 1 FROM connections WHERE hash = ? AND expires_at > ?").bind(key, Date.now()).first();
  if (!waits) throw new Refused("That took too long. Start again.", 410);
  return answer({}, 202);
}

async function dashboards(request: Request, env: Env): Promise<Response> {
  const { id } = await needAccount(request, env, "web");
  const { results } = await env.DB
    .prepare("SELECT id, created_at FROM sessions WHERE account_id = ? AND kind = 'app' AND expires_at > ? ORDER BY created_at DESC")
    .bind(id, Date.now())
    .all();
  return answer(results);
}

async function disconnect(request: Request, env: Env, session: number): Promise<Response> {
  const { id } = await needAccount(request, env, "web");
  await env.DB.prepare("DELETE FROM sessions WHERE id = ? AND account_id = ? AND kind = 'app'").bind(session, id).run();
  return answer({});
}

async function state(request: Request, env: Env): Promise<Response> {
  const [account, admin] = await Promise.all([accountOf(request, env, "web"), isAdmin(request, env)]);
  return answer({ gallery: env.GALLERY_NAME, description: env.GALLERY_DESCRIPTION, submissions: env.SUBMISSIONS === "on", account: account?.name ?? null, admin });
}

export async function routeAccounts(request: Request, env: Env, path: string): Promise<Response | undefined> {
  const session = /^\/api\/dashboards\/(\d{1,15})$/.exec(path)?.[1];
  if (session && request.method === "DELETE") return disconnect(request, env, Number(session));
  switch (`${request.method} ${path}`) {
    case "GET /api/state": return state(request, env);
    case "POST /api/accounts": return signUp(request, env);
    case "POST /api/session": return signIn(request, env);
    case "DELETE /api/session": {
      await Promise.all([endSession(request, env, "web"), endSession(request, env, "app")]);
      return answer({}, 200, cookie("web", ""));
    }
    case "POST /api/recover": return recover(request, env);
    case "PUT /api/password": return changePassword(request, env);
    case "DELETE /api/account": return removeAccount(request, env);
    case "GET /api/dashboards": return dashboards(request, env);
    case "POST /api/connect": return startConnection(request, env);
    case "POST /api/connect/approve": return approveConnection(request, env);
    case "POST /api/connect/finish": return finishConnection(request, env);
    default: return undefined;
  }
}
