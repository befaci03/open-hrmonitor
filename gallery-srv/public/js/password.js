/**
 * Turns a password into a key that takes long to guess, so the password itself never leaves the browser.
 * Workers may not compute for that long, at least not for free. The server hashes the key once more.
 */
const ROUNDS = 600_000;
export const SHORTEST = 10;

export async function keyOf(name, password) {
  const text = new TextEncoder();
  const secret = await crypto.subtle.importKey("raw", text.encode(password.normalize("NFC")), "PBKDF2", false, ["deriveBits"]);
  // Not the address of the gallery, so that it can move.
  const salt = text.encode(`open-hrmonitor-gallery ${name.toLowerCase()}`);
  const bits = await crypto.subtle.deriveBits({ name: "PBKDF2", hash: "SHA-256", salt, iterations: ROUNDS }, secret, 256);
  return Array.from(new Uint8Array(bits), (byte) => byte.toString(16).padStart(2, "0")).join("");
}
