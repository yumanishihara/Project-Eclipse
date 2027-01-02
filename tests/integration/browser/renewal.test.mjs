// An update of Eclipse replaces the files of the extension while the browser runs.
import assert from "node:assert/strict";
import { appendFileSync, cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { stampExtension } from "../../../apps/desktop/scripts/stamp-extension.mjs";
import { blocked, browserWorker, build, developerMode, source, start, startBackend, until } from "./harness.mjs";

const folder = join(mkdtempSync(join(tmpdir(), "eclipse-renewal-")), "chrome-extension");
let browser;
let backend;
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const inWorker = async (work, value) => (await browserWorker(browser)).evaluate(work, value);
const running = () => inWorker(() => globalThis.syntheticUpdate ?? 0).catch(() => null);
const connected = () => until(async () => (await backend.snapshot()).browserConnections === 1, "connected", 40000);
async function update(number) {
  await backend.close();
  const worker = join(folder, "background.js");
  writeFileSync(worker, readFileSync(worker, "utf8").replace(/^globalThis\.syntheticUpdate.*\n/m, ""));
  appendFileSync(worker, `globalThis.syntheticUpdate = ${number};\n`);
  stampExtension(folder);
  backend = await startBackend(browser.dataDir);
}

before(async () => {
  build();
  cpSync(source, folder, { recursive: true });
  stampExtension(folder);
  browser = await start({ extension: folder });
  await developerMode(browser);
  backend = await startBackend(browser.dataDir);
  await backend.action("finishOnboarding", { consent: true });
  await connected();
});
after(async () => {
  await backend?.close().catch(() => {});
  await browser?.stop();
  rmSync(join(folder, ".."), { recursive: true, force: true });
});

test("the extension stays as it is when Eclipse only restarts", async () => {
  await inWorker(() => { globalThis.sameWorker = true; });
  await backend.close();
  backend = await startBackend(browser.dataDir);
  await connected();
  await pause(1500);
  assert.equal(await inWorker(() => globalThis.sameWorker), true);
});

test("new files are used after each update, without the user, and only one reload is needed", async () => {
  for (const number of [1, 2]) {
    await update(number);
    await until(async () => await running() === number, `update ${number} runs`, 40000);
    await connected();
    await inWorker(() => { globalThis.sameWorker = true; });
    await pause(1500);
    assert.equal(await inWorker(() => globalThis.sameWorker), true, "no second reload");
  }
});

test("pages are checked after an update", async () => {
  await backend.action("addTask", { title: "Write the synthetic report" });
  await backend.action("startSession", { minutes: 30 });
  const page = await browser.context.newPage();
  await page.goto("http://updated.com/?title=bad%20page");
  await blocked(page);
});
