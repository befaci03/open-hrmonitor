import { api } from "./api.js";
import { field, guarded, h, toast } from "./dom.js";
import { t } from "./i18n.js";

const MAX_BYTES = 8 * 1024 * 1024;
const ACCEPT = "image/png,image/jpeg,image/jxl,image/webp,image/avif,image/svg+xml,image/gif,.jxl,.avif";
/** Twice the width of a Stream Deck key. */
const STILL_SIZE = 288;

/** Store a picture on the server and return its address. */
export async function uploadPicture(file) {
  if (file.size > MAX_BYTES) throw new Error(t("That picture is too large. Keep it under 8 MB."));
  const { url } = await api.upload("POST", "/pictures", file);
  const still = await stillOf(url);
  await api.upload("PUT", `/pictures/${url.split("/").at(-1)}/still`, still);
  return url;
}

/** Small PNG of a picture. The OpenDeck plugin shows it, so it never has to decode AVIF or SVG. */
async function stillOf(url) {
  const image = new Image();
  image.src = url;
  try {
    await image.decode();
  } catch {
    throw new Error(t("Your browser cannot display this picture. Try another format."));
  }
  // SVGs without a size of their own report zero in some browsers.
  const [width, height] = [image.naturalWidth || STILL_SIZE, image.naturalHeight || STILL_SIZE];
  const scale = STILL_SIZE / Math.max(width, height);
  const canvas = h("canvas", { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) });
  canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
  return new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
}

/** Upload, link to or remove a picture. `onPick` gets the new address, empty when removed. */
export function pictureFields({ label, url, onPick }) {
  const root = h("div", { class: "picture-fields" });
  const pick = (next) => {
    url = next;
    onPick(next);
    render();
  };

  function render() {
    const uploaded = url.startsWith("/i/");
    const file = h("input", { type: "file", accept: ACCEPT });
    file.addEventListener("change", guarded(async () => {
      const [picture] = file.files;
      if (!picture) return;
      file.disabled = true;
      try {
        const address = await uploadPicture(picture);
        if (root.isConnected) pick(address);
      } finally {
        file.disabled = false;
        file.value = "";
      }
    }));
    const link = h("input", { type: "url", value: uploaded ? "" : url, placeholder: "https://", pattern: "https?://.+" });
    link.addEventListener("change", () => {
      if (link.checkValidity()) pick(link.value);
      else toast(t("Picture links must start with https://."), "error");
    });
    root.replaceChildren(
      field(label, file, t("PNG, JPEG, JPEG XL, WebP, AVIF, SVG or GIF, up to 8 MB.")),
      ...(url ? [h(
        "div",
        { class: "row" },
        h("img", { class: "picture-preview", src: url, alt: t("Current picture") }),
        h("button", { type: "button", class: "button button-small", onclick: () => pick("") }, t("Remove picture")),
      )] : []),
      h("details", { open: Boolean(url) && !uploaded }, h("summary", {}, t("Use a link instead")), field(t("Picture link"), link, t("Linked pictures do not show up on Stream Deck keys."))),
    );
  }
  render();
  return root;
}
