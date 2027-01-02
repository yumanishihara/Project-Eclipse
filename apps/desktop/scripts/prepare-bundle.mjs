// Collects everything the installer contains besides the application itself:
// the messaging host, the extension for each kind of browser, the llama.cpp runtime and the licenses.
//
//   node scripts/prepare-bundle.mjs [--target <triple>] [--runtime <folder>] [--cpu-only]
//
// For Windows, the CUDA backend from scripts/build-cuda.ps1 is added if it was built. A
// runtime without any GPU backend is refused unless --cpu-only confirms it.
//
// The Visual C++ runtime that llama.cpp needs is copied from the Visual Studio installation,
// because not every computer has it.
//
// For macOS, the runtime is signed with the identity in APPLE_SIGNING_IDENTITY, as Tauri does with
// the rest. Apple accepts an application only if every program in it is signed. Without an
// identity, the files keep the signature without a name that llama.cpp gave them.
//
// Without --runtime the release named in runtime.json is downloaded from GitHub and its
// SHA-256 is compared with runtime.json, or with the digest GitHub publishes for the
// file if runtime.json has none yet. Models are never downloaded.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { buildFirefoxExtension } from "./firefox-extension.mjs";
import { stampExtension } from "./stamp-extension.mjs";
import { writeNotices } from "./third-party-notices.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));
const out = join(root, "build/bundle");
const { values } = parseArgs({ options: { target: { type: "string" }, runtime: { type: "string" }, "cpu-only": { type: "boolean" } } });
const target = values.target ?? execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (.+)$/m)[1];
const windows = target.includes("windows");
const mac = target.endsWith("-apple-darwin");
const suffix = windows ? ".exe" : "";
const pinned = JSON.parse(readFileSync(join(root, "runtime.json"), "utf8"));
const { release } = pinned;
const { asset, sha256 } = mac ? pinned.macos : pinned;
if (target === "x86_64-apple-darwin" && !values.runtime) throw new Error("This llama.cpp release has no build for Intel Macs. Compile it and use --runtime <folder>.");

async function get(url, headers = {}) {
  const response = await fetch(url, { headers: { "User-Agent": "project-eclipse-build", ...headers }, signal: AbortSignal.timeout(10 * 60 * 1000) });
  if (!response.ok) throw new Error(`${url} answered ${response.status}.`);
  return response;
}

async function download() {
  const cache = join(root, "build/cache");
  const file = join(cache, asset);
  mkdirSync(cache, { recursive: true });
  let expected = sha256;
  if (!expected) {
    // Shared CI addresses quickly reach the limit for anonymous requests.
    const token = process.env.GITHUB_TOKEN;
    const { assets } = await (await get(`https://api.github.com/repos/ggml-org/llama.cpp/releases/tags/${release}`, token ? { Authorization: `Bearer ${token}` } : {})).json();
    expected = assets.find(({ name }) => name === asset)?.digest?.replace(/^sha256:/, "");
    if (!expected) throw new Error(`GitHub publishes no digest for ${asset}. Set sha256 in runtime.json.`);
    console.log(`Digest published by GitHub: ${expected}\nAdd it to runtime.json to pin the file.`);
  }
  if (!existsSync(file)) {
    console.log(`Downloading ${asset}`);
    const url = `https://github.com/ggml-org/llama.cpp/releases/download/${release}/${asset}`;
    writeFileSync(file, Buffer.from(await (await get(url)).arrayBuffer()));
  }
  const actual = createHash("sha256").update(readFileSync(file)).digest("hex");
  if (actual !== expected) {
    rmSync(file);
    throw new Error(`${asset} has the wrong SHA-256: ${actual}`);
  }
  const folder = mkdtempSync(join(cache, "runtime-"));
  if (process.platform === "win32") execFileSync(join(process.env.SystemRoot, "System32/tar.exe"), ["-xf", file, "-C", folder]);
  else if (asset.endsWith(".tar.gz")) execFileSync("tar", ["-xzf", file, "-C", folder]);
  else execFileSync("unzip", ["-q", file, "-d", folder]);
  return folder;
}

