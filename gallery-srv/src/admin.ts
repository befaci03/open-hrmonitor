/** What only the owner of the gallery may do. */
import { type Env, Refused, answer, fieldsOf, limit, visitor } from "./http";
import { cookie, endSession, isAdmin, isSame, startSession } from "./sessions";
import { COLUMNS, FROM, type Row, entry, stateOf } from "./widgets";

async function signIn(request: Request, env: Env): Promise<Response> {
  await limit(env.LOGIN_LIMIT, `admin ${visitor(request)}`);
  const { token } = await fieldsOf(request, "token");
  if (!env.ADMIN_TOKEN || !await isSame(token.trim(), env.ADMIN_TOKEN)) throw new Refused("That token is wrong.", 401);
  return answer({}, 200, cookie("admin", await startSession(env, "admin", null)));
}

async function widgets(env: Env): Promise<Response> {
  const { results } = await env.DB
    .prepare(`SELECT ${COLUMNS}, approved, refusal, widgets.created_at, account_id FROM ${FROM}
      WHERE coalesce(blocked, 0) = 0 ORDER BY widgets.created_at LIMIT 5000`)
    .all<Row & { approved: number; refusal: string | null; created_at: number; account_id: number | null }>();
  return answer(results.map(({ approved, ...row }) => ({ ...entry(row), state: stateOf(approved, row.refusal) })));
}

async function widget(request: Request, env: Env, id: string, action: string | undefined): Promise<Response> {
  if (request.method === "GET" && !action) {
    const row = await env.DB.prepare("SELECT file FROM widgets WHERE id = ?").bind(id).first<{ file: string }>();
    if (row) return answer(row.file);
  }
  let change: D1PreparedStatement | undefined;
  if (request.method === "DELETE" && !action) change = env.DB.prepare("DELETE FROM widgets WHERE id = ?").bind(id);
  if (request.method === "POST" && action === "approve") change = env.DB.prepare("UPDATE widgets SET approved = 1, refusal = NULL WHERE id = ?").bind(id);
  if (request.method === "POST" && action === "refuse") {
    const { reason } = await fieldsOf(request, "reason");
    change = env.DB.prepare("UPDATE widgets SET approved = 0, refusal = ? WHERE id = ?").bind(reason.trim().slice(0, 300), id);
  }
  if (change && (await change.run()).meta.changes) return answer({});
  throw new Refused("There is no such widget.", 404);
}

async function people(env: Env): Promise<Response> {
  const { results } = await env.DB
    .prepare(`SELECT accounts.id, accounts.name, blocked, accounts.created_at, count(widgets.id) AS widgets, coalesce(sum(approved), 0) AS listed
      FROM accounts LEFT JOIN widgets ON account_id = accounts.id GROUP BY accounts.id ORDER BY accounts.created_at DESC LIMIT 5000`)
    .all<{ blocked: number }>();
  return answer(results.map((one) => ({ ...one, blocked: one.blocked === 1 })));
}

async function person(request: Request, env: Env, id: number, action: string | undefined): Promise<Response> {
  const isBlocking = action === "block";
  let changes: D1PreparedStatement[] | undefined;
  if (request.method === "POST" && action) {
    changes = [env.DB.prepare("UPDATE accounts SET blocked = ? WHERE id = ?").bind(Number(isBlocking), id)];
    if (isBlocking) changes.push(env.DB.prepare("DELETE FROM sessions WHERE account_id = ?").bind(id));
  }
  if (request.method === "DELETE" && !action) changes = [env.DB.prepare("DELETE FROM accounts WHERE id = ?").bind(id)];
  if (changes && (await env.DB.batch(changes))[0]?.meta.changes) return answer({});
  throw new Refused("There is no such account.", 404);
}

export async function routeAdmin(request: Request, env: Env, path: string): Promise<Response | undefined> {
  const { method } = request;
  if (path === "/api/admin/session" && method === "POST") return signIn(request, env);
  if (path === "/api/admin/session" && method === "DELETE") {
    await endSession(request, env, "admin");
    return answer({}, 200, cookie("admin", ""));
  }
  if (!await isAdmin(request, env)) throw new Refused("Sign in first.", 401);

  if (path === "/api/admin/sessions" && method === "DELETE") {
    await env.DB.prepare("DELETE FROM sessions WHERE kind = 'admin'").run();
    return answer({}, 200, cookie("admin", ""));
  }
  if (path === "/api/admin/widgets" && method === "GET") return widgets(env);
  if (path === "/api/admin/people" && method === "GET") return people(env);
  const one = /^\/api\/admin\/widgets\/([\w-]{1,64})(?:\/(approve|refuse))?$/.exec(path);
  if (one?.[1]) return widget(request, env, one[1], one[2]);
  const who = /^\/api\/admin\/people\/(\d{1,15})(?:\/(block|unblock))?$/.exec(path);
  if (who?.[1]) return person(request, env, Number(who[1]), who[2]);
  return undefined;
}
