// Starts a real Chromium with the unpacked extension, the real Native Messaging Host
// and the real desktop backend without its window (`examples/headless.rs`).
//
// Everything is synthetic: a local server answers for all host names. The classifier is
// simulated unless ECLIPSE_LLAMA_SERVER and ECLIPSE_MODEL name real files.
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

export const root = fileURLToPath(new URL("../../../", import.meta.url));
const desktop = join(root, "apps/desktop");
export const source = join(root, "apps/chrome-extension");
const suffix = process.platform === "win32" ? ".exe" : "";

export const realModel = process.env.ECLIPSE_LLAMA_SERVER && process.env.ECLIPSE_MODEL;
export const EXTENSION_ID = readFileSync(join(desktop, "core/src/registration.rs"), "utf8").match(/EXTENSION_ID: &str = "([a-p]{32})"/)[1];

// Another browser of the Chromium family instead of the one of Playwright, such as Microsoft Edge.
const executable = process.env.ECLIPSE_CHROMIUM;

// Playwright is not a dependency of this repository.
const { chromium } = createRequire(import.meta.url)("playwright");

export function build() {
  execFileSync("cargo", ["build", "--quiet", "-p", "eclipse-native-host"], { cwd: desktop, stdio: "inherit" });
  execFileSync("cargo", ["build", "--quiet", "-p", "eclipse-core", "--example", "headless", "--features", "mock-provider"], { cwd: desktop, stdio: "inherit" });
}

const page = (title, body = "") => `<!doctype html><meta charset="utf-8"><title>${title}</title>
<main><h1>${title}</h1><p>This synthetic paragraph is long enough to be read as page content.</p>${body}</main>`;

// Imitates YouTube: the address changes first, the title and the text later.
const spa = page("good start", `<div id="player">Player</div><p id="text">The first synthetic video description on this page.</p><script>
  globalThis.go = (path, title, delay = 200) => {
    history.pushState({}, "", path);
    setTimeout(() => { document.title = title; document.querySelector("h1").textContent = title; }, delay);
  };
  globalThis.full = () => document.getElementById("player").requestFullscreen();
  globalThis.keys = [];
  for (const type of ["keydown", "input", "beforeinput", "paste"]) addEventListener(type, (event) => keys.push(event.type), true);
</script>`);

