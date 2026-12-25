// Collects the texts of the dashboard in web/assets/locales/en.json, which translations start from.
//
//   bun tools/locales.ts          update en.json and say what other languages lack
//   bun tools/locales.ts --check  only fail when en.json is out of date
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

type Text = string | { one: string; other: string };

const ASSETS = join(import.meta.dir, "../web/assets");
const LOCALES = join(ASSETS, "locales");
const TEXT = String.raw`"(?:[^"\\]|\\.)*"`;
const texts: Record<string, Text> = {};
const add = (text: string) => { texts[text] ??= text; };

/** Read a template from its opening backtick on, with {0} for the first value and so on. */
function template(code: string, start: number): string {
  let text = "";
  let values = 0;
  for (let at = start + 1; code[at] !== "`"; at++) {
    if (code[at] === "\\") text += code[++at];
    else if (code.startsWith("${", at)) {
      text += `{${values++}}`;
      at = endOfValue(code, at + 2);
    } else text += code[at];
  }
  return text;
}

/** Position of the bracket that closes a value, past any strings and templates in it. */
function endOfValue(code: string, at: number): number {
  for (let depth = 1; ; at++) {
    if (code[at] === "{") depth++;
    else if (code[at] === "}" && --depth === 0) return at;
    else if (code[at] === '"' || code[at] === "`") at = endOfText(code, at);
  }
}

function endOfText(code: string, start: number): number {
  for (let at = start + 1; ; at++) {
    if (code[at] === "\\") at++;
    else if (code[at] === code[start]) return at;
    else if (code[start] === "`" && code.startsWith("${", at)) at = endOfValue(code, at + 2);
  }
}

for (const file of readdirSync(ASSETS).filter((name) => name.endsWith(".js") && name !== "i18n.js")) {
  const code = readFileSync(join(ASSETS, file), "utf8");
  for (const [, text] of code.matchAll(new RegExp(String.raw`\bt\((${TEXT})`, "g"))) add(JSON.parse(text));
  for (const { index } of code.matchAll(/(?<![\w.$])t`/g)) add(template(code, index + 1));
  const plural = new RegExp(String.raw`\bplural\([^"]*?(${TEXT}), (${TEXT})`, "g");
  for (const [, one, other] of code.matchAll(plural)) texts[JSON.parse(other)] = { one: JSON.parse(one), other: JSON.parse(other) };
}
const effects: Record<string, { label: string; group: string }> = JSON.parse(readFileSync(join(ASSETS, "effects.json"), "utf8"));
for (const { label, group } of Object.values(effects)) [label, group].forEach(add);

const sorted = Object.fromEntries(Object.entries(texts).sort(([a], [b]) => (a < b ? -1 : 1)));
const wanted = `${JSON.stringify(sorted, null, 2)}\n`;
const target = join(LOCALES, "en.json");
if (process.argv.includes("--check")) {
  if (readFileSync(target, "utf8") !== wanted) {
    console.error("web/assets/locales/en.json is out of date. Run: bun tools/locales.ts");
    process.exit(1);
  }
} else {
  writeFileSync(target, wanted);
  console.log(`en.json: ${Object.keys(sorted).length} texts`);
}

for (const file of readdirSync(LOCALES).filter((name) => name.endsWith(".json") && name !== "en.json")) {
  const known = JSON.parse(readFileSync(join(LOCALES, file), "utf8"));
  const missing = Object.keys(sorted).filter((key) => !(key in known));
  const old = Object.keys(known).filter((key) => !(key in sorted));
  console.log(`${file}: ${missing.length} missing, ${old.length} no longer used`);
  if (!process.argv.includes("--check")) for (const key of missing) console.log(`  ${JSON.stringify(key)}`);
}
