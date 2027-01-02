// Run with `npm run test:browser`. See tests/manual/desktop-acceptance.md for what
// this does not cover.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { betweenSessions, blocked, build, EXTENSION_ID, open, overlay, start, startBackend, until, openPopup } from "./harness.mjs";

let browser;
let backend;
let page;
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const url = (host, title, path = "/") => `http://${host}${path}?title=${encodeURIComponent(title)}`;
const policy = () => browser.worker.evaluate(async () => (await chrome.storage.session.get("desktopPolicy")).desktopPolicy?.policy);
const rules = () => browser.worker.evaluate(() => chrome.declarativeNetRequest.getDynamicRules());
const synced = (check, label) => until(async () => { const value = await policy(); return value && check(value); }, label);
const extensionPage = async (path) => { const tab = await browser.context.newPage(); await tab.goto(`chrome-extension://${EXTENSION_ID}/${path}`); return tab; };

before(async () => {
  build();
  browser = await start();
  page = await browser.context.newPage();
});
after(async () => {
  await backend?.close().catch(() => {});
  await browser?.stop();
});

test("without the desktop application pages stay open and the popup says so", async () => {
  await page.goto(url("reading.com", "bad page"));
  await pause(500);
  assert.equal(await overlay(page), null);
  const popup = await extensionPage("popup/popup.html");
  await until(async () => /not running/.test(await popup.locator("#desktop-session").textContent()), "popup shows offline");
  await popup.close();
});

test("the extension connects when the desktop application starts", async () => {
  backend = await startBackend(browser.dataDir);
  await synced((value) => value.sessionActive === false, "first policy");
  assert.equal((await rules()).length, 0);
  const { browserConnections, browsers } = await backend.snapshot();
  assert.equal(browserConnections, 1);
  // The host recognizes the browser that started it.
  assert.deepEqual(browsers.map(({ id, state }) => [id, state]), [[process.env.ECLIPSE_CHROMIUM?.includes("msedge") ? "edge" : "chrome", "incomplete"]], "private windows are not covered here");
});

test("starting a session assesses the page that is already open", async () => {
  await page.bringToFront();
  await backend.action("finishOnboarding", { consent: true });
  await backend.action("addTask", { title: "Write the synthetic report" });
  await backend.action("startSession", { minutes: 30 });
  const shown = await blocked(page);
  assert.match(shown.text, /choose “Dispute” in the Eclipse chatbar/);
  assert.doesNotMatch(shown.text, /This page is relevant/);
});

test("initial navigation: an unproductive page is blocked, others stay open", async () => {
  await page.goto(url("other.com", "good page"));
  await until(async () => (await backend.snapshot()).cachedDecisions >= 2, "assessed");
  await open(page);
  await page.goto(url("other.com", "neutral page"));
  await pause(400);
  await open(page);
  await page.goto(url("other.com", "bad page"));
  await blocked(page);
});

test("a repeated visit uses the cached decision", async () => {
  const count = (await backend.snapshot()).cachedDecisions;
  await page.goto(url("other.com", "bad page") + "&utm_source=synthetic");
  await blocked(page);
  assert.equal((await backend.snapshot()).cachedDecisions, count);
});

test("single-page navigation is assessed with the new content", async () => {
  await page.goto("http://video.com/spa");
  await pause(500);
  await open(page);
  await page.evaluate(() => go("/watch?v=1", "bad video"));
  await blocked(page, "second video is blocked");
  await page.evaluate(() => go("/watch?v=2", "good video"));
  await open(page);
});

test("a block ends full screen, which would hide it", async () => {
  await page.locator("#player").click();
  await page.evaluate(() => full());
  assert.equal(await page.evaluate(() => document.fullscreenElement !== null), true);
  await page.evaluate(() => go("/watch?v=20", "bad in full screen"));
  await blocked(page);
  await until(() => page.evaluate(() => document.fullscreenElement === null), "full screen ended");
  await page.evaluate(() => go("/watch?v=21", "good again"));
  await open(page);
});

test("a result for the previous route never blocks the current one", async () => {
  await page.evaluate(() => {
    go("/watch?v=3", "bad quick one", 0);
    setTimeout(() => go("/watch?v=4", "good quick two", 0), 300);
    setTimeout(() => go("/watch?v=5", "bad quick three", 0), 600);
    setTimeout(() => go("/watch?v=6", "good quick four", 0), 900);
  });
  const end = Date.now() + 3500;
  while (Date.now() < end) {
    if (new URL(page.url()).searchParams.get("v") === "6") assert.notEqual((await overlay(page))?.kind, "cover");
    await pause(50);
  }
});

