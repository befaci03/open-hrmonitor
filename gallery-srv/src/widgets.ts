/** What the gallery shows, and what people send in. */
import { type Env, PUBLIC, Refused, answer, limit, textOf } from "./http";
import { needAccount } from "./sessions";
import { MAX_FILE, readWidget } from "./widget";

const MAX_LISTED = 2000;
/** So that nobody fills up the database while the owner sleeps. */
const MAX_PENDING = 100;
const MAX_PENDING_EACH = 10;
const MAX_EACH = 100;
const TOO_LARGE = "The widget is too large. Use smaller pictures and sounds.";

export interface Row {
  id: string;
  name: string;
  author: string;
  description: string;
  tags: string;
  code: number;
}

export const COLUMNS = "widgets.id, widgets.name, coalesce(accounts.name, author) AS author, description, tags, code";
/** Widgets of blocked accounts are gone for everybody. */
export const FROM = "widgets LEFT JOIN accounts ON accounts.id = account_id";
export const entry = <T extends Row>({ tags, code, ...rest }: T) => ({ ...rest, tags: JSON.parse(tags) as string[], code: code === 1 });

async function catalog(env: Env): Promise<Response> {
  const { results } = await env.DB
    .prepare(`SELECT ${COLUMNS} FROM ${FROM} WHERE approved = 1 AND coalesce(blocked, 0) = 0 ORDER BY widgets.created_at DESC LIMIT ?`)
    .bind(MAX_LISTED)
    .all<Row>();
  const submissions = env.SUBMISSIONS === "on";
  return answer({
    format: "open-hrmonitor-gallery",
    name: env.GALLERY_NAME,
    description: env.GALLERY_DESCRIPTION,
    submissions,
    // Tells dashboards that their owner has to sign in to send something.
    accounts: submissions,
    widgets: results.map(entry),
  }, 200, PUBLIC);
}

async function download(env: Env, id: string): Promise<Response> {
  const row = await env.DB
    .prepare(`SELECT file FROM ${FROM} WHERE widgets.id = ? AND approved = 1 AND coalesce(blocked, 0) = 0`)
    .bind(id)
    .first<{ file: string }>();
  if (!row) throw new Refused("There is no such widget.", 404);
  return answer(row.file, 200, PUBLIC);
}

async function submit(request: Request, env: Env): Promise<Response> {
  if (env.SUBMISSIONS !== "on") throw new Refused("This gallery does not take widgets.", 403);
  const account = await needAccount(request, env, "web", "app");
  await limit(env.SUBMIT_LIMIT, `widget ${account.id}`);
  const widget = readWidget(await textOf(request, MAX_FILE, TOO_LARGE), account.name);
  if (new TextEncoder().encode(widget.file).byteLength > MAX_FILE) throw new Refused(TOO_LARGE, 413);

  const waits = "approved = 0 AND refusal IS NULL";
  // One statement, so that many at once cannot slip past the limits.
  const { meta } = await env.DB
    .prepare(`INSERT INTO widgets (id, name, author, description, tags, code, created_at, file, account_id)
      SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9
      WHERE (SELECT count(*) FROM widgets WHERE ${waits}) < ?10
        AND (SELECT count(*) FROM widgets WHERE account_id = ?9 AND ${waits}) < ?11
        AND (SELECT count(*) FROM widgets WHERE account_id = ?9) < ?12`)
    .bind(crypto.randomUUID(), widget.name, account.name, widget.description, JSON.stringify(widget.tags), Number(widget.code), Date.now(), widget.file, account.id, MAX_PENDING, MAX_PENDING_EACH, MAX_EACH)
    .run();
  if (!meta.changes) throw new Refused("Too many widgets are waiting for a look. Delete some of yours, or try again in a few days.", 503);
  return answer({}, 201);
}

async function mine(request: Request, env: Env): Promise<Response> {
  const { id } = await needAccount(request, env, "web", "app");
  const { results } = await env.DB
    .prepare(`SELECT ${COLUMNS}, approved, refusal, widgets.created_at FROM ${FROM} WHERE account_id = ? ORDER BY widgets.created_at DESC`)
    .bind(id)
    .all<Row & { approved: number; refusal: string | null; created_at: number }>();
  return answer(results.map(({ approved, ...row }) => ({ ...entry(row), state: stateOf(approved, row.refusal) })));
}

export const stateOf = (approved: number, refusal: string | null) => (approved ? "listed" : refusal === null ? "waiting" : "refused");

async function ownFile(request: Request, env: Env, id: string): Promise<Response> {
  const account = await needAccount(request, env, "web");
  if (request.method === "DELETE") {
    const { meta } = await env.DB.prepare("DELETE FROM widgets WHERE id = ? AND account_id = ?").bind(id, account.id).run();
    if (meta.changes) return answer({});
  } else {
    const row = await env.DB.prepare("SELECT file FROM widgets WHERE id = ? AND account_id = ?").bind(id, account.id).first<{ file: string }>();
    if (row) return answer(row.file);
  }
  throw new Refused("There is no such widget.", 404);
}

export async function routeWidgets(request: Request, env: Env, path: string): Promise<Response | undefined> {
  const { method } = request;
  if (method === "GET" && path === "/gallery.json") return catalog(env);
  if (method === "POST" && path === "/widgets") return submit(request, env);
  const id = /^\/widgets\/([\w-]{1,64})\.json$/.exec(path)?.[1];
  if (id && method === "GET") return download(env, id);
  if (method === "GET" && path === "/api/mine") return mine(request, env);
  const own = /^\/api\/mine\/([\w-]{1,64})$/.exec(path)?.[1];
  if (own && ["GET", "DELETE"].includes(method)) return ownFile(request, env, own);
  return undefined;
}
