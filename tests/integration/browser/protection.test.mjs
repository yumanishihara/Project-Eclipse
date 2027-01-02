// What the user notices when websites are not checked, and that checks return by themselves.
// Every test looks at the page itself: whether it is covered, and what it says.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { betweenSessions, blocked, browserWorker, build, open, overlay, start, startBackend, until } from "./harness.mjs";

let browser;
let backend;
let page;
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const url = (host, title, path = "/") => `http://${host}${path}?title=${encodeURIComponent(title)}`;
const inWorker = async (work, value) => (await browserWorker(browser)).evaluate(work, value);
const badge = () => inWorker(async () => ({ text: await chrome.action.getBadgeText({}), title: await chrome.action.getTitle({}) }));
const ai = (command) => backend.send({ ai: command });
const phase = (expected) => until(async () => (await backend.snapshot()).ai.phase === expected, `AI is ${expected}`, 20000);
const says = (text, label, timeout) => until(async () => { const shown = await overlay(page); return shown?.kind === "note" && text.test(shown.text); }, label ?? String(text), timeout);
const pageState = async () => inWorker(async () => { const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true }); return chrome.tabs.sendMessage(tab.id, { type: "ECLIPSE_PAGE_STATE" }, { frameId: 0 }); });

before(async () => {
  build();
  browser = await start();
  backend = await startBackend(browser.dataDir);
  await backend.action("finishOnboarding", { consent: true });
  await backend.action("addTask", { title: "Write the synthetic report" });
  await backend.action("startSession", { minutes: 60 });
  await phase("ready");
  page = await browser.context.newPage();
});
after(async () => {
  await backend?.close().catch(() => {});
  await browser?.stop();
});

test("every irrelevant page is covered and every relevant one stays open, in any order", async () => {
  for (const [host, title] of [["a.com", "bad one"], ["b.com", "good one"], ["a.com", "bad two"], ["a.com", "good two"], ["b.com", "bad one"], ["a.com", "bad one"]]) {
    await page.goto(url(host, title));
    if (title.startsWith("bad")) await blocked(page, `${host} ${title}`);
    else {
      await until(async () => (await pageState())?.state === "checked", `${host} ${title} is checked`);
      await open(page);
    }
  }
  assert.equal((await badge()).text, "");
});

test("links from search results with a text fragment are checked like others", async () => {
  await page.goto(`${url("found.com", "bad result")}#:~:text=synthetic%20paragraph`);
  await blocked(page, "a text fragment");
  await page.goto(`${url("found.com", "bad result", "/other")}#part:~:text=synthetic`);
  await blocked(page, "an anchor and a text fragment");
  await page.goto("http://name:word@found.com/login-free?title=bad+address");
  await blocked(page, "an address with a name and password");
});

test("two tabs are checked independently, and returning to one needs no reload", async () => {
  const other = await browser.context.newPage();
  await other.goto(url("twotabs.com", "good tab"));
  await until(async () => (await pageState())?.state === "checked", "the second tab");
  await page.goto(url("twotabs.com", "bad tab"));
  await page.bringToFront();
  await blocked(page);
  await other.bringToFront();
  await open(other);
  await other.close();
  await page.bringToFront();
  await blocked(page);
});

test("a changed task and a new session lead to new checks of open pages", async () => {
  await page.goto(url("change.com", "bad change"));
  await blocked(page);
  const before = await backend.send({ requests: true });
  await backend.action("addTask", { title: "Another synthetic task" });
  await until(async () => await backend.send({ requests: true }) > before, "it was asked again");
  await blocked(page);
  await backend.action("stopSession");
  await open(page);
  await backend.action("addTask", { title: "Write the synthetic report" });
  await backend.action("startSession", { minutes: 60 });
  await blocked(page, "in the new session");
});

