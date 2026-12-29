// Puts the parts of the dashboard that the pages here use into public/assets. Wrangler runs this by itself.
import { cpSync, mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";

const FROM = join(import.meta.dir, "../web/assets");
const TO = join(import.meta.dir, "public/assets");
const FILES = [
  "archivo.woff2", "archivo-OFL.txt", "icon.svg", "favicon.ico", "style.css", "widget.css", "effects.json", "shapes.json",
  "dom.js", "i18n.js", "sample.js", "widget-view.js", "drawers.js", "motion.js", "paint.js",
];

rmSync(TO, { recursive: true, force: true });
mkdirSync(TO, { recursive: true });
for (const file of FILES) cpSync(join(FROM, file), join(TO, file));
