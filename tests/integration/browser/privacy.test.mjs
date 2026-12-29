// The privacy limits of page reading and the blocklist rules in a real browser.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, test } from "node:test";
import { blocked, build, EXTENSION_ID, open, overlay, start, startBackend, until } from "./harness.mjs";

let browser;
let backend;
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const url = (host, title, path = "/") => `http://${host}${path}?title=${encodeURIComponent(title)}`;
const count = async () => (await backend.snapshot()).cachedDecisions;

before(async () => {
  build();
  browser = await start();
  backend = await startBackend(browser.dataDir);
  await backend.action("finishOnboarding", { consent: true });
  await backend.action("addTask", { title: "Write the synthetic report" });
  await backend.action("startSession", { minutes: 30 });
});
after(async () => {
  await backend?.close().catch(() => {});
  await browser?.stop();
});

async function sample(body, limit = 4000) {
  const page = await browser.context.newPage();
  try {
    await page.goto("about:blank");
    await page.setContent(`<!doctype html><title>x</title><main>${body}</main>`);
    await page.evaluate(await readFile(new URL("../../../apps/chrome-extension/assessment/page-content.js", import.meta.url), "utf8"));
    return await page.evaluate((max) => ({
      text: globalThis.EclipseAssessment.excerpt(document, max), secret: globalThis.EclipseAssessment.hasPasswordField(document)
    }), limit);
  } finally { await page.close(); }
}

test("hidden text inside a visible paragraph is never read", async () => {
  const hidden = [
    `<span style="display:none">SECRET</span>`, `<span style="visibility:hidden">SECRET</span>`,
    `<span style="opacity:0">SECRET</span>`, `<span style="opacity:.01">SECRET</span>`, `<span hidden>SECRET</span>`,
    `<span aria-hidden="true">SECRET</span>`, `<span aria-hidden="TRUE">SECRET</span>`, `<span inert>SECRET</span>`,
    `<span style="font-size:0">SECRET</span>`, `<span style="color:transparent">SECRET</span>`,
    `<span style="position:absolute;left:-9999px">SECRET</span>`, `<span style="position:absolute;clip:rect(0,0,0,0)">SECRET</span>`,
    `<span style="position:absolute;clip-path:inset(50%)">SECRET</span>`,
    `<span style="position:absolute;width:1px;height:1px;overflow:hidden">SECRET</span>`,
    `<span style="display:block;height:0;overflow:hidden">SECRET</span>`, `<span style="display:block;text-indent:-9999px">SECRET</span>`,
    `<div style="display:none"><b><i>SECRET</i></b></div>`, `<details><summary>More</summary>SECRET</details>`,
    `<span contenteditable>SECRET</span>`, `<span contenteditable="plaintext-only">SECRET</span>`, `<textarea>SECRET</textarea>`,
    `<button>SECRET</button>`, `<select><option>SECRET</option></select>`, `<output>SECRET</output>`,
    `<script type="text/plain">SECRET</script>`, `<template>SECRET</template>`, `<noscript>SECRET</noscript>`,
    `<iframe srcdoc="SECRET"></iframe>`, `<span role="textbox">SECRET</span>`, `<!-- SECRET -->`,
    `<div><template shadowrootmode="closed"><b>Shown</b></template>SECRET</div>`,
    `<details><summary>More</summary><details open><summary>Inner</summary>SECRET</details></details>`
  ];
  for (const part of hidden) {
    const { text } = await sample(`<div>The visible sentence before is long enough. </div><p>The visible sentence starts here ${part} and it ends here.</p>`
      + `<ul><li>Another visible line that is long enough ${part}</li></ul>`);
    assert.match(text, /The visible sentence starts here/, part);
    assert.doesNotMatch(text, /SECRET/, part);
  }
  // Everything inside a hidden container is left out, even if a part of it is shown again.
  const outer = await sample(`<div style="opacity:0"><p>SECRET text in a hidden container that is long.</p></div><div style="visibility:hidden">`
    + `<p>SECRET text in a hidden container that is long.</p><p style="visibility:visible">This paragraph is visible again inside of it.</p></div>`);
  assert.equal(outer.text, "");
});

test("without the visibility function of the browser nothing is read", async () => {
  const { text, secret } = await sample(`<script>delete Element.prototype.checkVisibility</script><p>A visible paragraph that is long enough.</p><input type="password" hidden>`);
  assert.equal(text, "");
  assert.equal(secret, true);
});

test("a visible password field is found after a hidden one", async () => {
  for (const [fields, expected] of [
    [`<input type="password" hidden><input type="password">`, true],
    [`<input type="text" autocomplete="current-password">`, true],
    [`<input type="text" autocomplete="one-time-code">`, true],
    [`<input type="password" hidden>`, false],
    [`<input type="text">`, false]
  ]) assert.equal((await sample(fields)).secret, expected, fields);
});

test("reading is limited on huge and deep pages", async () => {
  const many = await sample(`<script>const main = document.querySelector("main");
    for (let i = 0; i < 60000; i += 1) { const p = document.createElement("p"); p.textContent = "Paragraph number " + i + " is long enough."; main.append(p); }</script>`, 1000);
  assert.ok(many.text.length > 900 && many.text.length <= 1000);
  const deep = await sample(`<p>The first paragraph is long enough to count.</p>${"<div>".repeat(500)}<p>DEEP text that is long enough to count here.</p>`);
  assert.match(deep.text, /first paragraph/);
  assert.doesNotMatch(deep.text, /DEEP/);
});