test("a title that changes later leads to a new assessment", async () => {
  await page.goto("http://video.com/late");
  await pause(1500);
  await open(page);
  await blocked(page, "late title is noticed");
});

test("a page in the background is assessed when its tab is shown", async () => {
  const first = await browser.context.newPage();
  await first.goto(url("tabs.com", "bad tab one"));
  await blocked(first);
  const second = await browser.context.newPage();
  await second.goto(url("tabs.com", "good tab two"));
  await pause(400);
  await open(second);
  await first.bringToFront();
  await blocked(first);
  await first.close();
  await second.close();
});

test("the page cannot observe keys pressed in the overlay", async () => {
  await page.goto("http://video.com/spa");
  await pause(400);
  await page.evaluate(() => go("/watch?v=9", "bad typed"));
  await blocked(page);
  await page.keyboard.type("typed");
  await page.keyboard.press("Tab");
  assert.deepEqual(await page.evaluate(() => keys), []);
  assert.equal((await overlay(page)).kind, "cover");
});

test("a dispute accepted in the chatbar opens only this page, for the current tasks", async () => {
  await page.goto(url("dispute.com", "bad disputed", "/a"));
  await blocked(page);
  const { assessmentId } = (await backend.snapshot()).blocked.find(({ host }) => host === "dispute.com");
  const result = await backend.send({ dispute: { id: assessmentId, explanation: "relevant because it is a source" } });
  assert.equal(result.outcome, "accepted");
  await open(page);
  assert.equal((await backend.snapshot()).overrides.length, 1);
  await page.reload();
  await pause(500);
  await open(page);
  await page.goto(url("dispute.com", "bad disputed", "/b"));
  await blocked(page, "another page of the site stays blocked");
  await backend.action("addTask", { title: "A second synthetic task" });
  await page.goto(url("dispute.com", "bad disputed", "/a"));
  await blocked(page, "the permission ends when the tasks change");
});

test("strict rules redirect before the site is contacted and follow the settings", async () => {
  await backend.action("addSite", { list: "strict", pattern: "strict.com" });
  await until(async () => (await rules()).some(({ condition }) => condition.requestDomains?.[0] === "strict.com"), "rule installed");
  await page.goto("http://news.strict.com/article").catch(() => {}); // Chrome reports the redirect as an abort.
  await until(() => page.url().endsWith("/pages/blocked.html"), "block page");
  await until(async () => /ends at/.test(await page.locator("#session").textContent()), "session end is shown");
  assert.equal(browser.requests.some((request) => request.includes("strict.com")), false);
  await assert.rejects(backend.action("removeSite", { list: "strict", pattern: "strict.com" }), /during a focus session/);
  await betweenSessions(backend, () => backend.action("removeSite", { list: "strict", pattern: "strict.com" }));
  await until(async () => !(await rules()).some(({ condition }) => condition.requestDomains?.[0] === "strict.com"), "rule removed");
  await page.goto("http://news.strict.com/article?title=good");
  assert.match(page.url(), /news\.strict\.com/);
});

test("adding a strict rule covers a page that is already open", async () => {
  await page.goto(url("opened.com", "good opened"));
  await pause(400);
  await backend.action("addSite", { list: "strict", pattern: "opened.com" });
  assert.doesNotMatch((await blocked(page)).text, /Dispute/);
  await betweenSessions(backend, () => backend.action("removeSite", { list: "strict", pattern: "opened.com" }));
  await open(page);
});

test("whitelisted and login pages are never assessed", async () => {
  await backend.action("addSite", { list: "whitelist", pattern: "allowed.com" });
  await synced((value) => value.sessionActive, "policy");
  const count = (await backend.snapshot()).cachedDecisions;
  for (const address of [url("allowed.com", "bad allowed"), "http://login.com/members"]) {
    await page.goto(address);
    await pause(900);
    await open(page);
  }
  assert.equal((await backend.snapshot()).cachedDecisions, count);
});

test("a private website is judged by its name, and its page is not read", async () => {
  await backend.action("addSite", { list: "privacy", pattern: "badmail.com" });
  await backend.action("addSite", { list: "privacy", pattern: "goodmail.com" });
  await synced((value) => value.sessionActive, "policy");
  // The names decide. The titles say the opposite, and one page has a password field.
  await page.goto(url("badmail.com", "good synthetic title"));
  assert.match((await blocked(page)).text, /choose “Dispute” in the Eclipse chatbar/);
  const entry = (await backend.snapshot()).blocked.find(({ host }) => host === "badmail.com");
  assert.deepEqual([entry.title, entry.address], ["", "badmail.com"]);
  await page.goto(url("goodmail.com", "bad synthetic title"));
  await pause(900);
  await open(page);
  await page.goto("http://badmail.com/login");
  await blocked(page);
  assert.equal((await backend.snapshot()).blocked.filter(({ host }) => host === "badmail.com").length, 1, "one entry for the website");
});

