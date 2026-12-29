// What all pages have in common.
import { guarded, h, toast } from "/assets/dom.js";

export async function call(method, path, body) {
  let response;
  try {
    response = await fetch(path, { method, body: body === undefined ? undefined : JSON.stringify(body) });
  } catch {
    throw new Error("The gallery cannot be reached.");
  }
  const answer = await response.json().catch(() => null);
  if (response.ok) return answer;
  throw Object.assign(new Error(answer?.error ?? `The gallery answered with an error (${response.status}).`), { status: response.status });
}

const PAGES = [
  ["/", "Widgets", () => true],
  ["/account", "My widgets", ({ account }) => account],
  ["/account", "Sign in", ({ account, submissions }) => !account && submissions],
  ["/admin", "Moderation", ({ admin }) => admin],
];

/** Draw the frame around a page. `paint` fills it, and runs again when somebody signs in or out. */
export async function openPage(path, paint, look = "page") {
  let stop;
  async function refresh() {
    let state;
    try {
      state = await call("GET", "/api/state");
    } catch (error) {
      document.body.replaceChildren(h("main", { class: look }, h("h1", {}, "Something went wrong"), h("p", {}, error.message)));
      return;
    }
    stop?.();
    const main = h("main", { class: look });
    document.body.replaceChildren(
      h(
        "header",
        { class: "top" },
        h("a", { class: "brand", href: "/" }, h("img", { src: "/assets/icon.svg", alt: "" }), state.gallery),
        h("nav", { class: "nav" }, PAGES.filter(([, , isShown]) => isShown(state)).map(([href, label]) => (
          h("a", { href, "aria-current": href === path && "page" }, label)
        ))),
      ),
      main,
    );
    stop = paint(main, state, refresh);
  }
  await refresh();
}

export function copyButton(text, label = "Copy") {
  return h("button", { type: "button", class: "button", onclick: guarded(async () => {
    await navigator.clipboard.writeText(text).catch(() => { throw new Error("Copying was blocked. Select it and copy it by hand."); });
    toast("Copied.");
  }) }, label);
}

export const by = ({ author }) => `By ${author || "somebody"}`;
export const dateOf = (time) => new Date(time).toLocaleDateString("en-GB", { dateStyle: "medium" });
