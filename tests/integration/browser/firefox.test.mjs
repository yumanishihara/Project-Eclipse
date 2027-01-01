// The extension in a real Firefox, with the real messaging host and engine. Needs geckodriver.
// Skipped unless both are found: ECLIPSE_FIREFOX and ECLIPSE_GECKODRIVER, or the PATH.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { buildFirefoxExtension } from "../../../apps/desktop/scripts/firefox-extension.mjs";
import { build, root, startBackend, startSite, until, virtualScreen } from "./harness.mjs";

const ID = "eclipse@project-eclipse.app";
const find = (name) => { try { return execFileSync("which", [name], { encoding: "utf8" }).trim(); } catch { return null; } };
const firefox = process.env.ECLIPSE_FIREFOX ?? find("firefox");
const geckodriver = process.env.ECLIPSE_GECKODRIVER ?? find("geckodriver");
const skip = process.platform !== "linux" || !firefox || !geckodriver ? "Firefox and geckodriver are not installed" : false;

let directory;
let site;
let screen;
let driver;
let driverURL;
let backend;
let session;
let extension;

async function wd(method, path, body) {
  const response = await fetch(`${driverURL}${path}`, { method, headers: { "Content-Type": "application/json" }, ...(body && { body: JSON.stringify(body) }) });
  const { value } = await response.json();
  if (value?.error) throw new Error(`${value.error}: ${value.message}`);
  return value;
}
const run = (script, ...args) => wd("POST", `/session/${session}/execute/sync`, { script, args });
const chrome = async (script, ...args) => {
  await wd("POST", `/session/${session}/moz/context`, { context: "chrome" });
  try { return await wd("POST", `/session/${session}/execute/async`, { script: `const done = arguments[arguments.length - 1]; (async () => { ${script} })().then(done, (error) => done({ failure: String(error) }));`, args }); }
  finally { await wd("POST", `/session/${session}/moz/context`, { context: "content" }); }
};
// Firefox answers a redirect by a rule with an error, although the page is shown.
const go = (url) => wd("POST", `/session/${session}/url`, { url }).catch(() => {});
const address = () => wd("GET", `/session/${session}/url`);
// The cover is in a closed shadow root. From outside only the element in front of the page is seen.
const covered = () => run(`
  const top = document.elementFromPoint(innerWidth / 2, innerHeight / 2);
  return !!top && top.parentNode === document.documentElement && top !== document.body;`);

before(async () => {
  if (skip) return;
  build();
  directory = mkdtempSync(join(tmpdir(), "eclipse-firefox-"));
  const home = join(directory, "home");
  const data = join(directory, "data");
  mkdirSync(join(home, ".mozilla/native-messaging-hosts"), { recursive: true });
  mkdirSync(data, { mode: 0o700 });
  extension = buildFirefoxExtension(join(directory, "extension"));
  const env = { ...process.env, HOME: home, ECLIPSE_DATA_DIR: data, MOZ_LEGACY_HOME: "1" };
  delete env.XDG_CONFIG_HOME;
  // As the installer and the application do it.
  execFileSync(join(root, "apps/desktop/build/debug/eclipse-native-host"), ["--register"], { env });
  site = await startSite();
  screen = await virtualScreen();
  if (screen) env.DISPLAY = screen.name;
  backend = await startBackend(data);
  const free = createServer().listen(0, "127.0.0.1");
  await until(() => free.address(), "a free port");
  const { port } = free.address();
  free.close();
  driver = spawn(geckodriver, ["--port", String(port), "--binary", firefox, "--allow-system-access"], { env, stdio: "ignore" });
  driverURL = `http://127.0.0.1:${port}`;
  await until(async () => (await fetch(`${driverURL}/status`)).ok, "geckodriver runs");
  const options = { prefs: {
    // No test may reach a real server.
    "network.proxy.type": 1, "network.proxy.http": "127.0.0.1", "network.proxy.http_port": site.port, "network.proxy.ssl": "127.0.0.1", "network.proxy.ssl_port": 9,
    "dom.security.https_first": false, "dom.security.https_first_pbm": false, "dom.security.https_first_schemeless": false,
    "datareporting.policy.dataSubmissionEnabled": false, "app.update.enabled": false, "browser.shell.checkDefaultBrowser": false
  } };
  session = (await wd("POST", "/session", { capabilities: { alwaysMatch: { "moz:firefoxOptions": options, pageLoadStrategy: "eager" } } })).sessionId;
  await wd("POST", `/session/${session}/moz/addon/install`, { path: extension, temporary: true, allowPrivateBrowsing: true });
});