test("a page that removes the overlay repeatedly cannot freeze the browser", async () => {
  await page.goto("http://hostile.com/hostile");
  await until(() => page.evaluate(() => globalThis.removed > 5), "page fights the overlay");
  await pause(300);
  assert.ok(await page.evaluate(() => globalThis.removed) < 60);
});

test("the backend stores no addresses, page text or explanations", async () => {
  const { readdirSync, readFileSync } = await import("node:fs");
  await pause(500);
  const stored = readdirSync(browser.dataDir).filter((name) => name.endsWith(".json"))
    .map((name) => readFileSync(`${browser.dataDir}/${name}`, "utf8")).join("\n");
  assert.ok(stored.length > 0);
  for (const secret of ["synthetic paragraph", "bad disputed", "because it is", "/watch", "synthetic-password", "synthetic title"]) assert.equal(stored.includes(secret), false, secret);
});

test("a failing classifier leads to an open page and a message", async () => {
  await backend.send({ ai: "invalid" });
  await page.goto(url("failure.com", "bad failure"));
  await until(async () => (await overlay(page))?.kind === "note" && !/checking/.test((await overlay(page)).text), "message is shown");
  assert.ok((await overlay(page)).text.length > 10);
});

test("the older blocking switch of the extension can be moved to the application", async () => {
  const visible = (popup) => popup.evaluate(() => !document.getElementById("legacy-blocking").hidden);
  let popup = await openPopup(browser);
  await until(() => popup.evaluate(() => /^Session/.test(document.getElementById("desktop-session").textContent)), "loaded");
  assert.equal(await visible(popup), false, "new installations never see the switch");
  // As left behind by an earlier version.
  assert.equal((await popup.evaluate(() => chrome.runtime.sendMessage({ type: "SET_BLOCKING_ENABLED", enabled: true }))).ok, true);
  await popup.evaluate(() => location.reload());
  await until(() => visible(popup), "the older switch is on");
  await popup.evaluate(() => document.getElementById("move").click());
  await until(async () => !await visible(popup), "the switch is gone");
  assert.deepEqual((await browser.worker.evaluate(() => chrome.declarativeNetRequest.getDynamicRules())).filter(({ id }) => id < 10000), []);
  const { alwaysSites } = (await backend.snapshot()).settings;
  assert.ok(alwaysSites.includes("youtube.com"), "still blocked without a session");
  await betweenSessions(backend, async () => {
    for (const pattern of alwaysSites) await backend.action("setAlways", { list: "strict", pattern, always: false });
  });
  await popup.close();
});

test("the popup shows the session and opens the desktop application", async () => {
  const popup = await extensionPage("popup/popup.html");
  await until(async () => /Session active, \d+ min left/.test(await popup.locator("#desktop-session").textContent()), "remaining time");
  await popup.click("#desktop-open");
  await until(() => backend.events.includes("open_window"), "window requested");
  await popup.close();
});

test("losing the connection removes AI blocks and keeps strict rules for a while", async () => {
  await backend.send({ ai: "crash" }); // Also ends scripted failures.
  await page.goto(url("crash.com", "good crash"));
  await pause(300);
  await backend.kill();
  await until(() => browser.worker.evaluate(async () => (await chrome.alarms.getAll()).length === 1), "release is planned");
  await open(page);
  assert.equal((await rules()).length, 5);
  await page.goto(url("crash.com", "bad after crash"));
  await pause(500);
  await open(page);
  const popup = await extensionPage("popup/popup.html");
  await until(async () => /limited time/.test(await popup.locator("#desktop-detail").textContent()), "popup explains the held blocklist");
  await popup.close();
});

test("after a restart of the desktop application the session continues", async () => {
  backend = await startBackend(browser.dataDir);
  await page.bringToFront();
  assert.equal((await backend.snapshot()).session !== null, true);
  await blocked(page, "assessed again after the restart");
});

test("ending the session removes every restriction", async () => {
  await backend.action("stopSession");
  await open(page);
  await until(async () => (await rules()).length === 0, "rules removed");
});

test("closing the desktop application normally leaves nothing blocked", async () => {
  await backend.action("addTask", { title: "Write the synthetic report" });
  await backend.action("startSession", { minutes: 5 });
  await until(async () => (await rules()).length === 5, "rules installed");
  await backend.close();
  await until(async () => (await rules()).length === 0, "rules removed");
  backend = null;
});
