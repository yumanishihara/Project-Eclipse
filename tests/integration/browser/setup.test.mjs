// The setup of the first start, connected to the real engine. What the application and the system do
// for it, such as the folder that opens, is answered by the test.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { until } from "./harness.mjs";
import { backend, begin, called, changed, end, eventually, models, open, problems, restart, shell, shot, state } from "./windows.mjs";

let page;
const size = { width: 960, height: 720 };
const heading = (name) => page.getByRole("heading", { name, level: 1 }).waitFor();
const button = (name) => page.getByRole("button", { name, exact: true });
const mark = async (step) => (await page.locator(`#step-${step} small`).allInnerTexts()).join();
/** The picture after its animations. */
const look = async (name) => { await page.evaluate(() => { for (const one of document.getAnimations()) if (one.effect.getComputedTiming().endTime < Infinity) one.finish(); }); await shot(page, `setup-${name}`); };
const start = async (view = size) => { page = await open("settings", view); };
/** A part of the practice screen. */
const practice = (selector) => page.locator(`.practice ${selector}`);

// The same on every computer that runs the tests. One test is about a Mac.
const WINDOWS = { platform: "windows", titleAccess: true };

before(async () => { shell.system = WINDOWS; shell.startsAtSignIn = false; await begin("--no-model"); await backend.send({ browsers: ["chrome", "firefox", "safari"] }); });
after(end);

test("it opens by itself, explains what Eclipse sees and needs an answer", async () => {
  await start();
  await heading("Stay with your task");
  await page.getByText("What you agree to").waitFor();
  assert.equal(await page.locator("#step-browser").isDisabled(), true, "nothing goes on without the agreement");
  assert.equal(await page.getByText("Step 1 of 6").count(), 1);
  await look("1-welcome");
  await button("Agree and continue").click();
  await heading("Connect your browser");
  assert.equal(await mark("welcome"), "Done");
  assert.equal((await state()).setup.step, "browser");
});

test("later means later, and the settings lead back", async () => {
  await button("Finish later").click();
  await heading("General");
  await restart("--no-model");
  await backend.send({ browsers: ["chrome", "firefox", "safari"] });
  await start();
  await heading("General");
  await button("Continue the setup").click();
  await heading("Connect your browser");
  await until(async () => !(await state()).setup.postponed, "it opens by itself again");
});

test("each browser has its own steps with a picture for each", async () => {
  await page.locator("#pick-chrome").click();
  const frames = page.locator(".frames button");
  assert.equal(await frames.count(), 5);
  const drawn = new Set();
  for (let index = 0; index < 5; index += 1) {
    await frames.nth(index).click();
    assert.equal(await page.locator(`#frame-${index}`).getAttribute("aria-pressed"), "true");
    // The picture says the same as the text.
    assert.equal(await page.locator(".scene").getAttribute("aria-label"), await frames.nth(index).innerText());
    drawn.add(await page.locator(".scene").getAttribute("class"));
    await look(`2-browser-chrome-${index + 1}`);
  }
  assert.equal(drawn.size, 5);
  await button("Copy chrome://extensions").waitFor();
  await page.locator("#begin-browser").click();
  await until(() => called("open_place").at(-1)?.place === "extensionFolder", "the folder opens");
  assert.equal(await page.locator("#frame-0").getAttribute("aria-pressed"), "true");
  const chrome = async () => (await state()).browsers.find(({ id }) => id === "chrome");
  assert.ok((await chrome()).setupSeconds > 500, "the browser can be used for a while");

  await page.locator("#pick-firefox").click();
  assert.equal(await frames.count(), 4);
  await page.getByText("Firefox removes a temporary add-on").waitFor();
  await frames.nth(2).click();
  await look("2-browser-firefox");
  await page.locator("#pick-safari").click();
  await page.getByText("Eclipse has no extension for this browser").waitFor();
  assert.equal(await button("Skip for now").count(), 1);
});

test("the connection of a browser is noticed without a click", async () => {
  await page.locator("#pick-chrome").click();
  const answers = async (access) => { await backend.send({ extension: { browser: "chrome", incognito: access } }); await changed(); };
  await answers(false);
  await page.getByText("but not yet in Incognito windows").waitFor();
  assert.equal(await page.locator(".frames button").count(), 3, "only what is left");
  await page.locator("#frame-2").click();
  await look("2-browser-private");
  assert.notEqual(await mark("browser"), "Done");
  await answers(true);
  await page.getByText("Websites in Google Chrome are covered").waitFor();
  assert.equal(await mark("browser"), "Done");
  await look("2-browser-done");
  await button("Continue").click();
  await heading("Permissions");
});

test("permissions are explained, and the start at sign-in is offered", async () => {
  await page.getByText("needs no permission").waitFor();
  assert.equal(await mark("permissions"), "Optional");
  await look("3-permissions");
  await page.getByLabel("Launch on device sign-in").click();
  await until(async () => await mark("permissions") === "Done", "it is done");
  await button("Continue").click();
  await heading("Choose the AI model");
});