export async function startSite() {
  const requests = [];
  const server = createServer((request, response) => {
    const url = new URL(request.url, `http://${request.headers.host}`);
    requests.push(url.href);
    response.setHeader("Content-Type", "text/html; charset=utf-8");
    if (url.pathname === "/spa") response.end(spa);
    else if (["/login", "/members"].includes(url.pathname)) response.end(page("bad login", "<form><input type=password value=synthetic-password></form>"));
    else if (url.pathname === "/late") response.end(page("good loading", "<script>setTimeout(() => { document.title = 'bad late title' }, 6500)</script>"));
    else if (url.pathname === "/hostile") response.end(page("bad hostile", `<script>
      new MutationObserver(() => { for (const node of document.documentElement.children) if (!/^(HEAD|BODY)$/.test(node.tagName)) { globalThis.removed = (globalThis.removed ?? 0) + 1; node.remove(); } })
        .observe(document.documentElement, { childList: true });
    </script>`));
    else response.end(page(url.searchParams.get("title") ?? "plain page"));
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return { server, requests, port: server.address().port };
}

export async function startBackend(dataDir, options = []) {
  const extra = [...options, ...(realModel ? ["--runtime", process.env.ECLIPSE_LLAMA_SERVER, "--model", process.env.ECLIPSE_MODEL] : [])];
  const child = spawn(join(desktop, "build/debug/examples", `headless${suffix}`), extra, {
    env: { ...process.env, ECLIPSE_DATA_DIR: dataDir }, stdio: ["pipe", "pipe", "inherit"]
  });
  const waiting = [];
  const events = [];
  const ready = new Promise((resolve, reject) => {
    child.once("exit", () => reject(new Error("The backend stopped.")));
    createInterface({ input: child.stdout }).on("line", (line) => {
      const message = JSON.parse(line);
      if (message.event === "ready") resolve();
      else if (message.event) events.push(message.event);
      else waiting.shift()?.(message);
    });
  });
  ready.catch(() => {});
  await ready;
  async function send(message) {
    const answer = new Promise((resolve) => waiting.push(resolve));
    child.stdin.write(`${JSON.stringify(message)}\n`);
    const result = await answer;
    if (!result.ok) throw new Error(JSON.stringify(result.error));
    return result.value;
  }
  return {
    events,
    send,
    action: (type, values = {}) => send({ action: { type, ...values } }),
    snapshot: () => send({ snapshot: true }),
    async close() { child.stdin.write('{"close":true}\n'); await once(child, "exit"); },
    async kill() { child.kill("SIGKILL"); await once(child, "exit"); }
  };
}

// A screen without a monitor. Only there does the focus move between windows; a headless Chromium
// reports every window as focused.
export async function virtualScreen() {
  if (process.platform !== "linux" || process.env.DISPLAY) return null;
  const server = spawn("Xvfb", ["-displayfd", "3", "-screen", "0", "1280x1000x24", "-nolisten", "tcp"], { stdio: ["ignore", "ignore", "ignore", "pipe"] });
  const [number] = await Promise.race([once(server.stdio[3], "data"), once(server, "error").then(([error]) => { throw error; })]);
  return { name: `:${String(number).trim()}`, stop: () => server.kill() };
}

// `incognito`: the switch "Allow in Incognito" is already on when Chromium starts.
// `screen`: with real windows, for tests that move between them.
// `extension`: another folder with the extension.
export async function start({ incognito = false, screen = false, extension = source } = {}) {
  const directory = mkdtempSync(join(tmpdir(), "eclipse-browser-"));
  const profile = join(directory, "profile");
  const dataDir = join(directory, "data");
  mkdirSync(join(profile, "NativeMessagingHosts"), { recursive: true });
  mkdirSync(dataDir, { mode: 0o700 });
  // Chromium on Linux also looks for host manifests in the profile folder. On Windows the registry
  // names one file, which all tests share because they run at the same time.
  const windows = process.platform === "win32";
  const manifest = join(windows ? join(desktop, "build/debug") : join(profile, "NativeMessagingHosts"), "com.project_eclipse.host.json");
  writeFileSync(manifest, JSON.stringify({
    name: "com.project_eclipse.host", description: "test", type: "stdio",
    path: join(desktop, "build/debug", `eclipse-native-host${suffix}`),
    allowed_origins: [`chrome-extension://${EXTENSION_ID}/`]
  }));
  if (windows) {
    for (const vendor of ["Chromium", "Google\\Chrome"]) {
      execFileSync("reg", ["add", `HKCU\\Software\\${vendor}\\NativeMessagingHosts\\com.project_eclipse.host`, "/ve", "/t", "REG_SZ", "/d", manifest, "/f"], { stdio: "ignore" });
    }
  }
  if (incognito) {
    mkdirSync(join(profile, "Default"));
    writeFileSync(join(profile, "Default/Preferences"), JSON.stringify({ extensions: { settings: { [EXTENSION_ID]: { incognito: true } } } }));
  }
  const site = await startSite();
  const display = screen ? await virtualScreen() : null;
  const context = await chromium.launchPersistentContext(profile, {
    ...(executable ? { executablePath: executable } : { channel: "chromium" }), headless: !screen, viewport: { width: 1100, height: 800 },
    env: { ...process.env, ...(display && { DISPLAY: display.name }), ECLIPSE_DATA_DIR: dataDir },
    args: [`--disable-extensions-except=${extension}`, `--load-extension=${extension}`,
      // No test may reach a real server. Private windows try HTTPS first unless told otherwise.
      `--host-resolver-rules=MAP *:80 127.0.0.1:${site.port},MAP * ~NOTFOUND,EXCLUDE localhost`, "--no-proxy-server", "--remote-debugging-port=0",
      "--disable-features=HttpsUpgrades,HttpsFirstBalancedModeAutoEnable,HttpsFirstModeIncognito,HttpsFirstModeIncognitoNewSettings"]
  });
  const worker = context.serviceWorkers()[0] ?? await context.waitForEvent("serviceworker");
  const debugging = `http://127.0.0.1:${readFileSync(join(profile, "DevToolsActivePort"), "utf8").split("\n")[0]}/json`;
  return {
    context, worker, dataDir, debugging, requests: site.requests, port: site.port,
    async stop() {
      await context.close();
      display?.stop();
      site.server.closeAllConnections();
      site.server.close();
      rmSync(directory, { recursive: true, force: true });
    }
  };
}

// Playwright does not know the Incognito windows that Chrome opens itself, so these pages are
// controlled through the DevTools protocol. The result works with overlay(), blocked() and open().
async function attach({ webSocketDebuggerUrl }) {
  const socket = new WebSocket(webSocketDebuggerUrl);
  const closed = () => new Error("The target is closed.");
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve, { once: true });
    for (const type of ["error", "close"]) socket.addEventListener(type, () => reject(closed()), { once: true });
  });
  const waiting = new Map();
  let next = 1;
  socket.addEventListener("message", ({ data }) => {
    const { id, result, error } = JSON.parse(data);
    if (error) waiting.get(id)?.reject(new Error(error.message));
    else waiting.get(id)?.resolve(result);
    waiting.delete(id);
  });
  socket.addEventListener("close", () => { for (const { reject } of waiting.values()) reject(closed()); });
  // A target that is closed or stopped never answers. Without a limit, the test would wait forever.
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    if (socket.readyState !== WebSocket.OPEN) return reject(closed());
    const id = next++;
    const timer = setTimeout(() => { waiting.delete(id); reject(new Error(`No answer to ${method}.`)); }, 15000);
    const done = (settle) => (value) => { clearTimeout(timer); settle(value); };
    waiting.set(id, { resolve: done(resolve), reject: done(reject) });
    socket.send(JSON.stringify({ id, method, params }));
  });
  const session = { send, async detach() {} };
  return {
    context: () => ({ newCDPSession: async () => session }),
    async evaluate(work, value) {
      const expression = typeof work === "string" ? work : `(${work})(${JSON.stringify(value) ?? ""})`;
      const { result, exceptionDetails } = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true });
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      return result.value;
    },
    async goto(address) { await send("Page.navigate", { url: address }); },
    async press(key, code, modifiers = 0) {
      for (const type of ["rawKeyDown", ...(key === "Enter" ? ["char"] : []), "keyUp"]) {
        await send("Input.dispatchKeyEvent", { type, key, code: key, windowsVirtualKeyCode: code, modifiers, ...(type === "char" ? { text: "\r" } : {}) });
      }
    },
    type: (text) => send("Input.insertText", { text }),
    close: () => send("Page.close").catch(() => {})
  };
}

