// Collects the license texts of everything that an installation of Eclipse contains and that
// somebody else wrote. Called by prepare-bundle.mjs; the folder becomes `licenses/` in the package.
//
// - application.txt is made here: the Rust libraries of this target, exactly as Cargo.lock names
//   them, with the texts their authors publish with them.
// - llama.cpp.txt and windows.txt are in the folder `licenses` of the source, because the finished
//   files of others do not contain them. They belong to the versions in runtime.json.
//
// A component without a license text stops the build, so that none can be forgotten.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const texts = join(root, "licenses");
const line = "=".repeat(80);

// These authors publish the text only in their repository.
const MISSING = [
  [/^(objc2|block2|dispatch2)(-|$)/, "objc2.txt"],
  [/^webview2-com(-|$)/, "webview2-rs.txt"],
  [/^alloc-stdlib$/, "rust-alloc-no-stdlib.txt"]
];

const read = (file) => readFileSync(file, "utf8").replaceAll("\r\n", "\n").trim();

function ownTexts(folder) {
  const names = readdirSync(folder).filter((name) => /^(licen[sc]e|unlicense|copying|copyright|notice)/i.test(name)).sort();
  return names.flatMap((name) => {
    const path = join(folder, name);
    return statSync(path).isDirectory() ? readdirSync(path).sort().map((inner) => read(join(path, inner))) : [read(path)];
  }).filter(Boolean);
}

/** `packages` as in `cargo metadata`. Components with the same text share it. */
export function notices(title, packages) {
  const shared = new Map();
  for (const { name, version, license, repository, manifest_path: manifest } of packages) {
    let found = ownTexts(dirname(manifest));
    const missing = MISSING.find(([pattern]) => pattern.test(name));
    if (!found.length && missing) found = [read(join(texts, missing[1]))];
    // This license asks to say where the source is.
    const mozilla = /MPL-2\.0/.test(license ?? "");
    if (!found.length && mozilla) found = [read(join(texts, "MPL-2.0.txt"))];
    if (!found.length) throw new Error(`${name} ${version} (${license}) contains no license text. Add it to apps/desktop/licenses and to scripts/third-party-notices.mjs.`);
    const where = mozilla ? `unmodified, source: https://crates.io/crates/${name}/${version}` : repository ?? "";
    for (const text of found) {
      const key = text.replace(/\s+/g, " ");
      if (!shared.has(key)) shared.set(key, { text, used: [] });
      shared.get(key).used.push(`${name} ${version}  [${license ?? "see below"}]  ${where}`.trimEnd());
    }
  }
  return `${title}\n\n${[...shared.values()].map(({ text, used }) => `${line}\n${used.join("\n")}\n${line}\n\n${text}\n`).join("\n")}`;
}

/** What is compiled into the programs: no tools for building, and no code that runs only there. */
export function shipped({ packages, resolve }, programs) {
  const byId = new Map(packages.map((entry) => [entry.id, entry]));
  const nodes = new Map(resolve.nodes.map((node) => [node.id, node]));
  const open = packages.filter(({ name }) => programs.includes(name)).map(({ id }) => id);
  const seen = new Set();
  while (open.length) {
    const id = open.pop();
    if (seen.has(id) || byId.get(id).targets.some(({ kind }) => kind.includes("proc-macro"))) continue;
    seen.add(id);
    for (const { pkg, dep_kinds: kinds } of nodes.get(id).deps) if (kinds.some(({ kind }) => kind === null)) open.push(pkg);
  }
  return [...seen].map((id) => byId.get(id)).filter(({ source }) => source).sort((a, b) => a.name.localeCompare(b.name, "en") || a.version.localeCompare(b.version, "en"));
}

export function writeNotices(out, target) {
  const { release } = JSON.parse(readFileSync(join(root, "runtime.json"), "utf8"));
  if (!read(join(texts, "llama.cpp.txt")).includes(`llama.cpp and ggml ${release} `)) throw new Error(`licenses/llama.cpp.txt does not belong to ${release}. See THIRD-PARTY.md.`);
  const metadata = JSON.parse(execFileSync("cargo", ["metadata", "--locked", "--format-version", "1", "--filter-platform", target], { cwd: root, encoding: "utf8", maxBuffer: 256 * 1024 * 1024 }));
  const api = join(root, "node_modules/@tauri-apps/api/package.json");
  const { name, version, license } = JSON.parse(readFileSync(api, "utf8"));
  const packages = [
    ...shipped(metadata, ["eclipse-desktop", "eclipse-native-host"]),
    { name, version, license, repository: "https://github.com/tauri-apps/tauri", manifest_path: api }
  ];
  mkdirSync(out, { recursive: true });
  const title = `Third-party software in the programs of Eclipse for ${target}\n\nEach component keeps its own license. Where a component offers several, all texts are included.`;
  const rust = `${line}\nRust standard library  [MIT OR Apache-2.0]  https://github.com/rust-lang/rust\n${line}\n\n${read(join(texts, "rust.txt"))}\n`;
  writeFileSync(join(out, "application.txt"), `${notices(title, packages)}\n${rust}`);
  copyFileSync(join(texts, "llama.cpp.txt"), join(out, "llama.cpp.txt"));
  if (target.includes("windows")) copyFileSync(join(texts, "windows.txt"), join(out, "windows.txt"));
  return packages.length;
}