test("a model is proposed for this computer, downloaded, checked and tested", async () => {
  await eventually(async () => (await state()).models.every(({ fit }) => fit), "the hardware is known");
  // A virtual computer may be too small for the recommended one.
  const { models: offered } = await state();
  const best = offered.find(({ recommended, fit }) => recommended && fit !== "no") ?? offered.find(({ alternative }) => alternative);
  await page.getByText(`${best.correct} of 60 decisions were right`).waitFor();
  assert.equal((await state()).download, null, "nothing is downloaded by itself");
  await look("4-model");
  // A small model is never proposed, and its weakness is said.
  await page.locator("#change-model > summary").click();
  await page.locator("#model-qwen3\\.5-2b > summary").click();
  await page.getByText("it let 40 of 77 unrelated pages through").waitFor();
  await page.locator("#change-model > summary").click();

  await page.locator("#setup-download").click();
  await eventually(async () => (await state()).models.find(({ key }) => key === best.key).partialBytes === 1_500_000, "half is there");
  await look("4-model-downloading");
});

test("closing the window and restarting continue at the same place", async () => {
  await restart("--no-model");
  await backend.send({ browsers: ["chrome", "firefox", "safari"] });
  await start();
  await heading("Choose the AI model");
  assert.equal(await mark("browser"), "Done", "the extension is known");
  // Nothing continues by itself: the user decides about downloads.
  await button("Continue the download").waitFor();
  await backend.send({ ai: "broken" });
  await button("Continue the download").click();
  await until(() => models.release, "the rest is asked for");
  models.release();
  await eventually(async () => (await state()).modelTest?.state === "failed", "the test failed", 30000);
  await page.getByText("The model does not work yet").waitFor();
  await page.getByText("Simulated start failure").first().waitFor();
  await look("4-model-failed");
  assert.notEqual(await mark("model"), "Done", "a file alone is not enough");

  await backend.send({ ai: "well" });
  await button("Test again").click();
  await eventually(async () => (await state()).modelTest?.state === "passed", "the test passed", 30000);
  await page.getByText("The model works").waitFor();
  assert.equal(await mark("model"), "Done");
  await look("4-model-done");
  assert.equal((await state()).session, null);
});

test("the tutorial is practiced without changing anything", async () => {
  const before = await state();
  await button("Continue").click();
  await heading("Try it out");
  const goals = () => page.locator(".goals .next").innerText();
  const learned = async (lesson) => { await until(async () => { await changed(); return (await state()).setup.learned.includes(lesson); }, lesson); await page.getByText("Well done").waitFor(); };

  assert.match(await goals(), /arrow above the taskbar/);
  await look("5-tutorial-chatbar");
  await practice("#chevron").click();
  await practice("#input").waitFor();
  await practice("#collapse").click();
  await learned("chatbar");

  await button("Next lesson").click();
  await practice("#chevron").click();
  assert.equal(await practice("#input").evaluate((field) => field === document.activeElement), true);
  await page.locator("#use-example").click();
  await look("5-tutorial-task");
  await practice("#send").click();
  await practice(".desk-message").waitFor();
  await learned("task");
  await practice(".session-box").waitFor();

  await button("Next lesson").click();
  await practice("#tab-other").click();
  await page.locator("#practice-blocked").waitFor();
  await practice("#chevron").click();
  await practice("#light").click();
  await learned("status");
  await look("5-tutorial-status");

  await button("Next lesson").click();
  await practice("#chevron").click();
  await page.getByPlaceholder("Why do you need this page?").fill("I need it for a synthetic reason");
  await practice("#input").press("Enter");
  await learned("dispute");
  assert.equal(await page.locator("#practice-blocked").count(), 0);
  await look("5-tutorial-dispute");

  await button("Next lesson").click();
  await practice("#chevron").click();
  await practice("#light").click();
  await practice("#stop").click();
  await learned("end");
  assert.equal(await practice(".session-box").count(), 0);

  await button("Next lesson").click();
  await look("5-tutorial-schedule");
  await practice("#schedule-name").fill("Synthetic morning");
  await practice("#schedule-save").click();
  await learned("schedule");
  await page.getByText("Synthetic morning").waitFor();

  const now = await state();
  for (const part of ["tasks", "session", "gate", "schedules", "blocked", "overrides"]) assert.deepEqual(now[part], before[part], part);
  assert.equal(await mark("tutorial"), "Done");
  await button("Continue").click();
});