const targets = async (browser) => (await fetch(browser.debugging)).json();

export async function openIncognito(browser, address, windowId = null) {
  const known = new Set((await targets(browser)).map(({ id }) => id));
  const worker = await browserWorker(browser);
  const tab = await worker.evaluate(async ({ address: url, windowId: id }) => {
    if (id !== null) return chrome.tabs.create({ windowId: id, url });
    return (await chrome.windows.create({ incognito: true, url })).tabs[0];
  }, { address, windowId });
  const target = await until(async () => (await targets(browser)).find(({ id, type }) => type === "page" && !known.has(id)), "the Incognito page exists");
  return Object.assign(await attach(target), { tabId: tab.id, windowId: tab.windowId });
}

// The real popup. The page opened in a tab is not allowed to change settings.
export async function openPopup(browser) {
  await (await browserWorker(browser)).evaluate(() => chrome.action.openPopup());
  return attach(await until(async () => (await targets(browser)).find(({ url }) => url.endsWith("/popup/popup.html")), "the popup is open"));
}

// The worker that runs now. Playwright loses it when the extension is restarted.
export async function browserWorker(browser) {
  return attach(await until(async () => (await targets(browser)).find(({ type, url }) => type === "service_worker" && url.includes(EXTENSION_ID)), "the worker runs"));
}

