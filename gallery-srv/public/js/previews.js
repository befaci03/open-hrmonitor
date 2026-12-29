// Pictures of widgets. Code of strangers never runs on these pages.
import { h } from "/assets/dom.js";
import { showOffer } from "/assets/sample.js";
import { resolve } from "./look.js";

const NO_PREVIEW = "Runs code of its own, so there is no preview.";

export class Previews {
  #views = new Map();
  #waiting = new Map();
  // Each preview is a download, so only get those that somebody looks at.
  #observer = new IntersectionObserver((entries) => {
    for (const { target, isIntersecting } of entries) {
      if (!isIntersecting) continue;
      this.#observer.unobserve(target);
      const load = this.#waiting.get(target);
      this.#waiting.delete(target);
      load().then((file) => this.show(target, file), (error) => this.#say(target, error.message));
    }
  }, { rootMargin: "200px" });

  #say(stage, text) {
    stage.replaceChildren(h("p", { class: "thumb-note" }, text));
  }

  /** A place for a preview, filled by `load` once it comes into view. */
  stage(widget, load) {
    const stage = h("div", { class: "thumb backdrop-dark" });
    if (widget.code) {
      this.#say(stage, NO_PREVIEW);
    } else {
      this.#waiting.set(stage, load);
      this.#observer.observe(stage);
    }
    return stage;
  }

  show(stage, { config, pictures }) {
    this.#views.get(stage)?.destroy();
    this.#views.delete(stage);
    if (config.mode === "code") return this.#say(stage, NO_PREVIEW);
    try {
      this.#views.set(stage, showOffer(stage, resolve(config), pictures));
    } catch {
      this.#say(stage, "This widget cannot be drawn.");
    }
    return undefined;
  }

  clear() {
    for (const view of this.#views.values()) view.destroy();
    this.#views.clear();
    this.#waiting.clear();
    this.#observer.disconnect();
  }
}