test("the end says what works, what is left, and offers to delete the setup file", async () => {
  await heading("You are all set");
  await page.getByText("Eclipse is ready.").waitFor();
  assert.match(await page.locator(".summary").innerText(), /Firefox[\s\S]*has no extension/);
  assert.equal(await page.locator("#delete-setup-file").count(), 0, "nothing is offered without a file");
  await button("Back").click();
  shell.setupFile = { name: "Eclipse_0.4.1_x64-setup.exe", folder: "C:\\Users\\Synthetic\\Downloads", bytes: 190_000_000 };
  await button("Continue").click();
  await page.getByText("“Eclipse_0.4.1_x64-setup.exe” in C:\\Users\\Synthetic\\Downloads (0.2 GB)").waitFor();
  await look("6-finish");
  assert.equal(called("delete_setup_file").length, 0, "only the user deletes it");
  shell.problem = "The file could not be deleted: it is in use.";
  await button("Delete this file").click();
  await page.getByText("it is in use").waitFor();
  assert.ok(shell.setupFile, "it is still offered");
  shell.problem = null;
  await button("Delete this file").click();
  await page.getByText("The setup file was deleted.").waitFor();
  await button("Begin using Eclipse").click();
  await until(() => called("begin_using").length === 1, "the chatbar is opened");
  await changed();
  assert.equal((await state()).setup.finished, true);
});

test("afterwards it opens only from the settings, and closing it ends everything in it", async () => {
  await restart("--no-model");
  await backend.send({ browsers: ["chrome"] });
  await start();
  await heading("General");
  assert.equal(await page.locator(".setup").count(), 0);
  assert.equal(await page.evaluate(() => performance.getEntriesByType("resource").some(({ name }) => name.includes("/setup-"))), false, "its file is not even loaded");
  await page.locator("#open-setup").click();
  await heading("Connect your browser");
  await page.locator("#step-tutorial").click();
  await heading("Try it out");
  await page.locator("#lesson-status").click();
  await practice("#tab-other").click();
  await button("Close").click();
  await heading("General");
  assert.equal((await state()).setup.finished, true);
  await page.waitForTimeout(300);
  assert.equal(await page.evaluate(() => document.getAnimations().length), 0, "no animation goes on");
  const ticks = await page.evaluate(async () => {
    let changes = 0;
    const watch = new MutationObserver(() => { changes += 1; });
    watch.observe(document, { subtree: true, childList: true, characterData: true });
    await new Promise((resolve) => setTimeout(resolve, 2300));
    return changes;
  });
  assert.equal(ticks, 0, "no clock goes on");
});

test("on a Mac it explains the permission and notices when it was given", async () => {
  shell.system = { platform: "macos", titleAccess: false };
  await start();
  await page.locator("#open-setup").click();
  await heading("Permissions");
  await page.getByText("Window titles cannot be read yet").waitFor();
  await page.getByText("recommended, but not necessary").waitFor();
  await look("3-permissions-mac");
  await button("Open System Settings").click();
  await until(() => called("open_place").at(-1).place === "permissionPage", "the system opens it");
  shell.system.titleAccess = true;
  await changed();
  await page.getByText("Allowed", { exact: true }).waitFor();
  assert.equal(await mark("permissions"), "Done");
  // Finder shows the folder, and it is dragged into the browser.
  await backend.send({ browsers: ["chrome", "edge"] });
  await changed();
  await page.locator("#step-browser").click();
  await page.locator("#pick-edge").click();
  await page.locator("#frame-3").click();
  await page.getByRole("img", { name: /^Drag the folder/ }).waitFor();
  await look("2-browser-mac");
  shell.system = WINDOWS;
  await changed();
});

test("every step fits a small window, in light and dark, and needs no motion", async () => {
  for (const appearance of ["light", "dark"]) {
    await backend.action("updateSettings", { patch: { appearance } });
    await page.setViewportSize({ width: 640, height: 480 });
    await page.emulateMedia({ reducedMotion: "reduce" });
    await changed();
    for (const step of ["welcome", "browser", "permissions", "model", "tutorial", "finish"]) {
      await page.locator(`#step-${step}`).click();
      await page.waitForFunction((id) => document.querySelector(`#step-${id}`).getAttribute("aria-current") === "step", step);
      const [stage, inside] = await page.locator(".stage").evaluate((part) => [part.clientWidth, part.scrollWidth]);
      assert.ok(inside <= stage, `${step} is ${inside} wide in ${stage}`);
      const foot = await page.locator(".foot").boundingBox();
      assert.ok(foot.y + foot.height <= 480, "the buttons stay visible");
      assert.equal(await page.evaluate(() => document.getAnimations().length), 0, `${step}: nothing moves`);
      await shot(page, `small-${appearance}-${step}`);
      if (appearance === "dark") {
        await page.setViewportSize(size);
        await shot(page, `dark-${step}`);
        await page.setViewportSize({ width: 640, height: 480 });
      }
    }
    // The steps can also be used with the keyboard alone.
    await page.locator("#step-browser").focus();
    await page.keyboard.press("Enter");
    await heading("Connect your browser");
  }
});

test("no errors or policy violations were reported", () => { assert.deepEqual(problems, []); });
