import { t } from "./i18n.js";

let onSignedOut = () => {};

export function whenSignedOut(handler) {
  onSignedOut = handler;
}

async function request(method, path, body, headers = {}) {
  let response;
  try {
    response = await fetch(`/api${path}`, {
      method,
      headers,
      body,
    });
  } catch {
    throw new Error(t("The server cannot be reached. Is it still running?"));
  }
  if (response.ok) return response.status === 204 ? null : response.json();
  const problem = await response.json().catch(() => null);
  if (response.status === 401 && path !== "/login") onSignedOut();
  if (response.status === 413) throw new Error(t("That is too much data. Use smaller pictures."));
  throw new Error(problem?.error ?? t`The server answered with an error (${response.status}).`);
}

function requestJson(method, path, body) {
  if (body === undefined) return request(method, path);
  return request(method, path, JSON.stringify(body), { "Content-Type": "application/json" });
}

export const api = {
  get: (path) => request("GET", path),
  post: (path, body) => requestJson("POST", path, body),
  put: (path, body) => requestJson("PUT", path, body),
  upload: (method, path, blob) => request(method, path, blob, { "Content-Type": "application/octet-stream" }),
  delete: (path) => request("DELETE", path),
};
