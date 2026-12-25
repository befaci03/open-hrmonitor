/** A gallery of widgets for Open HR Monitor. See README.md for how to run your own. */
import { ADMIN_PAGE } from "./admin";
import { MAX_FILE, Refused, readWidget } from "./widget";

export interface Env {
  DB: D1Database;
  SUBMIT_LIMIT: RateLimit;
  ADMIN_LIMIT: RateLimit;
  GALLERY_NAME: string;
  GALLERY_DESCRIPTION: string;
  SUBMISSIONS: string;
  /** A secret. Without it, nobody can moderate. */
  ADMIN_TOKEN?: string;
}

/** So that nobody fills up the database while the owner sleeps. */
const MAX_PENDING = 100;
const MAX_LISTED = 2000;

interface Row {
  id: string;
  name: string;
  author: string;
  description: string;
  tags: string;
  code: number;
}

const COLUMNS = "id, name, author, description, tags, code";
const entry = ({ tags, code, ...rest }: Row) => ({ ...rest, tags: JSON.parse(tags) as string[], code: code === 1 });

const SAFE = {
  "X-Content-Type-Options": "nosniff",
  "Content-Security-Policy": "default-src 'none'",
  "Referrer-Policy": "no-referrer",
};

function answer(body: unknown, status = 200, headers: Record<string, string> = {}): Response {
  return Response.json(body, { status, headers: { ...SAFE, "Cache-Control": "no-store", ...headers } });
}

const refuse = (status: number, error: string) => answer({ error }, status);
const PUBLIC = { "Cache-Control": "public, max-age=300", "Access-Control-Allow-Origin": "*" };

/** The body as text, or nothing when it is too large. Does not trust the length that was announced. */
async function bodyOf(request: Request): Promise<string | undefined> {
  if (Number(request.headers.get("Content-Length") ?? 0) > MAX_FILE) return undefined;
  const chunks: Uint8Array[] = [];
  let size = 0;
  for await (const chunk of request.body ?? []) {
    size += chunk.byteLength;
    if (size > MAX_FILE) return undefined;
    chunks.push(chunk);
  }
  return new Blob(chunks).text();
}

async function catalog(env: Env): Promise<Response> {
  const { results } = await env.DB
    .prepare(`SELECT ${COLUMNS} FROM widgets WHERE approved = 1 ORDER BY created_at DESC LIMIT ?`)
    .bind(MAX_LISTED)
    .all<Row>();
  return answer({
    format: "open-hrmonitor-gallery",
    name: env.GALLERY_NAME,
    description: env.GALLERY_DESCRIPTION,
    submissions: env.SUBMISSIONS === "on",
    widgets: results.map(entry),
  }, 200, PUBLIC);
}

async function submit(request: Request, env: Env): Promise<Response> {
  if (env.SUBMISSIONS !== "on") return refuse(403, "This gallery does not take widgets.");
  const { success } = await env.SUBMIT_LIMIT.limit({ key: request.headers.get("CF-Connecting-IP") ?? "unknown" });
  if (!success) return refuse(429, "That was a lot of widgets. Wait a minute.");
  const text = await bodyOf(request);
  if (text === undefined) return refuse(413, "The widget is too large. Use smaller pictures and sounds.");

  const widget = readWidget(text);
  const size = new TextEncoder().encode(widget.file).byteLength;
  if (size > MAX_FILE) return refuse(413, "The widget is too large. Use smaller pictures and sounds.");
  // One statement, so that many at once cannot slip past the limit.
  const { meta } = await env.DB
    .prepare(`INSERT INTO widgets (${COLUMNS}, created_at, file)
      SELECT ?, ?, ?, ?, ?, ?, ?, ? WHERE (SELECT count(*) FROM widgets WHERE approved = 0) < ?`)
    .bind(crypto.randomUUID(), widget.name, widget.author, widget.description, JSON.stringify(widget.tags), Number(widget.code), Date.now(), widget.file, MAX_PENDING)
    .run();
  if (!meta.changes) return refuse(503, "Too many widgets are waiting for a look. Try again in a few days.");
  return answer({}, 201);
}

async function isAdmin(request: Request, env: Env): Promise<boolean> {
  if (!env.ADMIN_TOKEN) return false;
  const digest = (text: string) => crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  const [given, wanted] = await Promise.all([digest(request.headers.get("Authorization") ?? ""), digest(`Bearer ${env.ADMIN_TOKEN}`)]);
  return crypto.subtle.timingSafeEqual(given, wanted);
}

async function fileOf(env: Env, id: string, approved: number, headers = {}): Promise<Response> {
  const row = await env.DB.prepare("SELECT file FROM widgets WHERE id = ? AND approved = ?").bind(id, approved).first<{ file: string }>();
  if (!row) return refuse(404, "There is no such widget.");
  return new Response(row.file, { headers: { ...SAFE, "Content-Type": "application/json", "Cache-Control": "no-store", ...headers } });
}

async function moderate(request: Request, env: Env, path: string): Promise<Response> {
  const { success } = await env.ADMIN_LIMIT.limit({ key: request.headers.get("CF-Connecting-IP") ?? "unknown" });
  if (!success) return refuse(429, "Too many requests. Wait a minute.");
  if (!await isAdmin(request, env)) return refuse(401, "That token is wrong.");

  if (path === "/admin/widgets" && request.method === "GET") {
    const { results } = await env.DB
      .prepare(`SELECT ${COLUMNS}, approved FROM widgets ORDER BY approved, created_at DESC LIMIT ?`)
      .bind(MAX_LISTED)
      .all<Row & { approved: number }>();
    return answer(results.map(({ approved, ...row }) => ({ ...entry(row), approved: approved === 1 })));
  }
  const id = /^\/admin\/widgets\/([\w-]{1,64})$/.exec(path)?.[1];
  if (!id) return refuse(404, "There is nothing here.");
  if (request.method === "GET") return fileOf(env, id, 0);
  const statement = {
    POST: "UPDATE widgets SET approved = 1 WHERE id = ?",
    DELETE: "DELETE FROM widgets WHERE id = ?",
  }[request.method];
  if (!statement) return refuse(405, "That does not work here.");
  const { meta } = await env.DB.prepare(statement).bind(id).run();
  return meta.changes ? answer({}) : refuse(404, "There is no such widget.");
}

async function route(request: Request, env: Env): Promise<Response> {
  const { pathname: path } = new URL(request.url);
  if (path.startsWith("/admin/")) return moderate(request, env, path);
  if (path === "/widgets" && request.method === "POST") return submit(request, env);
  if (request.method !== "GET" && request.method !== "HEAD") return refuse(405, "That does not work here.");
  if (path === "/gallery.json") return catalog(env);
  if (path === "/admin") {
    const headers = { ...SAFE, "Content-Security-Policy": ADMIN_PAGE.policy, "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" };
    return new Response(ADMIN_PAGE.html, { headers });
  }
  const id = /^\/widgets\/([\w-]{1,64})\.json$/.exec(path)?.[1];
  if (id) return fileOf(env, id, 1, PUBLIC);
  if (path === "/") return new Response(`${env.GALLERY_NAME}\n\nAdd this address in Open HR Monitor, under Settings, Online.\n`, { headers: SAFE });
  return refuse(404, "There is nothing here.");
}

export default {
  async fetch(request, env): Promise<Response> {
    try {
      return await route(request, env);
    } catch (error) {
      if (error instanceof Refused) return refuse(400, error.message);
      console.error(error);
      return refuse(500, "Something went wrong.");
    }
  },
} satisfies ExportedHandler<Env>;