// The files Microsoft provides for shipping with an application, from the newest compiler.
function copyVisualCppRuntime(folder) {
  const vswhere = join(process.env["ProgramFiles(x86)"], "Microsoft Visual Studio/Installer/vswhere.exe");
  const find = ["-latest", "-products", "*", "-sort", "-utf8", "-find", "VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT/vcruntime140.dll"];
  const files = execFileSync(vswhere, find, { encoding: "utf8" }).split(/\r?\n/).filter(Boolean);
  const newest = files.sort((a, b) => a.localeCompare(b, "en", { numeric: true })).at(-1);
  if (!newest) throw new Error("Visual Studio has no redistributable Visual C++ runtime.");
  console.log(`Visual C++ runtime: ${dirname(newest)}`);
  for (const name of ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"]) cpSync(join(dirname(newest), name), join(folder, name));
}

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, "runtime"), { recursive: true });

execFileSync("cargo", ["build", "--locked", "--release", "-p", "eclipse-native-host", "--target", target], { cwd: root, stdio: "inherit" });
cpSync(join(root, "build", target, "release", `eclipse-native-host${suffix}`), join(out, `eclipse-native-host-${target}${suffix}`));
cpSync(join(root, "../chrome-extension"), join(out, "chrome-extension"), { recursive: true });
// Not for Firefox: it forgets an extension loaded from a folder when it closes.
stampExtension(join(out, "chrome-extension"));
buildFirefoxExtension(join(out, "firefox-extension"));

console.log(`License texts of ${writeNotices(join(out, "licenses"), target)} libraries.`);

const source = values.runtime ?? await download();
// The archive also contains other tools. Only the server and its libraries are needed.
let server = false;
for (const entry of readdirSync(source, { recursive: true, withFileTypes: true })) {
  const isServer = entry.name === `llama-server${suffix}`;
  server ||= isServer;
  // On macOS every library has three names, two of them links. It is loaded by the one with a
  // single number, which is copied as a file, because not every tool keeps links.
  const library = mac ? /^[^.]+(\.\d+)?\.dylib$/.test(entry.name) && (entry.isFile() || /\.\d+\.dylib$/.test(entry.name)) : /\.dll$/i.test(entry.name);
  if (library || (entry.isFile() && (isServer || /^LICENSE/i.test(entry.name)))) copyFileSync(join(entry.parentPath, entry.name), join(out, "runtime", entry.name)); // Follows links.
}
if (!values.runtime) rmSync(source, { recursive: true, force: true });
if (!server) throw new Error("The runtime contains no llama-server.");
const cuda = join(root, "build/cuda/runtime");
if (windows && !values["cpu-only"]) {
  if (existsSync(cuda)) cpSync(cuda, join(out, "runtime"), { recursive: true });
  else console.warn("Without CUDA: scripts/build-cuda.ps1 was not run. NVIDIA GPUs will use Vulkan.");
  if (!readdirSync(join(out, "runtime")).some((name) => /^ggml-(cuda|vulkan)/.test(name))) throw new Error("The runtime has no GPU support. Use --cpu-only if that is intended.");
}
if (mac && process.env.APPLE_SIGNING_IDENTITY) {
  const files = readdirSync(join(out, "runtime")).filter((name) => !/^LICENSE/i.test(name)).map((name) => join(out, "runtime", name));
  execFileSync("codesign", ["--force", "--options", "runtime", "--timestamp", "--sign", process.env.APPLE_SIGNING_IDENTITY, ...files], { stdio: "inherit" });
}
if (process.platform === "win32") copyVisualCppRuntime(join(out, "runtime"));
else if (windows) console.warn("Without the Visual C++ runtime, which is only available on Windows.");
console.log(`Prepared ${out} for ${target}.`);
