/** Small helpers for requests and answers. */

export interface Env {
  DB: D1Database;
  /** Widgets, new accounts. */
  SUBMIT_LIMIT: RateLimit;
  /** Everything that somebody could try over and over to get in. */
  LOGIN_LIMIT: RateLimit;
  GALLERY_NAME: string;
  GALLERY_DESCRIPTION: string;
  SUBMISSIONS: string;
  /** A secret. Without it, nobody can moderate. */
  ADMIN_TOKEN?: string;
}

/** Something that the visitor should know, as the answer to the request. */
export class Refused extends Error {
  constructor(message: string, readonly status = 400) {
    super(message);
  }
}

const SAFE = {
  "X-Content-Type-Options": "nosniff",
  "Content-Security-Policy": "default-src 'none'",
  "Referrer-Policy": "no-referrer",
};
export const PUBLIC = { "Cache-Control": "public, max-age=300", "Access-Control-Allow-Origin": "*" };

export function answer(body: unknown, status = 200, headers: Record<string, string> = {}): Response {
  const text = typeof body === "string" ? body : JSON.stringify(body);
  return new Response(text, { status, headers: { ...SAFE, "Content-Type": "application/json", "Cache-Control": "no-store", ...headers } });
}

/** Who to count requests for. With IPv6, one connection has more addresses than anybody could count. */
export function visitor(request: Request): string {
  const address = request.headers.get("CF-Connecting-IP") ?? "unknown";
  if (!address.includes(":")) return address;
  const [head = [], tail] = address.split("::").map((part) => part.split(":").filter(Boolean));
  const zeros = tail ? Array<string>(Math.max(0, 8 - head.length - tail.length)).fill("0") : [];
  return [...head, ...zeros, ...tail ?? []].slice(0, 4).join(":");
}

export async function limit(limiter: RateLimit, key: string): Promise<void> {
  const { success } = await limiter.limit({ key });
  if (!success) throw new Refused("That was too often. Wait a minute.", 429);
}

/** The body as text. Does not trust the length that was announced. */
export async function textOf(request: Request, most: number, problem = "That is too much."): Promise<string> {
  const chunks: Uint8Array[] = [];
  let size = Number(request.headers.get("Content-Length") ?? 0);
  if (size > most) throw new Refused(problem, 413);
  size = 0;
  for await (const chunk of request.body ?? []) {
    size += chunk.byteLength;
    if (size > most) throw new Refused(problem, 413);
    chunks.push(chunk);
  }
  return new Blob(chunks).text();
}

/** The body of a small request, with nothing but texts in it. */
export async function fieldsOf<Name extends string>(request: Request, ...names: Name[]): Promise<Record<Name, string>> {
  const body = await textOf(request, 4096).then(JSON.parse).catch(() => null) as Record<string, unknown> | null;
  return Object.fromEntries(names.map((name) => {
    const value = body?.[name];
    if (typeof value !== "string") throw new Refused(`“${name}” is missing.`);
    return [name, value];
  })) as Record<Name, string>;
}
