/** The page for looking at widgets that people sent in. Shows them as text, so nothing in them ever runs. */
const HTML = `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Widgets to look at</title>
<style nonce="page">
  :root { color-scheme: light dark; }
  body { max-width: 860px; margin: 0 auto; padding: 32px 20px; font: 16px/1.5 system-ui, sans-serif; }
  li { padding: 16px 0; border-top: 1px solid #8886; }
  ul { padding: 0; list-style: none; }
  h2, p { margin: 0 0 6px; }
  pre { max-height: 420px; padding: 12px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; background: #8882; }
  button, input { font: inherit; padding: 6px 12px; }
</style>
<h1>Widgets</h1>
<form><label>Admin token <input type="password" autocomplete="current-password" required></label> <button>Show</button></form>
<p role="status"></p>
<ul></ul>
<script nonce="page">
  const [form, token, state, list] = ["form", "input", "[role=status]", "ul"].map((name) => document.querySelector(name));
  const make = (tag, text, ...children) => { const node = document.createElement(tag); node.append(text, ...children); return node; };
  async function call(method, path) {
    const response = await fetch("/admin/widgets" + path, { method, headers: { Authorization: "Bearer " + token.value } });
    const body = await response.json();
    if (!response.ok) throw new Error(body.error);
    return body;
  }
  const button = (text, action) => {
    const node = make("button", text);
    node.onclick = () => action().catch((error) => { state.textContent = error.message; });
    return node;
  };
  function show(widget) {
    const { id, name, author, description, tags, code, approved } = widget;
    const item = make("li", make("h2", name), make("p", "By " + (author || "somebody") + (code ? ". Runs code: read it before you approve it." : ".")), make("p", description), make("p", tags.join(", ")));
    if (!approved) {
      item.append(
        button("Look inside", async () => {
          const { config, pictures } = await call("GET", "/" + id);
          const parts = config.mode === "code" ? Object.values(config.code ?? {}).join("\\n\\n") : JSON.stringify(config, null, 2);
          item.querySelector("pre")?.remove();
          item.append(make("pre", parts + "\\n\\n" + Object.keys(pictures).length + " pictures and sounds"));
        }), " ",
        button("Approve", async () => { await call("POST", "/" + id); await load(); }), " ",
      );
    }
    item.append(button("Delete", async () => { if (confirm("Delete " + name + "?")) { await call("DELETE", "/" + id); await load(); } }));
    return item;
  }
  async function load() {
    const widgets = await call("GET", "");
    state.textContent = widgets.filter((widget) => !widget.approved).length + " waiting, " + widgets.filter((widget) => widget.approved).length + " in the gallery";
    list.replaceChildren(...widgets.map(show));
  }
  form.onsubmit = (event) => { event.preventDefault(); load().catch((error) => { state.textContent = error.message; }); };
</script>
</html>
`;

export const ADMIN_PAGE = {
  html: HTML,
  // The page never changes and shows strangers' words only as text, so a fixed nonce does no harm.
  policy: "default-src 'none'; style-src 'nonce-page'; script-src 'nonce-page'; connect-src 'self'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'",
};
