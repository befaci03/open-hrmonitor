// Writes service/gallery/gallery.json, the list of the widgets next to it.
//
//   bun tools/gallery.ts          update the list
//   bun tools/gallery.ts --check  only fail when it is out of date
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const GALLERY = join(import.meta.dir, "../service/gallery");
const target = join(GALLERY, "gallery.json");

const widgets = readdirSync(join(GALLERY, "widgets")).filter((name) => name.endsWith(".json")).sort().map((name) => {
  const { format, name: title, author, description, tags, config } = JSON.parse(readFileSync(join(GALLERY, "widgets", name), "utf8"));
  if (format !== "open-hrmonitor-widget" || !title || !config) throw new Error(`${name} is not a widget file.`);
  return { id: name.slice(0, -".json".length), name: title, author, description, tags, code: config.mode === "code" };
});
const wanted = `${JSON.stringify({
  format: "open-hrmonitor-gallery",
  name: "Open HR Monitor",
  description: "Widgets that come with the project.",
  submissions: false,
  widgets,
}, null, 2)}\n`;

if (!process.argv.includes("--check")) {
  writeFileSync(target, wanted);
  console.log(`gallery.json: ${widgets.length} widgets`);
} else if (readFileSync(target, "utf8") !== wanted) {
  console.error("service/gallery/gallery.json is out of date. Run: bun tools/gallery.ts");
  process.exit(1);
}
