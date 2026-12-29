/** Who somebody is. Tokens are only stored as hashes. */
import { type Env, Refused } from "./http";

const HOUR = 3_600_000;
const LASTS = { web: 30 * 24 * HOUR, app: 365 * 24 * HOUR, admin: 12 * HOUR };
export type Kind = keyof typeof LASTS;
const COOKIES = { web: "__Host-session", admin: "__Host-admin" };

export interface Account {
  id: number;
  name: string;
}

export function randomText(bytes = 32): string {
  return crypto.getRandomValues(new Uint8Array(bytes)).toHex();
}

export async function hash(text: string): Promise<string> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))).toHex();
}

/** Compares without telling how much was right. */
export async function isSame(given: string, wanted: string): Promise<boolean> {
  const bytes = async (text: string) => crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return crypto.subtle.timingSafeEqual(await bytes(given), await bytes(wanted));
}

/** With another ADMIN_TOKEN, all sessions of the old one are worthless. */
const hashOf = (env: Env, kind: Kind, token: string) => hash(kind === "admin" ? `${token} ${env.ADMIN_TOKEN}` : token);

export async function startSession(env: Env, kind: Kind, account: number | null): Promise<string> {
  const token = randomText();
  const now = Date.now();
  await env.DB.batch([
    env.DB.prepare("DELETE FROM sessions WHERE expires_at <= ?").bind(now),
    env.DB.prepare("INSERT INTO sessions (hash, kind, account_id, created_at, expires_at) VALUES (?, ?, ?, ?, ?)")
      .bind(await hashOf(env, kind, token), kind, account, now, now + LASTS[kind]),
  ]);
  return token;
}

export function cookie(kind: "web" | "admin", token: string): Record<string, string> {
  const age = token ? LASTS[kind] / 1000 : 0;
  return { "Set-Cookie": `${COOKIES[kind]}=${token}; Path=/; Max-Age=${age}; Secure; HttpOnly; SameSite=Strict` };
}

function tokenOf(request: Request, kind: Kind): string | undefined {
  if (kind === "app") return /^Bearer ([0-9a-f]{64})$/.exec(request.headers.get("Authorization") ?? "")?.[1];
  // The browser sends cookies along whoever asks, so only our own pages may change something.
  if (!["GET", "HEAD"].includes(request.method) && request.headers.get("Origin") !== new URL(request.url).origin) return undefined;
  return new RegExp(`(?:^|; )${COOKIES[kind]}=([0-9a-f]{64})(?:;|$)`).exec(request.headers.get("Cookie") ?? "")?.[1];
}

export async function endSession(request: Request, env: Env, kind: Kind): Promise<void> {
  const token = tokenOf(request, kind);
  if (token) await env.DB.prepare("DELETE FROM sessions WHERE hash = ? AND kind = ?").bind(await hashOf(env, kind, token), kind).run();
}

export async function accountOf(request: Request, env: Env, ...kinds: ("web" | "app")[]): Promise<Account | null> {
  for (const kind of kinds) {
    const token = tokenOf(request, kind);
    if (!token) continue;
    const account = await env.DB
      .prepare(`SELECT accounts.id, name FROM sessions JOIN accounts ON accounts.id = account_id
        WHERE hash = ? AND kind = ? AND expires_at > ? AND NOT blocked`)
      .bind(await hash(token), kind, Date.now())
      .first<Account>();
    if (account) return account;
  }
  return null;
}

export async function needAccount(request: Request, env: Env, ...kinds: ("web" | "app")[]): Promise<Account> {
  const account = await accountOf(request, env, ...kinds);
  if (!account) throw new Refused("Sign in first.", 401);
  return account;
}

export async function isAdmin(request: Request, env: Env): Promise<boolean> {
  const token = env.ADMIN_TOKEN && tokenOf(request, "admin");
  if (!token) return false;
  const found = await env.DB
    .prepare("SELECT 1 FROM sessions WHERE hash = ? AND kind = 'admin' AND expires_at > ?")
    .bind(await hashOf(env, "admin", token), Date.now())
    .first();
  return found !== null;
}
