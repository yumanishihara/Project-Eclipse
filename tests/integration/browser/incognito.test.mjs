// Incognito windows in a real Chromium: the same rules, and nothing about their pages on disk.
// The windows are real, and the permission is changed with the switch of chrome://extensions.
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { allowIncognito, blocked, browserWorker, build, open, openIncognito, overlay, start, startBackend, until } from "./harness.mjs";

let browser;
let backend;
let page; // In an Incognito window.
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const url = (host, title, path = "/") => `http://${host}${path}?title=${encodeURIComponent(title)}`;
const worker = () => browserWorker(browser);
const kept = async () => {
  const { cachedDecisions: cached, blocked: list, overrides } = await backend.snapshot();
  return { pages: (await backend.send({ incognito: true })).pages, cached, blocked: list.length, overrides: overrides.length };
};
const declare = () => backend.action("addTask", { title: "Write the synthetic report" }); // A task ends with its session.
// A new session, so that nothing about regular pages of an earlier test is in the lists.
const fresh = async () => { await backend.action("stopSession"); await declare(); await backend.action("startSession", { minutes: 30 }); };
const requests = () => backend.send({ requests: true });
const stateOf = async (tabId) => (await worker()).evaluate((id) => chrome.tabs.sendMessage(id, { type: "ECLIPSE_PAGE_STATE" }, { frameId: 0 }), tabId);
const checked = (tabId, label) => until(async () => (await stateOf(tabId))?.state === "checked", label ?? "the page was checked");
// Focuses a window and selects a tab, as a user does.
const use = async (tabId, windowId) => (await worker()).evaluate(async ({ tabId: id, windowId: owner }) => {
  await chrome.windows.update(owner, { focused: true });
  await chrome.tabs.update(id, { active: true });
}, { tabId, windowId });
const useRegular = async (regular) => {
  const { hostname } = new URL(regular.url());
  const [tab] = await (await worker()).evaluate(async (host) => (await chrome.tabs.query({ url: `http://${host}/*` })).filter(({ incognito }) => !incognito), hostname);
  await use(tab.id, tab.windowId);
  return tab;
};

function files(directory) {
  return readdirSync(directory, { recursive: true }).map((name) => join(directory, String(name))).filter((file) => statSync(file).isFile());
}
const stored = () => files(browser.dataDir).filter((file) => !file.endsWith(".lock")).map((file) => readFileSync(file, "utf8")).join("\n");

before(async () => {
  build();
  browser = await start({ screen: true });
  backend = await startBackend(browser.dataDir);
  await backend.action("finishOnboarding", { consent: true });
  await backend.action("addTask", { title: "Write the synthetic report" });
});
after(async () => {
  await backend?.close().catch(() => {});
  await browser?.stop();
});

test("without the permission Eclipse says that Incognito windows are not covered", async () => {
  await until(async () => (await backend.snapshot()).incognitoAccess === false, "the application knows");
  const popup = await browser.context.newPage();
  await popup.goto(`chrome-extension://${(await browser.worker.evaluate(() => chrome.runtime.id))}/popup/popup.html`);
  await until(async () => /Incognito windows are not covered.*chrome:\/\/extensions.*Allow in Incognito/s.test(await popup.locator("#desktop-page").textContent()), "the popup says so");
  await popup.close();
});

test("after the user allows it, the application reports that they are covered", async () => {
  await allowIncognito(browser, true);
  await until(async () => (await backend.snapshot()).incognitoAccess === true, "the application knows");
});

test("without a session Incognito pages are neither read nor reported", async () => {
  page = await openIncognito(browser, url("before.com", "bad before"));
  await pause(1500);
  assert.equal(await overlay(page), null);
  assert.equal(await requests(), 0);
  assert.equal((await backend.snapshot()).ai.phase, "idle", "the model was not loaded");
});

test("pages in both kinds of windows get the same decisions", async () => {
  await backend.action("startSession", { minutes: 30 });
  const regular = await browser.context.newPage();
  for (const [title, shows] of [["good reading", open], ["bad video", blocked], ["something else", open]]) {
    await regular.goto(url("same.com", title));
    await useRegular(regular);
    await shows(regular, `regular: ${title}`);
    await use(page.tabId, page.windowId);
    await page.goto(url("same.com", title));
    await shows(page, `Incognito: ${title}`);
    if (shows === open) await checked(page.tabId, title);
  }
  await regular.close();
});

test("Incognito checks are disclosed on the page once", async () => {
  await backend.action("clearCache");
  // The notice was shown with the first page above. A restarted extension shows it again.
  await allowIncognito(browser, false);
  await allowIncognito(browser, true);
  await until(async () => (await backend.snapshot()).incognitoAccess === true, "connected again");
  await page.close();
  page = await openIncognito(browser, url("first.com", "good first"));
  await until(async () => /also checks pages in Incognito windows.*Nothing about them is saved/.test((await overlay(page))?.text), "the notice");
  await page.goto(url("second.com", "good second"));
  await checked(page.tabId);
  assert.doesNotMatch((await overlay(page))?.text ?? "", /Incognito/);
});

