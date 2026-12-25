/** What a widget file has to look like before we keep it. */

export const MAX_FILE = 1_500_000;

export interface Widget {
  name: string;
  author: string;
  description: string;
  tags: string[];
  code: boolean;
  /** The file to hand out again, with nothing in it that we do not know. */
  file: string;
}

type Fields = Record<string, unknown>;

export class Refused extends Error {}

const isObject = (value: unknown): value is Fields => typeof value === "object" && value !== null && !Array.isArray(value);

function words(value: unknown, limit: number): string {
  if (typeof value !== "string") return "";
  return value.replace(/\p{C}+/gu, " ").trim().slice(0, limit);
}

export function readWidget(text: string): Widget {
  let content: unknown;
  try {
    content = JSON.parse(text);
  } catch {
    content = null;
  }
  if (!isObject(content) || content.format !== "open-hrmonitor-widget" || content.version !== 1 || !isObject(content.config)) {
    throw new Refused("This is not a widget file.");
  }
  const name = words(content.name, 64);
  if (!name) throw new Refused("The widget needs a name.");

  const { config } = content;
  const mode = config.mode ?? "preset";
  if (typeof mode !== "string" || !["preset", "custom", "code"].includes(mode)) throw new Refused("This is not a widget file.");
  // Code that is not in use would go unnoticed.
  if (mode !== "code") delete config.code;

  const pictures: Record<string, string> = {};
  for (const [path, data] of Object.entries(isObject(content.pictures) ? content.pictures : {})) {
    const isUpload = /^\/i\/[0-9a-f]{32}$/.test(path) && typeof data === "string" && /^data:(image|audio)\/[\w.+-]+;base64,[\w+/=]*$/.test(data);
    if (!isUpload) throw new Refused("A picture or sound in this widget is damaged.");
    pictures[path] = data;
  }

  const author = words(content.author, 40);
  const description = words(content.description, 300);
  const tags = (Array.isArray(content.tags) ? content.tags : []).map((tag) => words(tag, 24)).filter(Boolean).slice(0, 6);
  const file = JSON.stringify({ format: "open-hrmonitor-widget", version: 1, name, author, description, tags, config, pictures });
  return { name, author, description, tags, code: mode === "code", file };
}