// As in the instructions. Without it, Chrome turns off unpacked extensions when they restart.
export async function developerMode(browser) {
  const settings = await browser.context.newPage();
  await settings.goto("chrome://extensions");
  await settings.evaluate(() => chrome.developerPrivate.updateProfileConfiguration({ inDeveloperMode: true }));
  await settings.close();
}

// Uses the switch "Allow in Incognito" of chrome://extensions, which restarts the extension.
const inTime = (work, milliseconds) => Promise.race([work, new Promise((_, reject) => setTimeout(() => reject(new Error("No answer.")), milliseconds))]);

export async function allowIncognito(browser, allowed) {
  await developerMode(browser);
  const settings = await browser.context.newPage();
  await settings.goto("chrome://extensions");
  await settings.evaluate(async ([extensionId, incognitoAccess]) => {
    await chrome.developerPrivate.updateExtensionConfiguration({ extensionId, incognitoAccess });
  }, [EXTENSION_ID, allowed]);
  await settings.close();
  // The old worker can still be listed for a moment, and it never answers.
  await until(async () => await inTime(browserWorker(browser).then((worker) => worker.evaluate(() => chrome.extension.isAllowedIncognitoAccess())), 2000) === allowed, "the permission changed");
}

// The overlay is in a closed shadow root. The DevTools protocol can still read it.
export async function overlay(page) {
  const session = await page.context().newCDPSession(page);
  try {
    const { root: document } = await session.send("DOM.getDocument", { depth: -1, pierce: true });
    let found = null;
    (function visit(node) {
      const attributes = node.attributes ?? [];
      const index = attributes.indexOf("data-kind");
      if (index >= 0 && node.shadowRoots?.[0]?.shadowRootType === "closed") found = { kind: attributes[index + 1], node: node.shadowRoots[0] };
      for (const child of [...(node.children ?? []), ...(node.shadowRoots ?? [])]) visit(child);
    })(document);
    if (!found) return null;
    let text = "";
    (function collect(node) {
      if (node.nodeName === "STYLE") return;
      if (node.nodeType === 3) text += `${node.nodeValue} `;
      node.children?.forEach(collect);
    })(found.node);
    return { kind: found.kind, text: text.trim() };
  } finally {
    await session.detach();
  }
}

// What would weaken a focus session can only be changed without one. Ends the session, makes the
// change and starts the next one with the same task.
export async function betweenSessions(backend, change) {
  const { title } = (await backend.snapshot()).tasks.find(({ active, done }) => active && !done);
  await backend.action("stopSession");
  await change();
  await backend.action("addTask", { title });
  await backend.action("startSession", { minutes: 30 });
  await until(async () => (await backend.snapshot()).session, "the next session");
}

export async function until(check, label, timeout = 12000) {
  const end = Date.now() + timeout;
  let last;
  while (Date.now() < end) {
    try { last = await check(); if (last) return last; } catch (error) { last = error; }
    await new Promise((resolve) => setTimeout(resolve, 60));
  }
  throw new Error(`Timed out: ${label}. Last: ${last instanceof Error ? last.message : JSON.stringify(last)}`);
}

export const blocked = (page, label = "page is blocked") => until(async () => {
  const shown = await overlay(page);
  return shown?.kind === "cover" && /is blocked/.test(shown.text) ? shown : null;
}, label);

export const open = async (page) => until(async () => (await overlay(page))?.kind !== "cover", "page is open");