test("new content and new routes of an Incognito page are checked", async () => {
  await page.goto("http://app.com/spa");
  await until(() => page.evaluate(() => typeof globalThis.go === "function"), "the page is loaded");
  await checked(page.tabId);
  await page.evaluate(() => { globalThis.go("/watch?v=1", "bad clip"); });
  await blocked(page, "the new route is blocked");
  await page.evaluate(() => { globalThis.go("/watch?v=2", "good clip"); });
  await open(page);
  await checked(page.tabId);
  await page.evaluate(() => { document.title = "bad late change"; document.querySelector("h1").textContent = "bad late change"; });
  await blocked(page, "changed content is blocked");
});

test("an Incognito page that is left or closed is forgotten", async () => {
  await fresh();
  await page.goto(url("gone.com", "bad gone"));
  await blocked(page);
  assert.deepEqual(await kept(), { pages: 1, cached: 0, blocked: 0, overrides: 0 }, "only the state of the page in use");
  await page.goto(url("next.com", "good next"));
  await until(async () => (await kept()).pages === 0, "forgotten after a navigation");
  const openTab = async () => {
    const tab = await openIncognito(browser, url("closed-tab.com", "bad tab"), page.windowId);
    await use(tab.tabId, page.windowId);
    await until(async () => (await kept()).pages === 1, "a decision");
    await blocked(tab);
    return tab;
  };
  const second = await openTab();
  const before = await requests();
  await second.close();
  await until(async () => (await kept()).pages === 0, "forgotten after closing");
  const third = await openTab();
  assert.ok(await requests() > before, "checked from the beginning");
  // Another tab of the same window ends it too. The cover stays, without the decision.
  await use(page.tabId, page.windowId);
  await until(async () => (await kept()).pages === 0, "forgotten in the background");
  await until(async () => /checks this page again when you use it/.test((await overlay(third))?.text), "a neutral cover");
  const between = await requests();
  await use(third.tabId, page.windowId);
  await until(async () => await requests() > between, "checked again");
  await until(async () => /This page is relevant/.test((await overlay(third))?.text), "a new decision");
  await third.close();
});

test("an unchanged Incognito page in use is not checked again and again", async () => {
  await use(page.tabId, page.windowId);
  await page.goto(url("still.com", "good still"));
  await checked(page.tabId);
  await pause(500); // Selecting the tab above is noticed a moment later and starts a check.
  await checked(page.tabId);
  const before = await requests();
  await pause(7000);
  assert.equal(await requests(), before);
});

test("a dispute in an Incognito window opens this page and is not remembered", async () => {
  await fresh();
  await page.goto(url("disputed.com", "bad disputed"));
  await blocked(page);
  // "Go back" has the focus, and "This page is relevant" follows.
  await page.press("Tab", 9);
  await page.press("Enter", 13);
  await page.type("It contains the good source for my report, because");
  await page.press("Tab", 9);
  await page.press("Enter", 13);
  await until(async () => (await stateOf(page.tabId)).state === "override", "allowed");
  assert.deepEqual(await kept(), { pages: 0, cached: 0, blocked: 0, overrides: 0 });
  // The page keeps no sign of it after it was left.
  const other = await browser.context.newPage();
  await other.bringToFront();
  await until(async () => (await stateOf(page.tabId)).state !== "override", "the state ends");
  await other.close();
  await use(page.tabId, page.windowId);
  await page.goto(url("disputed.com", "bad disputed"));
  await blocked(page, "the next visit is checked again");
  const regular = await browser.context.newPage();
  await regular.goto(url("disputed.com", "bad disputed"));
  await useRegular(regular);
  await blocked(regular, "a regular window knows nothing about it");
  await regular.close();
  await backend.action("clearCache");
  await use(page.tabId, page.windowId);
});

test("nothing about Incognito pages is written to a file", async () => {
  // Saves everything that may be saved.
  await backend.action("addTask", { title: "Another synthetic task" });
  await pause(1200);
  const text = stored();
  // "disputed.com" was also opened in a regular window, so it is not in this list.
  for (const secret of ["gone.com", "closed-tab.com", "app.com", "still.com", "second.com", "good source", "watch?v"]) assert.equal(text.includes(secret), false, secret);
  const decisions = join(browser.dataDir, "decisions.json");
  assert.deepEqual(existsSync(decisions) ? Object.keys(JSON.parse(readFileSync(decisions, "utf8")).entries ?? {}) : [], []);
  const inBrowser = JSON.stringify(await (await worker()).evaluate(async () => [await chrome.storage.local.get(), await chrome.storage.session.get()]));
  for (const secret of ["disputed", "gone.com", "app.com", "good source"]) assert.equal(inBrowser.includes(secret), false, secret);
});

