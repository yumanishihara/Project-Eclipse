// Daily limits and scheduled sessions in a real browser with the real desktop backend.
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { blocked, build, EXTENSION_ID, open, overlay, start, startBackend, until } from "./harness.mjs";

let browser;
let backend;
let page;
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const url = (host, title, path = "/") => `http://${host}${path}?title=${encodeURIComponent(title)}`;
const rules = () => browser.worker.evaluate(() => chrome.declarativeNetRequest.getDynamicRules());
const used = async () => (await backend.snapshot()).limits[0].usedSeconds;
const waits = () => until(async () => /Your focus session is waiting/.test((await overlay(page))?.text), "the page waits");

before(async () => {
  build();
  browser = await start();
  backend = await startBackend(browser.dataDir);
  // Every permission for AI is given. Only the session is missing.
  await backend.action("finishOnboarding", { consent: true });
  await backend.action("addTask", { title: "Write the synthetic report" });
  page = await browser.context.newPage();
});
after(async () => {
  await backend?.close().catch(() => {});
  await browser?.stop();
});

test("only a limited website in the tab in use is counted, without session or AI", async () => {
  await page.goto(url("video.com", "bad video"));
  await backend.action("saveLimit", { limit: { id: "", kind: "website", target: "video.com", minutesPerDay: 1, enabled: true } });
  await until(async () => await used() >= 2, "the time counts");
  assert.equal((await backend.snapshot()).limits[0].problem, null);
  await open(page);
  const other = await browser.context.newPage();
  await other.goto(url("reading.com", "bad reading"));
  await pause(1500);
  const before = await used();
  await pause(2000);
  assert.equal(await used(), before, "another tab is in use");
  await other.close();
  assert.equal(await backend.send({ requests: true }), 0);
  const { ai, tasks: [{ id }] } = await backend.snapshot();
  assert.equal(ai.phase, "idle", "the model was not loaded");
  await backend.action("removeTask", { id });
});

test("a used-up limit blocks the open page and new visits until it is changed", async () => {
  await backend.close();
  const { limits: [{ id }] } = JSON.parse(readFileSync(join(browser.dataDir, "state.json"), "utf8"));
  const now = new Date();
  const date = [now.getFullYear(), now.getMonth() + 1, now.getDate()].map((part) => String(part).padStart(2, "0")).join("-");
  writeFileSync(join(browser.dataDir, "usage.json"), JSON.stringify({ date, used: { [id]: 57_000 } }));
  backend = await startBackend(browser.dataDir);
  await page.bringToFront();
  const shown = await blocked(page, "the open page is covered");
  assert.match(shown.text, /blocked for today .*used up for today.*You can change your limits/s);
  assert.deepEqual((await rules()).map((rule) => rule.id), [11000]);
  await page.goto(url("video.com", "good video"));
  assert.match(page.url(), /blocked\.html$/);
  await page.goto(url("reading.com", "bad reading"));
  await pause(300);
  await open(page);
  // Interrupted: the limit stays for a while.
  await backend.kill();
  await until(() => browser.worker.evaluate(async () => (await chrome.alarms.getAll()).length === 1), "release is planned");
  assert.equal((await rules()).length, 1);
  backend = await startBackend(browser.dataDir);
  const [{ usedSeconds: _used, usedUp, problem: _problem, ...limit }] = (await backend.snapshot()).limits;
  assert.equal(usedUp, true);
  await backend.action("saveLimit", { limit: { ...limit, minutesPerDay: 30 } });
  await until(async () => (await rules()).length === 0, "released");
  await page.goto(url("video.com", "good video"));
  await open(page);
  await backend.action("removeLimit", { id: limit.id });
});

test("a scheduled session waits for a task, and the page leads to Eclipse", async (t) => {
  const now = new Date();
  const minute = now.getHours() * 60 + now.getMinutes();
  if (minute < 1 || minute > 1435) return t.skip("The schedule would start or end during the test.");
  await page.goto(url("reading.com", "good reading"));
  const schedule = { id: "", name: "Now", days: [0, 1, 2, 3, 4, 5, 6], startMinute: 1, endMinute: 1439, enabled: true };
  await backend.action("saveSchedule", { schedule });
  await waits();
  await until(async () => (await rules()).length === 5, "the blocklist applies");
  const popup = await browser.context.newPage();
  await popup.goto(`chrome-extension://${EXTENSION_ID}/popup/popup.html`);
  await until(async () => /waiting for your task/.test(await popup.locator("#desktop-session").textContent()), "the popup says so");
  await popup.close();
  await page.bringToFront();
  await waits();
  const opened = backend.events.length;
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Enter");
  await until(() => backend.events.slice(opened).includes("open_window"), "Eclipse opens");
  await backend.action("addTask", { title: "Write the synthetic report" });
  await until(async () => (await backend.snapshot()).session?.scheduleId, "the session starts");
  await open(page);
  await page.goto(url("reading.com", "bad reading"));
  await blocked(page);
});

test("a scheduled session can be ended, and nothing stays blocked", async () => {
  await backend.action("stopSession");
  await open(page);
  await until(async () => (await rules()).length === 0, "rules removed");
  const { gate, session } = await backend.snapshot();
  assert.deepEqual([gate, session], [null, null]);
});

test("a schedule with a task checks pages at once, and a dispute leaves the task alone", async (t) => {
  const now = new Date();
  const minute = now.getHours() * 60 + now.getMinutes();
  if (minute < 1 || minute > 1435) return t.skip("The schedule would start or end during the test.");
  const [schedule] = (await backend.snapshot()).schedules;
  await backend.action("saveSchedule", { schedule: { ...schedule, task: "Write the assigned report" } });
  const { gate, session, tasks } = await backend.snapshot();
  assert.equal(gate, null);
  assert.deepEqual(tasks.filter(({ active }) => active).map(({ id, title }) => [id, title]), [[session.assignedTask, "Write the assigned report"]]);
  await page.goto(url("assigned.com", "good assigned"));
  await open(page);
  await page.goto(url("assigned.com", "bad assigned"));
  await blocked(page);
  const { assessmentId } = (await backend.snapshot()).blocked.find(({ host }) => host === "assigned.com");
  const answer = await backend.send({ dispute: { id: assessmentId, explanation: "needed because of the task" } });
  assert.equal(answer.outcome, "accepted");
  await open(page);
  await assert.rejects(backend.action("declareTask", { title: "Watch films", minutes: null }), /stays until the session ends/);
  await assert.rejects(backend.action("finishTask"), /stays until the session ends/);
  const after = await backend.snapshot();
  assert.deepEqual([after.session, after.tasks.filter(({ active }) => active).map(({ id, title }) => [id, title])], [session, [[session.assignedTask, "Write the assigned report"]]]);
  await backend.action("stopSession");
  await until(async () => (await rules()).length === 0, "rules removed");
});
