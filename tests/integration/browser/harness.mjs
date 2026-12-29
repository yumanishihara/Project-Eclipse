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

const root = fileURLToPath(new URL("../../../", import.meta.url));
const desktop = join(root, "apps/desktop");
const extension = join(root, "apps/chrome-extension");
const suffix = process.platform === "win32" ? ".exe" : "";

export const realModel = process.env.ECLIPSE_LLAMA_SERVER && process.env.ECLIPSE_MODEL;
export const EXTENSION_ID = readFileSync(join(desktop, "core/src/registration.rs"), "utf8").match(/EXTENSION_ID: &str = "([a-p]{32})"/)[1];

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

async function startSite() {
  const requests = [];
  const server = createServer((request, response) => {
    const url = new URL(request.url, `http://${request.headers.host}`);
    requests.push(url.href);
    response.setHeader("Content-Type", "text/html; charset=utf-8");
    if (url.pathname === "/spa") response.end(spa);
    else if (url.pathname === "/login") response.end(page("bad login", "<form><input type=password value=synthetic-password></form>"));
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

export async function startBackend(dataDir) {
  const extra = realModel ? ["--runtime", process.env.ECLIPSE_LLAMA_SERVER, "--model", process.env.ECLIPSE_MODEL] : [];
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

// `incognito` stands for the switch "Allow in Incognito", which a test cannot click.
export async function start({ incognito = false } = {}) {
  const directory = mkdtempSync(join(tmpdir(), "eclipse-browser-"));
  const profile = join(directory, "profile");
  const dataDir = join(directory, "data");
  mkdirSync(join(profile, "NativeMessagingHosts"), { recursive: true });
  mkdirSync(dataDir, { mode: 0o700 });
  // Chromium on Linux also looks for host manifests in the profile folder.
  writeFileSync(join(profile, "NativeMessagingHosts/com.project_eclipse.host.json"), JSON.stringify({
    name: "com.project_eclipse.host", description: "test", type: "stdio",
    path: join(desktop, "build/debug", `eclipse-native-host${suffix}`),
    allowed_origins: [`chrome-extension://${EXTENSION_ID}/`]
  }));
  if (incognito) {
    mkdirSync(join(profile, "Default"));
    writeFileSync(join(profile, "Default/Preferences"), JSON.stringify({ extensions: { settings: { [EXTENSION_ID]: { incognito: true } } } }));
  }
  const site = await startSite();
  const context = await chromium.launchPersistentContext(profile, {
    channel: "chromium", headless: true, viewport: { width: 1100, height: 800 },
    env: { ...process.env, ECLIPSE_DATA_DIR: dataDir },
    args: [`--disable-extensions-except=${extension}`, `--load-extension=${extension}`,
      // No test may reach a real server. Private windows try HTTPS first unless told otherwise.
      `--host-resolver-rules=MAP *:80 127.0.0.1:${site.port},MAP * ~NOTFOUND,EXCLUDE localhost`, "--no-proxy-server",
      "--disable-features=HttpsUpgrades,HttpsFirstBalancedModeAutoEnable,HttpsFirstModeIncognito,HttpsFirstModeIncognitoNewSettings"]
  });
  const worker = context.serviceWorkers()[0] ?? await context.waitForEvent("serviceworker");
  return {
    context, worker, dataDir, requests: site.requests, port: site.port,
    async stop() {
      await context.close();
      site.server.closeAllConnections();
      site.server.close();
      rmSync(directory, { recursive: true, force: true });
    }
  };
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