test("while AI does not work, every page says so and the button of the extension too", async () => {
  await ai("crash");
  await phase("failed");
  await until(async () => (await badge()).text === "!", "the mark on the button");
  assert.match((await badge()).title, /AI is not available\. Pages are not checked/);
  // More than one page: a single message at the beginning would look like protection afterwards.
  for (const host of ["one.com", "two.com", "three.com"]) {
    await page.goto(url(host, "bad unprotected"));
    await says(/AI is not available.*Only your blocklist applies/s, host);
    assert.ok(["unchecked", "failed"].includes((await pageState()).state), "never counted as checked");
  }
  // The model comes back without the user, and the open page is checked without a reload.
  await phase("ready");
  await blocked(page, "checked as soon as AI is back");
  assert.equal((await badge()).text, "");
});

test("a page whose check takes too long is explained and tried again by itself", async () => {
  await betweenSessions(backend, () => backend.action("updateSettings", { patch: { assessmentTimeoutSeconds: 10 } }));
  await backend.send({ delay: 11000 });
  await page.goto(url("slow.com", "bad slow"));
  await says(/took too long/, undefined, 25000);
  assert.equal(await until(() => inWorker(async () => { const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true }); return chrome.action.getBadgeText({ tabId: tab.id }); }), "the mark for this tab"), "!");
  assert.equal((await backend.snapshot()).cachedDecisions >= 0 && (await pageState()).state, "failed", "it does not count as allowed");
  await backend.send({ delay: 0 });
  await until(async () => (await overlay(page))?.kind === "cover", "the second check", 40000);
  await blocked(page);
});

test("a slow model is not taken away from the pages that it can check", async () => {
  await backend.send({ delay: 11000 });
  for (let number = 1; number <= 4; number += 1) {
    await page.goto(url(`slow${number}.com`, "bad slow"));
    await says(/took too long/, `page ${number}`, 25000);
  }
  await until(async () => /longer than the time allowed/.test((await backend.snapshot()).ai.message), "the window of Eclipse explains it");
  assert.equal((await backend.snapshot()).ai.phase, "ready");
  await backend.send({ delay: 0 });
  await page.goto(url("quick.com", "bad quick"));
  await blocked(page);
  await betweenSessions(backend, () => backend.action("updateSettings", { patch: { assessmentTimeoutSeconds: 20 } }));
});

test("a lost connection during a session is visible on new pages", async () => {
  await backend.kill();
  await until(async () => (await badge()).text === "!", "the mark on the button");
  await page.goto(url("lost.com", "bad lost"));
  await says(/connection to Eclipse was interrupted/);
  await page.goto(url("lost2.com", "bad lost"));
  await says(/connection to Eclipse was interrupted/);
  backend = await startBackend(browser.dataDir);
  await blocked(page, "checked again after the restart");
  await until(async () => (await badge()).text === "", "no mark any more");
});

test("an application is checked next to pages, visibly and with effect, and pages still work", async () => {
  await backend.action("updateSettings", { patch: { applicationMonitoring: true, windowTitles: true, assessingDisplay: "indicator" } });
  await phase("ready");
  await backend.send({ delay: 1500 });
  const use = (title) => backend.send({ window: { program: "steam.exe", title } });
  const indicator = () => backend.send({ indicator: true });
  assert.equal(await indicator(), null, "not shown just because applications are observed");
  const minimized = await use("bad game");
  const checking = await until(indicator, "the check is shown", 10000);
  assert.deepEqual(checking, { text: "Evaluating Steam…", checking: true });
  assert.equal(await until(async () => (await backend.snapshot()).blocked.some(({ host }) => /steam/i.test(host)), "the decision", 10000), true);
  assert.equal(await indicator(), null, "gone with the decision");
  await until(async () => await use("bad game") > minimized, "it is minimized again without a new check", 10000);
  await use("");
  await page.goto(url("beside.com", "bad beside"));
  await blocked(page);
  await backend.send({ delay: 0 });
  await backend.action("updateSettings", { patch: { applicationMonitoring: false, assessingDisplay: "none" } });
});

test("without a session nothing is marked and no page says anything", async () => {
  await backend.action("stopSession");
  await page.goto(url("free.com", "bad free"));
  await pause(1500);
  assert.equal(await overlay(page), null);
  assert.equal((await badge()).text, "");
  await backend.close();
  await page.goto(url("free2.com", "bad free"));
  await pause(1500);
  assert.equal(await overlay(page), null, "Eclipse was closed on purpose");
  assert.equal((await badge()).text, "");
  backend = null;
});
