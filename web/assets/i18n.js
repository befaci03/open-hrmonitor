/**
 * Texts of the dashboard. The English text is the key, so the code stays readable, and whatever has no
 * translation yet shows up in English. docs/DEVELOPMENT.md explains how to add a language.
 */
export const LANGUAGES = [["en", "English"]];

const STORED = "language";
export const language = remembered() ?? "en";
/** For dates, times and lists. */
export const locale = language === "en" ? "en-GB" : language;
const plurals = new Intl.PluralRules(locale);
let texts = {};

function remembered() {
  try {
    return localStorage.getItem(STORED);
  } catch {
    // Widgets with code run in a sandbox that remembers nothing.
    return null;
  }
}

/** Has to happen before any other module loads, because many of them keep texts in constants. */
export async function loadTexts() {
  document.documentElement.lang = language;
  if (language === "en") return;
  const response = await fetch(`/assets/locales/${language}.json`).catch(() => null);
  if (response?.ok) texts = await response.json();
}

/** Switch to the language in the settings. Starts over, since texts are everywhere. */
export function useLanguage(wanted) {
  if (wanted === language) return;
  localStorage.setItem(STORED, wanted);
  // A browser that keeps nothing would reload forever.
  if (remembered() === wanted) location.reload();
}

const fill = (text, values) => text.replace(/\{(\d)\}/g, (_, index) => values[index]);

/** t("Save") or t`Delete ${name}?`, which is "Delete {0}?" in the translations. */
export function t(text, ...values) {
  const key = typeof text === "string" ? text : text.reduce((sum, part, index) => `${sum}{${index - 1}}${part}`);
  return fill(texts[key] ?? key, values);
}

/** plural(count, "{0} minute", "{0} minutes"). Further values become {1} and so on. */
export function plural(count, one, other, ...values) {
  const forms = texts[other] ?? { one, other };
  return fill(forms[plurals.select(count)] ?? forms.other, [count, ...values]);
}

/** "a, b and c", or "a, b or c". */
export function listOf(parts, type = "conjunction") {
  return new Intl.ListFormat(locale, { type }).format(parts);
}