test("changing the window during a check stops it, and no page gets the answer of another", async () => {
  const regular = await browser.context.newPage();
  await regular.goto(url("regular.com", "good regular"));
  const regularTab = await useRegular(regular);
  await open(regular);
  await use(page.tabId, page.windowId);
  await pause(500); // The page that is open there is checked again.
  await backend.send({ ai: "hang" });
  const before = await requests();
  await page.goto(url("slow.com", "bad slow"));
  await until(async () => await requests() === before + 1, "the model works on it");
  await use(regularTab.id, regularTab.windowId);
  await until(async () => (await stateOf(page.tabId)).state === "pending" && (await overlay(page)) === null, "the check ended");
  await pause(500);
  assert.deepEqual([await overlay(page), (await overlay(regular))?.kind === "cover"], [null, false]);
  assert.equal((await kept()).pages, 0);
  await use(page.tabId, page.windowId);
  await blocked(page, "checked again when it is in use");
  await open(regular);
  // The other direction.
  await use(regularTab.id, regularTab.windowId);
  await pause(500);
  await backend.send({ ai: "hang" });
  const second = await requests();
  await regular.goto(url("regular.com", "bad regular"));
  await until(async () => await requests() === second + 1, "the model works on it");
  await use(page.tabId, page.windowId);
  await pause(500);
  assert.notEqual((await overlay(regular))?.kind, "cover");
  await regular.close();
});

test("closing an Incognito window during a check stops it", async () => {
  const other = await openIncognito(browser, url("empty.com", "good empty"));
  await checked(other.tabId);
  await backend.send({ ai: "hang" });
  const before = await requests();
  await other.goto(url("closing.com", "bad closing"));
  await until(async () => await requests() === before + 1, "the model works on it");
  await (await worker()).evaluate((id) => chrome.windows.remove(id), other.windowId);
  await use(page.tabId, page.windowId);
  // The simulated model handles one page at a time, so this works only if the first one ended.
  await page.goto(url("after.com", "bad after"));
  await blocked(page);
  assert.equal((await kept()).pages, 1, "only the page in use");
});

test("the blocklist applies, and Chrome shows its own message", async (t) => {
  await page.goto("http://www.youtube.com/");
  await until(async () => /ERR_BLOCKED_BY_CLIENT/.test(await page.evaluate("document.body.innerText")), "blocked by Chromium");
  assert.equal(browser.requests.some((request) => request.includes("youtube.com")), false, "the website was not contacted");
  t.diagnostic("Chrome does not show pages of an extension in the main frame of an Incognito tab (spanning).");
});

test("a lost connection opens Incognito pages, and they are checked again afterwards", async () => {
  await fresh();
  await backend.action("clearCache");
  await page.goto(url("lost.com", "bad lost"));
  await blocked(page);
  await backend.kill();
  await open(page);
  backend = await startBackend(browser.dataDir);
  await blocked(page, "blocked again");
  assert.deepEqual(await kept(), { pages: 1, cached: 0, blocked: 0, overrides: 0 });
});

test("both kinds of windows use one daily limit, without session or AI", async () => {
  await backend.action("stopSession");
  await open(page);
  await backend.action("saveLimit", { limit: { id: "", kind: "website", target: "video.com", minutesPerDay: 1, enabled: true } });
  const used = async () => (await backend.snapshot()).limits[0].usedSeconds;
  const before = await requests();
  await page.goto(url("video.com", "bad video"));
  await until(async () => await used() >= 2, "Incognito counts");
  const regular = await browser.context.newPage();
  await regular.goto(url("video.com", "bad video"));
  await useRegular(regular);
  const between = await used();
  await until(async () => await used() >= between + 2, "the regular window continues the same count");
  // Shortly before the end.
  await backend.close();
  const { limits: [limit] } = JSON.parse(readFileSync(join(browser.dataDir, "state.json"), "utf8"));
  const usage = JSON.parse(readFileSync(join(browser.dataDir, "usage.json"), "utf8"));
  assert.deepEqual(Object.keys(usage.used), [limit.id], "only the time is saved");
  writeFileSync(join(browser.dataDir, "usage.json"), JSON.stringify({ ...usage, used: { [limit.id]: 57_000 } }));
  backend = await startBackend(browser.dataDir);
  await useRegular(regular);
  assert.match((await blocked(regular, "the regular page is covered")).text, /used up for today/);
  assert.match((await blocked(page, "the Incognito page is covered, although its window is not in use")).text, /used up for today/);
  await page.goto(url("video.com", "another video"));
  await until(async () => /ERR_BLOCKED_BY_CLIENT/.test(await page.evaluate("document.body.innerText")), "a new visit is blocked");
  assert.equal(await requests(), 0, "no AI");
  assert.ok(before > 0);
  await backend.action("removeLimit", { id: limit.id });
  await regular.close();
});

test("withdrawing the permission ends everything in Incognito windows", async () => {
  await declare();
  await backend.action("startSession", { minutes: 30 });
  await use(page.tabId, page.windowId);
  await page.goto(url("revoked.com", "bad revoked"));
  await blocked(page);
  await allowIncognito(browser, false);
  await open(page);
  await until(async () => (await backend.snapshot()).incognitoAccess === false, "the application knows");
  assert.equal((await kept()).pages, 0);
  const before = await requests();
  await page.goto(url("revoked.com", "bad again"));
  await pause(1500);
  assert.equal(await overlay(page), null);
  assert.equal(await requests(), before);
});