test("Chrome's rules match the same addresses as Eclipse", async () => {
  const cases = JSON.parse(await readFile(new URL("../../fixtures/url-matching.json", import.meta.url), "utf8"));
  const wrong = await browser.worker.evaluate(async ({ entries, id }) => {
    const { createStrictRules } = await import(`chrome-extension://${id}/desktop/enforcement.js`).catch(() => ({}));
    const make = createStrictRules ?? ((patterns) => patterns.map((pattern, index) => {
      const slash = pattern.indexOf("/");
      return { id: 1 + index, action: { type: "block" }, condition: { resourceTypes: ["main_frame"],
        ...(slash < 0 ? { requestDomains: [pattern] } : { urlFilter: `||${pattern}^`, isUrlFilterCaseSensitive: false }) } };
    }));
    const failed = [];
    for (const { pattern, url, matches, redirect = matches } of entries) {
      if (!/^https?:/.test(url)) continue;
      const [rule] = make([pattern]);
      await chrome.declarativeNetRequest.updateSessionRules({ removeRuleIds: [90], addRules: [{ ...rule, id: 90, action: { type: "block" } }] });
      const { matchedRules } = await chrome.declarativeNetRequest.testMatchOutcome({ url, type: "main_frame", method: "get" });
      if (matchedRules.some(({ ruleId }) => ruleId === 90) !== redirect) failed.push(`${pattern} ${url}`);
    }
    await chrome.declarativeNetRequest.updateSessionRules({ removeRuleIds: [90] });
    return failed;
  }, { entries: cases, id: EXTENSION_ID });
  assert.deepEqual(wrong, []);
});

test("a path on an unusual port is covered by the overlay", async () => {
  await backend.action("addSite", { list: "strict", pattern: "localhost/listed" });
  const page = await browser.context.newPage();
  await page.goto(`http://localhost:${browser.port}/listed?title=good`);
  assert.match((await blocked(page)).text, /website is blocked/);
  await backend.action("removeSite", { list: "strict", pattern: "localhost/listed" });
  await page.close();
});

test("content that changes without a new address or title is noticed", async () => {
  const page = await browser.context.newPage();
  await page.goto(url("feed.com", "good feed"));
  await until(async () => (await overlay(page)) === null, "assessed");
  const before = await count();
  await page.evaluate(() => { document.querySelector("h1").textContent = "A completely different subject"; });
  await until(async () => await count() > before, "assessed again", 15000);
  await page.close();
});

test("a page that changes all the time does not occupy the model", async () => {
  const page = await browser.context.newPage();
  await page.goto(url("ticker.com", "good ticker"));
  await until(async () => (await overlay(page)) === null, "assessed");
  const before = await count();
  await page.evaluate(() => {
    const line = document.createElement("p");
    document.querySelector("main").append(line);
    let number = 0;
    setInterval(() => { line.textContent = `The current value of the synthetic counter is ${number += 1}`; document.title = `(${number}) good ticker`; }, 50);
  });
  await pause(9000);
  assert.ok(await count() - before <= 1, "counters are not a new topic");
  await page.close();
});

test("leaving a tab stops its assessment, and returning starts it again", async () => {
  const reached = await backend.send({ requests: true });
  await backend.send({ ai: "hang" });
  const first = await browser.context.newPage();
  await first.goto(url("leaving.com", "bad and slow"));
  await until(async () => await backend.send({ requests: true }) > reached, "the model is busy");
  const before = await count();
  const second = await browser.context.newPage();
  await second.goto(url("leaving.com", "good second"));
  // Without a cancellation the only model would still be occupied.
  await until(async () => await count() > before, "the second tab is assessed", 5000);
  assert.equal((await backend.snapshot()).blocked.some(({ title }) => title === "bad and slow"), false);
  await first.bringToFront();
  await blocked(first, "assessed on return");
  await first.close();
  await second.close();
});

test("the page tells the popup whether it was checked", async () => {
  const page = await browser.context.newPage();
  await page.goto(url("shown.com", "good shown"));
  await until(async () => (await overlay(page)) === null, "assessed");
  const ask = () => browser.worker.evaluate(async () => {
    const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
    return chrome.tabs.sendMessage(tab.id, { type: "ECLIPSE_PAGE_STATE" }, { frameId: 0 });
  });
  await until(async () => (await ask())?.state === "checked", "checked");
  await page.close();
});

test("private windows: the blocklist applies, but pages are never read", async (t) => {
  const other = await start({ incognito: true });
  let desktop;
  t.after(async () => { await desktop?.close(); await other.stop(); });
  desktop = await startBackend(other.dataDir);
  await desktop.action("finishOnboarding", { consent: true });
  await desktop.action("addTask", { title: "Write the synthetic report" });
  await desktop.action("startSession", { minutes: 30 });
  assert.equal(await other.worker.evaluate(() => chrome.extension.isAllowedIncognitoAccess()), true);
  await until(() => other.worker.evaluate(async () => (await chrome.declarativeNetRequest.getDynamicRules()).length > 0), "rules");
  await other.worker.evaluate(() => chrome.windows.create({ incognito: true, url: ["http://hidden.com/?title=bad%20private", "http://www.youtube.com/"] }));
  await until(() => other.requests.some((request) => request.includes("hidden.com")), "the private page is open");
  await pause(3000);
  const tabs = await other.worker.evaluate(async () => (await chrome.tabs.query({})).filter(({ incognito }) => incognito).map(({ url }) => url));
  t.diagnostic(JSON.stringify(tabs));
  const snapshot = await desktop.snapshot();
  assert.deepEqual([snapshot.cachedDecisions, snapshot.blocked.length], [0, 0], "nothing was assessed");
  assert.equal(JSON.stringify(snapshot).includes("hidden.com"), false);
  assert.equal(other.requests.some((request) => request.includes("youtube.com")), false, "the listed site was not contacted");
});
