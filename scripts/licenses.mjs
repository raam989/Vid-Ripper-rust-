// Collect the licenses for the bundle: src-tauri/binaries/licenses/ (Tauri "resource", the
// "licenses" folder in the finished app). Runs in the build after fetch-tools.mjs.
// LICENSE.txt, THIRD_PARTY_LICENSES.md, licenses/*.txt: from the repo
// ffmpeg-LICENSE.txt: from the ffmpeg package (fetch-tools.mjs puts it into binaries)
//   mpv-LICENSE.txt, mac-media-libraries.txt: Mac only, the Homebrew mpv's license and the list of
//     bundled libraries (also from fetch-tools.mjs)
// rust-crates.txt: name, version and license of every Rust crate included, with its own license
//   files (with the copyright notices); identical texts only once
// npm-packages.txt: the same for the UI's JavaScript packages
// Usage: node scripts/licenses.mjs
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const out = join(root, "src-tauri", "binaries", "licenses");
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

copyFileSync(join(root, "LICENSE"), join(out, "LICENSE.txt"));
copyFileSync(join(root, "THIRD_PARTY_LICENSES.md"), join(out, "THIRD_PARTY_LICENSES.md"));
for (const f of readdirSync(join(root, "licenses"))) copyFileSync(join(root, "licenses", f), join(out, f));
for (const f of ["ffmpeg-LICENSE.txt", "mpv-LICENSE.txt", "mac-media-libraries.txt"]) {
  const src = join(root, "src-tauri", "binaries", f);
  if (existsSync(src)) copyFileSync(src, join(out, f));
}

// license files in a package folder (LICENSE, LICENSE-MIT, COPYING, NOTICE ...)
const LICENSE_FILE = /^(licen[cs]e|copying|notice|copyright|unlicense)([-_.].*)?$/i;
function licenseTexts(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir)
    .filter((f) => LICENSE_FILE.test(f) && statSync(join(dir, f)).isFile())
    .sort()
    .map((f) => readFileSync(join(dir, f), "utf8").trim());
}

/** The list of packages, then the license texts; packages with the same text are grouped. */
function writeReport(file, title, packages) {
  const groups = new Map(); // text hash -> { text, names }
  const lines = [title, "", "Package | Version | License | Source", "--- | --- | --- | ---"];
  for (const p of packages.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version))) {
    lines.push(`${p.name} | ${p.version} | ${p.license || "see text"} | ${p.source || ""}`);
    const texts = p.texts.length ? p.texts : [`(No license file in the package. License: ${p.license || "unknown"}.)`];
    for (const text of texts) {
      const key = createHash("sha256").update(text).digest("hex");
      if (!groups.has(key)) groups.set(key, { text, names: [] });
      groups.get(key).names.push(`${p.name} ${p.version}`);
    }
  }
  lines.push("", "", "License texts", "=============");
  for (const { text, names } of groups.values()) {
    lines.push("", "-".repeat(78), `Used by: ${names.join(", ")}`, "-".repeat(78), "", text);
  }
  writeFileSync(join(out, file), lines.join("\n") + "\n");
  console.log(`kész: ${file} (${packages.length} csomag, ${groups.size} különböző szöveg)`);
}

// ---------- Rust ----------
// cargo metadata gives the normal and build dependencies reachable from the root (for all
// platforms; including ones for other platforms is fine)
const meta = JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--locked"],
  { cwd: join(root, "src-tauri"), encoding: "utf8", maxBuffer: 256 * 1024 * 1024 }));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const pkgs = new Map(meta.packages.map((p) => [p.id, p]));
const seen = new Set();
const stack = [meta.resolve.root];
while (stack.length) {
  const id = stack.pop();
  if (seen.has(id)) continue;
  seen.add(id);
  for (const d of nodes.get(id).deps) {
    if (d.dep_kinds.some((k) => k.kind === null || k.kind === "build")) stack.push(d.pkg);
  }
}
seen.delete(meta.resolve.root);
writeReport("rust-crates.txt", "Rust libraries compiled into Vid-Ripper", [...seen].map((id) => {
  const p = pkgs.get(id);
  const dir = dirname(p.manifest_path);
  const texts = licenseTexts(dir);
  if (p.license_file && !texts.length) texts.push(readFileSync(join(dir, p.license_file), "utf8").trim());
  return { name: p.name, version: p.version, license: p.license, source: p.repository || `https://crates.io/crates/${p.name}`, texts };
}));

// ---------- JavaScript (the UI) ----------
// packages that end up in the UI: the runtime dependencies, Svelte and SvelteKit, and their
// dependencies (build tools such as Vite are not bundled)
const app = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
const roots = [...Object.keys(app.dependencies || {}), "svelte", "@sveltejs/kit"];
const npm = new Map();
const queue = [...roots];
while (queue.length) {
  const name = queue.shift();
  if (npm.has(name)) continue;
  const dir = join(root, "node_modules", name);
  const pj = join(dir, "package.json");
  if (!existsSync(pj)) continue;
  const p = JSON.parse(readFileSync(pj, "utf8"));
  const repo = typeof p.repository === "string" ? p.repository : p.repository?.url;
  npm.set(name, { name, version: p.version, license: typeof p.license === "string" ? p.license : p.license?.type, source: repo || `https://www.npmjs.com/package/${name}`, texts: licenseTexts(dir) });
  queue.push(...Object.keys(p.dependencies || {}));
}
// (some SvelteKit dependencies are only needed for building; listing them does no harm)
writeReport("npm-packages.txt", "JavaScript packages in the Vid-Ripper user interface", [...npm.values()]);

// readable for everyone (one of the source files was readable only by its owner)
for (const f of readdirSync(out)) chmodSync(join(out, f), 0o644);
