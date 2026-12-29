/** A gallery of widgets for Open HR Monitor. The pages are in public/. See README.md for how to run your own. */
import { routeAccounts } from "./accounts";
import { routeAdmin } from "./admin";
import { type Env, Refused, answer } from "./http";
import { routeWidgets } from "./widgets";

async function route(request: Request, env: Env): Promise<Response> {
  const { pathname: path, origin } = new URL(request.url);
  // Dashboards talk to us from their server, so other websites have no business here.
  const from = request.headers.get("Origin");
  if (from && from !== origin && !["GET", "HEAD"].includes(request.method)) throw new Refused("Use the pages of this gallery.", 403);
  const found = path.startsWith("/api/admin/")
    ? await routeAdmin(request, env, path)
    : await routeWidgets(request, env, path) ?? await routeAccounts(request, env, path);
  if (!found) throw new Refused("There is nothing here.", 404);
  return found;
}

export default {
  async fetch(request, env): Promise<Response> {
    try {
      return await route(request, env);
    } catch (error) {
      if (error instanceof Refused) return answer({ error: error.message }, error.status);
      console.error(error);
      return answer({ error: "Something went wrong." }, 500);
    }
  },
} satisfies ExportedHandler<Env>;
