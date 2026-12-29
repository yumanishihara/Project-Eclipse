// Temporary: what happens after the extension restarts on Windows.
import { allowIncognito, build, browserWorker, EXTENSION_ID, openIncognito, overlay, start, startBackend, until } from "./harness.mjs";
const T = Date.now(); const log = (...a) => console.log("PROBE", ((Date.now() - T) / 1000).toFixed(1), ...a.map((x) => typeof x === "string" ? x : JSON.stringify(x)));
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const limit = (p, ms = 4000) => Promise.race([p, wait(ms).then(() => "NO ANSWER")]).catch((e) => `ERR ${e.message.slice(0, 120)}`);
const mode = process.argv[2];
build();
const browser = await start({ screen: true });
const backend = await startBackend(browser.dataDir);
const targets = async () => (await (await fetch(browser.debugging)).json()).filter(({ type }) => type !== "page" || true).map(({ type, url, id }) => `${type}:${url.slice(0, 60)}:${id.slice(0, 5)}`);
const state = async (label) => {
  const s = await backend.snapshot();
  log(label, { connections: s.browserConnections, incognito: s.incognitoAccess, browsers: s.browsers.map((b) => [b.id, b.state]), ai: s.ai.phase, session: !!s.session });
  log("  targets", await targets());
  log("  worker", await limit((async () => (await browserWorker(browser)).evaluate(async () => ({ stored: !!(await chrome.storage.session.get("desktopPolicy")).desktopPolicy, incognito: await chrome.extension.isAllowedIncognitoAccess() })))()));
};
try {
  await backend.action("finishOnboarding", { consent: true });
  await backend.action("addTask", { title: "Write the synthetic report" });
  await backend.action("startSession", { minutes: 30 });
  await until(async () => (await backend.snapshot()).session, "session");
  const page = await browser.context.newPage();
  const visit = async (n) => { await page.goto(`http://p${n}.com/?title=bad+${n}`); await wait(2500); log("visit", n, (await limit(overlay(page)))?.kind ?? "OPEN"); };
  await visit(0); await state("start");
  if (mode === "reload") {
    const settings = await browser.context.newPage(); await settings.goto("chrome://extensions");
    await settings.evaluate(() => chrome.developerPrivate.updateProfileConfiguration({ inDeveloperMode: true }));
    for (let n = 1; n <= 4; n += 1) {
      log("reload", n, await limit(settings.evaluate((id) => chrome.developerPrivate.reload(id, { failQuietly: true }).then(() => "ok"), EXTENSION_ID)));
      await page.bringToFront(); await wait(1500); await state(`after reload ${n}`); await visit(n);
    }
  } else {
    let private_;
    for (let n = 1; n <= 6; n += 1) {
      log("toggle", n, n % 2 === 1, await limit(allowIncognito(browser, n % 2 === 1).then(() => "ok"), 14000));
      await wait(1000); await state(`after toggle ${n}`);
      if (n === 1) { private_ = await limit(openIncognito(browser, "http://inc.com/?title=bad+inc"), 9000); log("incognito", typeof private_ === "string" ? private_ : private_.tabId); await wait(2500); }
      await page.bringToFront(); await visit(n);
    }
  }
} catch (e) { log("FAILED", e.message); } finally { await limit(browser.stop(), 8000); await limit(backend.close(), 5000); process.exit(0); }
