// Widgets as files, to move them to another server or share them. Uploaded pictures and sounds come along.
import { api } from "./api.js";
import { confirmAction, h } from "./dom.js";
import { t } from "./i18n.js";
import { uploadPicture } from "./pictures.js";

const FORMAT = "open-hrmonitor-widget";
const MAX_FILE = 100 * 1024 * 1024;
const PICTURE = /\/i\/[0-9a-f]{32}/g;

const picturesOf = (config) => [...new Set(JSON.stringify(config).match(PICTURE) ?? [])];

function toDataUrl(blob) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result);
    reader.onerror = () => reject(new Error(t("A picture could not be read.")));
    reader.readAsDataURL(blob);
  });
}

/** Uploads are told apart by what their file says. The server looks at the content again. */
async function upload(url) {
  const blob = fromDataUrl(url);
  return url.startsWith("data:audio/") ? (await api.upload("POST", "/sounds", blob)).url : uploadPicture(blob);
}

function fromDataUrl(url) {
  const data = /^data:[\w/+.-]*;base64,([\w+/=]*)$/.exec(url)?.[1];
  if (data === undefined) throw new Error(t("A picture in this file is damaged."));
  return new Blob([Uint8Array.from(atob(data), (char) => char.charCodeAt(0))]);
}

/** Everything it takes to rebuild a widget. Its links stay out of it, since they are secrets. */
export async function packWidget(name, config, onlyUsed = false) {
  if (onlyUsed) {
    // Other modes may hold things that the owner has long forgotten about.
    const { layout, code, ...rest } = config;
    config = { ...rest, ...{ preset: {}, custom: { layout }, code: { code } }[config.mode] };
    if (config.mode === "custom") delete config.preset;
  }
  const pictures = {};
  for (const path of picturesOf(config)) {
    const response = await fetch(path);
    if (response.ok) pictures[path] = await toDataUrl(await response.blob());
  }
  return { format: FORMAT, version: 1, name, config, pictures };
}

export async function exportWidget(name, config) {
  const blob = new Blob([JSON.stringify(await packWidget(name, config))], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  h("a", { href: url, download: `${name.replace(/[^\p{L}\p{N} _-]/gu, "").trim() || "widget"}.hrwidget.json` }).click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

export async function importWidget(file) {
  if (file.size > MAX_FILE) throw new Error(t("That file is too large to be a widget."));
  return addWidget(await file.text().then(JSON.parse).catch(() => null));
}

/** Create a widget from the content of a file. Returns nothing when the owner changes their mind. */
export async function addWidget(content) {
  if (content?.format !== FORMAT || typeof content.config !== "object" || !content.config) {
    throw new Error(t("That is not a widget file. Use one made with “Save to a file”."));
  }

  // Widgets often come from strangers. The sandbox protects the account, but not the reading itself.
  // It counts even in the other modes, because one click on "Custom with code" would run it.
  const template = (await api.post("/widgets/preview", { mode: "code" })).code;
  const { code } = content.config;
  if (code && ["html", "css", "js"].some((part) => code[part] !== template[part])) {
    const sure = await confirmAction({
      title: t("This widget contains code"),
      body: t("It cannot touch your account, but it can see your heart rate and send it to someone. Only import it if you trust where it comes from."),
      action: t("Import it"),
    });
    if (!sure) return undefined;
  }

  const moved = {};
  for (const path of picturesOf(content.config)) {
    const data = content.pictures?.[path];
    moved[path] = typeof data === "string" ? await upload(data) : "";
  }
  const config = JSON.parse(JSON.stringify(content.config).replace(PICTURE, (path) => moved[path]));
  const name = String(content.name ?? "").slice(0, 64).trim() || t("Imported widget");
  return api.post("/widgets", { name, device_id: null, config });
}
