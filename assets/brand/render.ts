// Turns the drawings in this folder into every file that needs them. Run it after changing one:
//
//   bun assets/brand/render.ts
//
// Needs Chromium or Chrome. Set CHROME if it is not found.
import { copyFile, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const here = import.meta.dir;
const root = resolve(here, "../..");
const chrome = process.env.CHROME ?? ["chromium", "google-chrome", "chrome"].map((name) => Bun.which(name)).find(Boolean);
if (!chrome) throw new Error("Chromium was not found. Set CHROME to its path.");
const work = await mkdtemp(join(tmpdir(), "hrm-brand-"));

async function chromium(...options: string[]): Promise<string> {
  const run = Bun.spawn([
    chrome!, "--headless", "--hide-scrollbars", "--allow-file-access-from-files", "--virtual-time-budget=2000",
    `--user-data-dir=${join(work, "profile")}`, ...options,
  ], { stdout: "pipe", stderr: "ignore" });
  return new Response(run.stdout).text();
}

async function shoot(page: string, width: number, height: number): Promise<Uint8Array> {
  const output = join(work, "shot.png");
  await chromium(`--window-size=${width},${height}`, `--screenshot=${output}`, page);
  return Bun.file(output).bytes();
}

/** Draw an SVG at exactly these sizes. Screenshots cannot get that small. */
async function icons(file: string, sizes: number[]): Promise<Uint8Array[]> {
  const page = join(work, "icons.html");
  const source = Buffer.from(await Bun.file(join(here, file)).arrayBuffer()).toString("base64");
  await Bun.write(page, `<pre></pre><script>
    const image = new Image();
    image.onload = () => {
      document.querySelector("pre").textContent = ${JSON.stringify(sizes)}.map((size) => {
        const canvas = Object.assign(document.createElement("canvas"), { width: size, height: size });
        canvas.getContext("2d").drawImage(image, 0, 0, size, size);
        return canvas.toDataURL().split(",")[1];
      }).join(" ");
    };
    image.src = "data:image/svg+xml;base64,${source}";
  </script>`);
  const pictures = (await chromium("--dump-dom", `file://${page}`)).match(/<pre>(.+?)<\/pre>/)?.[1]?.split(" ") ?? [];
  if (pictures.length !== sizes.length) throw new Error(`${file} could not be drawn.`);
  return pictures.map((picture) => Buffer.from(picture, "base64"));
}

/** An .ico file is a small table of contents followed by the pictures, which may be PNGs. */
function ico(pictures: [size: number, png: Uint8Array][]): Uint8Array {
  const header = new DataView(new ArrayBuffer(6 + 16 * pictures.length));
  header.setUint16(2, 1, true);
  header.setUint16(4, pictures.length, true);
  let offset = header.byteLength;
  pictures.forEach(([size, png], index) => {
    const entry = 6 + 16 * index;
    header.setUint8(entry, size % 256); // 0 stands for 256.
    header.setUint8(entry + 1, size % 256);
    header.setUint16(entry + 4, 1, true);
    header.setUint16(entry + 6, 32, true);
    header.setUint32(entry + 8, png.length, true);
    header.setUint32(entry + 12, offset, true);
    offset += png.length;
  });
  return Buffer.concat([new Uint8Array(header.buffer), ...pictures.map(([, png]) => png)]);
}

const write = async (path: string, data: Uint8Array) => {
  await Bun.write(join(root, path), data);
  console.log(`${path} (${Math.round(data.length / 1024)} kB)`);
};

const favicon = [16, 24, 32, 48, 64, 128, 256];
const drawn = await icons("logo.svg", favicon);
await write("web/assets/favicon.ico", ico(favicon.map((size, index) => [size, drawn[index]!])));
await copyFile(join(here, "logo.svg"), join(root, "web/assets/icon.svg"));
const [touch, tizen] = await icons("app-icon.svg", [180, 117]);
await write("web/assets/app-icon.png", touch!);
await write("tizen/icon.png", tizen!);

const banner = `file://${join(here, "banner.html")}`;
await write("docs/images/banner-light.png", await shoot(banner, 1600, 400));
await write("docs/images/banner-dark.png", await shoot(`${banner}#dark`, 1600, 400));
await write("docs/images/social.png", await shoot(`${banner}#social`, 1280, 640));
await rm(work, { recursive: true });