after(async () => {
  if (skip) return;
  if (session) await wd("DELETE", `/session/${session}`).catch(() => {});
  driver?.kill();
  await backend?.close();
  screen?.stop();
  site?.server.closeAllConnections();
  site?.server.close();
  rmSync(directory, { recursive: true, force: true, maxRetries: 5 });
});

test("Firefox finds the host and is recognized", { skip }, async () => {
  const known = await until(async () => (await backend.snapshot()).browsers.find(({ id }) => id === "firefox"), "Firefox is connected", 20000);
  assert.deepEqual([known.state, known.firefox], ["connected", true]);
  await until(async () => (await backend.snapshot()).browsers.find(({ id }) => id === "firefox").privateAccess === true, "the permission for private windows is known");
});

test("the blocklist redirects in Firefox", { skip }, async () => {
  await backend.action("addSite", { list: "strict", pattern: "blocked-site.com" });
  await backend.action("updateSettings", { patch: { strictOutsideSessions: true, pageReadingConsent: true } });
  await until(async () => { await go("http://blocked-site.com/"); return /^moz-extension:.*blocked\.html$/.test(await address()); }, "the block page is shown");
  assert.ok(!site.requests.some((url) => url.includes("blocked-site.com")) || await until(async () => {
    const before = site.requests.length;
    await go("http://blocked-site.com/again");
    return site.requests.length === before;
  }, "no request reaches the website"));
});

test("pages are checked against the task in Firefox", { skip }, async () => {
  await backend.action("addTask", { title: "Synthetic biology summary" });
  await backend.action("startSession", { minutes: 30 });
  await until(async () => (await backend.snapshot()).session, "the session runs");
  await go("http://good-page.com/?title=good%20page");
  await until(async () => (await backend.snapshot()).cachedDecisions === 1 && !await covered(), "a good page is checked and stays open");
  await go("http://bad-page.com/?title=bad%20page");
  await until(covered, "a bad page is covered");
  const [entry] = (await backend.snapshot()).blocked;
  assert.equal(entry.host, "bad-page.com");
  await backend.send({ dispute: { id: entry.assessmentId, explanation: "because it is a source" } });
  await until(async () => !await covered(), "an accepted explanation opens it");
});

test("a new address without loading is noticed in Firefox", { skip }, async () => {
  await go("http://spa-page.com/spa");
  await until(async () => !await covered(), "open at first");
  await run('go("/other", "bad video")');
  await until(covered, "covered after the change");
});

test("private windows of Firefox follow the rules and leave nothing behind", { skip }, async () => {
  const before = await backend.snapshot();
  const normal = await wd("GET", `/session/${session}/window`);
  const result = await chrome('const win = OpenBrowserWindow({ private: true }); await new Promise((r) => win.addEventListener("load", r, { once: true })); return true;');
  assert.equal(result, true);
  const handle = await until(async () => (await wd("GET", `/session/${session}/window/handles`)).find((other) => other !== normal), "the private window");
  await wd("POST", `/session/${session}/window`, { handle });
  await go("http://bad-secret.com/?title=bad%20secret");
  await until(covered, "covered in the private window");
  const during = await backend.snapshot();
  assert.equal((await backend.send({ incognito: true })).pages, 1, "only the page in use has a decision");
  assert.equal(during.cachedDecisions, before.cachedDecisions);
  assert.doesNotMatch(JSON.stringify(during), /secret/);
  await wd("DELETE", `/session/${session}/window`);
  await wd("POST", `/session/${session}/window`, { handle: normal });
  await until(async () => (await backend.send({ incognito: true })).pages === 0, "nothing remains after closing it");
});

test("the end of the session and of Eclipse release Firefox", { skip }, async () => {
  await go("http://bad-other.com/?title=bad%20other");
  await until(covered, "covered");
  await backend.action("stopSession");
  await until(async () => !await covered(), "open after the session");
});
