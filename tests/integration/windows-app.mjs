// The windows of the real application on Windows: node windows-app.mjs <eclipse-desktop.exe>
// The browser tests use the same pages, but without real windows. Here the pages are controlled
// through the debugging port of WebView2, and Windows says where the windows are.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const PORT = 9333;
const wait = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));
async function until(check, text, limit = 15000) {
  for (const end = Date.now() + limit; Date.now() < end; await wait(50)) {
    const value = await check();
    if (value) return value;
  }
  throw new Error(`Timed out: ${text}`);
}

const app = spawn(process.argv[2], [], {
  stdio: "inherit",
  env: {
    ...process.env, ECLIPSE_DATA_DIR: mkdtempSync(join(tmpdir(), "eclipse-")),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`
  }
});
/** Sizes and places of the visible windows of Eclipse that are on the screen. */
const onScreen = () => JSON.parse(execFileSync("python", [fileURLToPath(new URL("windows-of.py", import.meta.url)), String(app.pid)], { encoding: "utf8" }));
/** The box in the middle of the screen is the only window there. */
const box = () => onScreen().filter(({ middle }) => middle);

let browser;
try {
  browser = await until(() => chromium.connectOverCDP(`http://127.0.0.1:${PORT}`).catch(() => null), "the debugging port", 60000);
  const page = (name) => until(() => browser.contexts().flatMap((context) => context.pages()).find((item) => item.url().includes(name)), name);
  const settings = await page("settings.html");
  await settings.getByRole("button", { name: "Agree and continue" }).click();
  const bar = await page("bar.html");
  await settings.close();
  const open = async () => {
    if (await bar.locator("#chevron").isVisible()) await bar.locator("#chevron").click();
    await bar.locator("#input").waitFor();
  };
  const report = async (text) => {
    const message = browser.contexts().flatMap((context) => context.pages()).find((item) => item.url().includes("message.html"));
    console.log(text, JSON.stringify(onScreen()), "content:", message ? JSON.stringify(await message.locator("#app").textContent()) : "no window");
  };

  // Twice, because the first message creates the window and the second one uses it again.
  for (const round of [1, 2]) {
    await open();
    await bar.locator("#input").fill(`Write report ${round}`);
    await bar.locator("#minutes").fill("0");
    await bar.locator("#send").click();
    await until(() => box().length, "the rejection appears");
    await report(`rejected ${round}:`);
    await wait(4500);
    await report(`rejected ${round}, later:`);
    assert.deepEqual(box(), [], "The rejection is still there.");

    await bar.locator("#minutes").fill("30");
    await bar.locator("#send").click();
    await until(() => box().length, "the acceptance appears");
    await report(`accepted ${round}:`);
    await wait(3000);
    await report(`accepted ${round}, later:`);
    assert.deepEqual(box(), [], "The acceptance is still there.");
    await open();
    await bar.locator("#light").click();
    await bar.locator("#stop").click();
    await bar.locator("#light").click();
  }
  console.log("TESTED: messages disappear.");
} finally {
  await browser?.close().catch(() => {});
  app.kill();
}
