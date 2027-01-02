// The desktop windows in Chromium, connected to the real engine through the headless backend. Each
// test file is a process of its own, so there is one application for each.
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { build, startBackend, until } from "./harness.mjs";

const { chromium } = createRequire(import.meta.url)("playwright");
const dist = fileURLToPath(new URL("../../../apps/desktop/ui/dist/", import.meta.url));
export const shots = process.env.ECLIPSE_SCREENSHOTS;
let directory;
export let backend;
let browser;
let server;
/** The windows of the application by name. */
export const windows = {};
export const problems = [];
export const calls = [];
/** What the application itself knows, without the engine. */
export const shell = { message: null, page: "", startsAtSignIn: true, setupFile: null, problem: null, /** Another system than the one of the test. */ system: {} };

// Stands for Hugging Face, with a file that is only a header. The second half waits.
let modelServer;
/** `release` sends the second half. */
export const models = { release: null };
const modelFile = Buffer.concat(["GGUF", 3, 0n, 1n, "general.architecture", 8, "simulated"].flatMap((part, index) => {
  if (index === 0) return [Buffer.from(part)];
  const bytes = Buffer.alloc(typeof part === "number" ? 4 : 8);
  if (typeof part === "number") bytes.writeUInt32LE(part);
  else bytes.writeBigUInt64LE(typeof part === "bigint" ? part : BigInt(part.length));
  return typeof part === "string" ? [bytes, Buffer.from(part)] : [bytes];
}).concat(Buffer.alloc(3_000_000, 7)));

async function serveModel(request, response) {
  if (request.url.startsWith("/api/models/")) {
    const file = { rfilename: "Test-Q4_K_M.gguf", lfs: { size: modelFile.length, sha256: createHash("sha256").update(modelFile).digest("hex") } };
    return response.end(JSON.stringify({ sha: "a".repeat(40), tags: ["license:apache-2.0"], siblings: [file] }));
  }
  const from = Number(/bytes=(\d+)-/.exec(request.headers.range ?? "")?.[1] ?? 0);
  response.writeHead(from ? 206 : 200, { "Content-Length": modelFile.length - from, ...(from && { "Content-Range": `bytes ${from}-${modelFile.length - 1}/${modelFile.length}` }) });
  if (from === 0) {
    response.write(modelFile.subarray(0, 1_500_000));
    return;
  }
  await new Promise((resolve) => { models.release = resolve; });
  response.end(modelFile.subarray(from));
}

async function invoke(command, values) {
  calls.push({ command, ...values });
  if (command === "snapshot") return { ...await backend.snapshot(), ...shell.system };
  if (command === "dispatch") { await backend.send({ action: values.action }); return { ...await backend.snapshot(), ...shell.system }; }
  if (command === "dispute") return backend.send({ dispute: values });
  if (command === "autostart") return shell.startsAtSignIn = values.enabled ?? shell.startsAtSignIn;
  if (command === "choose_file") return values.kind === "application" ? "Chosen Tool.exe" : "";
  if (command === "message") return shell.message;
  if (command === "show_message") { shell.message = values.message; void emit("message-changed"); return null; }
  if (command === "open_settings") { shell.page = values.page; return null; }
  if (command === "settings_page") return shell.page;
  if (command === "updates") return { configured: false, phase: "idle", version: null, notes: null, received: 0, total: 0, message: null };
  if (command === "installed_apps") return [{ name: "Synthetic Game", program: "synthetic-game" }, { name: "Notes", program: "notes" }];
  if (command === "setup_file") return shell.setupFile;
  if (command === "delete_setup_file") {
    if (shell.problem) throw new Error(JSON.stringify(shell.problem));
    shell.setupFile = null;
    return null;
  }
  if (command === "begin_using") { await backend.send({ action: { type: "finishSetup" } }); return null; }
  if (command === "licenses") return "MIT License <b>synthetic</b>";
  return null;
}
export const called = (command) => calls.filter((call) => call.command === command);

export async function open(name, size, path = `${name}.html`) {
  const page = await browser.newPage({ viewport: size, deviceScaleFactor: shots ? 2 : 1 });
  page.setDefaultTimeout(5000);
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (line) => { if (line.type() === "error") problems.push(line.text()); });
  await page.exposeFunction("eclipseInvoke", async (command, values) => {
    try { return { value: await invoke(command, values) }; } catch (error) { return { error: JSON.parse(error.message) }; }
  });
  await page.addInitScript(() => {
    const callbacks = new Map();
    const listeners = [];
    let running = 0;
    // Also waits until the answers were drawn.
    globalThis.emitted = async (event) => {
      for (const listener of listeners) if (listener.event === event) callbacks.get(listener.handler)({ event, payload: null });
      do await new Promise((resolve) => setTimeout(resolve, 5)); while (running);
    };
    globalThis.__TAURI_INTERNALS__ = {
      transformCallback(callback) { callbacks.set(callbacks.size + 1, callback); return callbacks.size; },
      async invoke(command, values) {
        if (command === "plugin:event|listen") return listeners.push(values);
        if (command.startsWith("plugin:event")) return 1;
        running += 1;
        const result = await globalThis.eclipseInvoke(command, values ?? {}).finally(() => { running -= 1; });
        if (result.error) throw result.error;
        return result.value;
      }
    };
  });
  await page.goto(`http://127.0.0.1:${server.address().port}/${path}`);
  windows[name] = page;
  return page;
}
export const emit = (event) => Promise.all(Object.values(windows).map((page) => page.evaluate((name) => emitted(name), event)));
export const changed = () => emit("state-changed");
export const shot = (page, name) => shots && page.screenshot({ path: join(shots, `${name}.png`), omitBackground: true });
/** The state changes without an event in this test, because there is no shell that sends one. */
/** Waits for the engine, whose news the test has to pass on. The windows then show it too. */
export async function eventually(check, label, timeout) {
  const result = await until(async () => { await changed(); return check(); }, label, timeout);
  await changed();
  return result;
}
export const state = () => backend.snapshot();

/** `options`: of the backend, such as `--no-model`. */
export async function begin(...options) {
  build();
  directory = mkdtempSync(join(tmpdir(), "eclipse-ui-"));
  modelServer = createServer(serveModel).listen(0, "127.0.0.1");
  await until(() => modelServer.address(), "the server for models");
  process.env.ECLIPSE_TEST_MODEL_SOURCE = `http://127.0.0.1:${modelServer.address().port}`;
  backend = await startBackend(directory, options);
  const csp = JSON.parse(readFileSync(new URL("../../../apps/desktop/src-tauri/tauri.conf.json", import.meta.url), "utf8")).app.security.csp;
  server = createServer((request, response) => {
    const path = new URL(request.url, "http://x").pathname;
    const type = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml" }[extname(path)];
    if (!type) return response.writeHead(404).end();
    response.writeHead(200, { "Content-Type": type, "Content-Security-Policy": csp });
    response.end(readFileSync(join(dist, path)));
  }).listen(0, "127.0.0.1");
  browser = await chromium.launch();
}

/** The same data in a new process, as after a restart of the computer. */
export async function restart(...options) {
  await Promise.all(Object.values(windows).map((page) => page.close()));
  for (const name of Object.keys(windows)) delete windows[name];
  await backend.close();
  backend = await startBackend(directory, options);
}

export async function end() {
  modelServer?.closeAllConnections();
  modelServer?.close();
  await browser?.close();
  server?.close();
  await backend?.close();
  if (directory) rmSync(directory, { recursive: true, force: true });
}
