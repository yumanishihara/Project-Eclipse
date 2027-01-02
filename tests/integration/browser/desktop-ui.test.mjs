// The desktop windows in Chromium, connected to the real engine through the headless
// backend. The Tauri shell itself is not part of this test.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { build, startBackend, until } from "./harness.mjs";

const { chromium } = createRequire(import.meta.url)("playwright");
const dist = fileURLToPath(new URL("../../../apps/desktop/ui/dist/", import.meta.url));
const shots = process.env.ECLIPSE_SCREENSHOTS;
let directory;
let backend;
let browser;
let server;
/** The windows of the application by name. */
const windows = {};
const problems = [];
const calls = [];
let message = null;
let page = "";

// Stands for Hugging Face, with a file that is only a header. The second half waits.
let modelServer;
let release;
const modelFile = Buffer.concat(["GGUF", 3, 0n, 1n, "general.architecture", 8, "simulated"].flatMap((part, index) => {
  if (index === 0) return [Buffer.from(part)];
  const bytes = Buffer.alloc(typeof part === "number" ? 4 : 8);
  if (typeof part === "number") bytes.writeUInt32LE(part);
  else bytes.writeBigUInt64LE(typeof part === "bigint" ? part : BigInt(part.length));
  return typeof part === "string" ? [bytes, Buffer.from(part)] : [bytes];
}).concat(Buffer.alloc(3_000_000, 7)));

async function serveModel(request, response) {
  if (request.url.startsWith("/api/models/")) {
    const file = { rfilename: "Test-Q4_K_M.gguf", lfs: { size: modelFile.length, sha256: createHash("sha256").update(modelFile).digest("hex") } };
    return response.end(JSON.stringify({ sha: "a".repeat(40), tags: ["license:apache-2.0"], siblings: [file] }));
  }
  const from = Number(/bytes=(\d+)-/.exec(request.headers.range ?? "")?.[1] ?? 0);
  response.writeHead(from ? 206 : 200, { "Content-Length": modelFile.length - from, ...(from && { "Content-Range": `bytes ${from}-${modelFile.length - 1}/${modelFile.length}` }) });
  if (from === 0) {
    response.write(modelFile.subarray(0, 1_500_000));
    return;
  }
  await new Promise((resolve) => { release = resolve; });
  response.end(modelFile.subarray(from));
}

async function invoke(command, values) {
  calls.push({ command, ...values });
  if (command === "snapshot") return backend.snapshot();
  if (command === "dispatch") { await backend.send({ action: values.action }); return backend.snapshot(); }
  if (command === "dispute") return backend.send({ dispute: values });
  if (command === "autostart") return values.enabled ?? true;
  if (command === "choose_file") return values.kind === "application" ? "Chosen Tool.exe" : "";
  if (command === "message") return message;
  if (command === "show_message") { message = values.message; void emit("message-changed"); return null; }
  if (command === "open_settings") { page = values.page; return null; }
  if (command === "settings_page") return page;
  if (command === "updates") return { configured: false, phase: "idle", version: null, notes: null, received: 0, total: 0, message: null };
  if (command === "installed_apps") return [{ name: "Synthetic Game", program: "synthetic-game" }, { name: "Notes", program: "notes" }];
  if (command === "licenses") return "MIT License <b>synthetic</b>";
  return null;
}
const called = (command) => calls.filter((call) => call.command === command);

async function open(name, size, path = `${name}.html`) {
  const page = await browser.newPage({ viewport: size, deviceScaleFactor: shots ? 2 : 1 });
  page.setDefaultTimeout(5000);
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (line) => { if (line.type() === "error") problems.push(line.text()); });
  await page.exposeFunction("eclipseInvoke", async (command, values) => {
    try { return { value: await invoke(command, values) }; } catch (error) { return { error: JSON.parse(error.message) }; }
  });
  await page.addInitScript(() => {
    const callbacks = new Map();
    const listeners = [];
    let running = 0;
    // Also waits until the answers were drawn.
    globalThis.emitted = async (event) => {
      for (const listener of listeners) if (listener.event === event) callbacks.get(listener.handler)({ event, payload: null });
      do await new Promise((resolve) => setTimeout(resolve, 5)); while (running);
    };
    globalThis.__TAURI_INTERNALS__ = {
      transformCallback(callback) { callbacks.set(callbacks.size + 1, callback); return callbacks.size; },
      async invoke(command, values) {
        if (command === "plugin:event|listen") return listeners.push(values);
        if (command.startsWith("plugin:event")) return 1;
        running += 1;
        const result = await globalThis.eclipseInvoke(command, values ?? {}).finally(() => { running -= 1; });
        if (result.error) throw result.error;
        return result.value;
      }
    };
  });
  await page.goto(`http://127.0.0.1:${server.address().port}/${path}`);
  windows[name] = page;
  return page;
}
const emit = (event) => Promise.all(Object.values(windows).map((page) => page.evaluate((name) => emitted(name), event)));
const changed = () => emit("state-changed");
const started = async () => { await until(async () => (await backend.snapshot()).session, "the task was checked"); await changed(); };
const shot = (page, name) => shots && page.screenshot({ path: join(shots, `${name}.png`), omitBackground: true });
/** The state changes without an event in this test, because there is no shell that sends one. */
const eventually = (check, label, timeout) => until(async () => { await changed(); return check(); }, label, timeout);
const state = () => backend.snapshot();

before(async () => {
  build();
  directory = mkdtempSync(join(tmpdir(), "eclipse-ui-"));
  modelServer = createServer(serveModel).listen(0, "127.0.0.1");
  await until(() => modelServer.address(), "the server for models");
  process.env.ECLIPSE_TEST_MODEL_SOURCE = `http://127.0.0.1:${modelServer.address().port}`;
  backend = await startBackend(directory);
  const csp = JSON.parse(readFileSync(new URL("../../../apps/desktop/src-tauri/tauri.conf.json", import.meta.url), "utf8")).app.security.csp;
  server = createServer((request, response) => {
    const path = new URL(request.url, "http://x").pathname;
    const type = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml" }[extname(path)];
    if (!type) return response.writeHead(404).end();
    response.writeHead(200, { "Content-Type": type, "Content-Security-Policy": csp });
    response.end(readFileSync(join(dist, path)));
  }).listen(0, "127.0.0.1");
  browser = await chromium.launch();
});
after(async () => {
  modelServer?.closeAllConnections();
  modelServer?.close();
  await browser?.close();
  server?.close();
  await backend?.close();
  if (directory) rmSync(directory, { recursive: true, force: true });
});

let bar;
let settings;
const field = () => bar.locator("#input");
const send = () => bar.locator("#send");

test("the first start explains everything and asks once", async () => {
  bar = await open("bar", { width: 760, height: 640 });
  settings = await open("settings", { width: 960, height: 720 });
  await settings.getByText("What you agree to").waitFor();
  await settings.getByText("is never saved").waitFor();
  assert.equal(await bar.locator("button").count(), 0, "there is no chatbar before");
  await shot(settings, "first-start");
  await settings.getByRole("button", { name: "Agree and continue" }).click();
  await settings.getByRole("heading", { name: "General", level: 1 }).waitFor();
  const { onboarded, settings: values } = await state();
  assert.deepEqual([onboarded, values.pageReadingConsent, values.applicationMonitoring, values.windowTitles], [true, true, true, true]);
});

test("the chevron opens the chatbar, which fits its window", async () => {
  await changed();
  await shot(bar, "chevron");
  // The space under it is part of the distance to the taskbar.
  const below = (part) => bar.evaluate((selector) => document.querySelector("#app").getBoundingClientRect().bottom - document.querySelector(selector).getBoundingClientRect().bottom, part);
  assert.equal(await below("#chevron"), 2);
  await bar.getByRole("button", { name: "Open Eclipse" }).click();
  await field().waitFor();
  assert.equal(await field().evaluate((item) => item === document.activeElement), true);
  await until(() => called("resize_bar").at(-1).width === 720, "the window has the size of the chatbar");
  await shot(bar, "chatbar");
  assert.equal(await below(".chatbar"), 6, "the chatbar stays where it was");
  await bar.getByRole("button", { name: "Close the chatbar" }).click();
  await bar.getByRole("button", { name: "Open Eclipse" }).waitFor();
  assert.ok(called("resize_bar").at(-1).width < 80);
  await emit("open-bar");
  await field().waitFor();
  await bar.keyboard.press("Escape");
  assert.equal(await field().count(), 0);
  await bar.getByRole("button", { name: "Open Eclipse" }).click();
});

test("a task is checked, can be cancelled, and is accepted or rejected", async () => {
  const message = await open("message", { width: 260, height: 300 });
  await backend.send({ taskDelay: 60_000 });
  await field().fill("Write the <b>synthetic</b> report");
  await field().press("Enter");
  await message.getByText("Loading…").waitFor();
  await eventually(async () => await send().getAttribute("aria-label") === "Cancel", "the button cancels");
  assert.equal(await field().isDisabled(), true);
  await shot(bar, "checking");
  await shot(message, "message-loading");
  await send().click();
  await eventually(async () => await send().getAttribute("aria-label") === "Send", "cancelled");
  assert.equal(await field().inputValue(), "Write the <b>synthetic</b> report");
  assert.equal(await message.locator("button").count(), 0);
  assert.equal((await state()).session, null);

  await backend.send({ taskDelay: 0 });
  await field().fill("Have fun with friends");
  await send().click();
  await eventually(() => message.getByText("Rejected!").isVisible(), "rejected", 20000);
  await shot(message, "message-rejected");
  await shot(bar, "rejected");
  assert.equal(await field().inputValue(), "Have fun with friends", "the text stays to change it");
  await bar.locator("#rejection").waitFor();
  await field().press("End");
  await field().type("!");
  await until(async () => await message.locator("button").count() === 0, "typing dismisses it");
  assert.equal(await bar.locator("#rejection").count(), 0);

  await field().fill("Write the <b>synthetic</b> report");
  await bar.getByLabel("Duration in minutes").fill("25");
  await send().click();
  await eventually(() => message.getByText("Accepted!").isVisible(), "accepted", 20000);
  await shot(message, "message-accepted");
  const { session, tasks } = await state();
  assert.equal(Math.round((session.endsAt - session.startedAt) / 60000), 25);
  assert.equal(tasks.at(-1).title, "Write the <b>synthetic</b> report");
  await bar.getByRole("button", { name: "Open Eclipse" }).waitFor();
  await until(async () => await message.locator("button").count() === 0, "gone after a second");
});

test("a refused request to quit is explained", async () => {
  const box = await open("message", { width: 260, height: 300 });
  message = { kind: "quit", text: "Eclipse can be quit when the focus session is over." };
  await emit("message-changed");
  await box.getByRole("alert").getByText("Session active").waitFor();
  await shot(box, "message-quit");
  await box.getByRole("alert").click();
  await until(() => message === null, "dismissed");
  await emit("message-changed"); // The one of the click is through then too.
  await box.close();
  delete windows.message;
});

test("a rejected task can be used anyway", async () => {
  await backend.action("stopSession");
  await changed();
  await bar.getByRole("button", { name: "Open Eclipse" }).click();
  await field().fill("unclear stuff");
  await send().click();
  await eventually(() => bar.locator("#keep").isVisible(), "rejected");
  await bar.locator("#keep").click();
  await started();
  assert.equal((await state()).tasks.find(({ active }) => active).check, "confirmed");
  // The chatbar closes by itself after a task was accepted.
  await bar.getByRole("button", { name: "Open Eclipse" }).click();
  await bar.locator("#light").waitFor();
});

test("the indicator shows the task and the time", async () => {
  const session = await open("session", { width: 700, height: 90 });
  await session.getByRole("timer").waitFor();
  assert.match(await session.getByRole("timer").textContent(), /^(1:00:00|59:\d\d)$/);
  await session.getByText("unclear stuff").waitFor();
  assert.equal(await session.locator("#expand").count(), 0, "a short name needs no arrow");
  await backend.action("declareTask", { title: "Write a long essay about the history of volcanoes", minutes: null });
  await eventually(() => session.getByText("Write a long essay…").isVisible(), "the new task is used");
  await shot(session, "session-short");
  // Only dragging moves it, and the button is not part of that.
  assert.equal(called("drag_session").length, 0);
  await session.getByText("Task:").hover();
  await session.mouse.down();
  await session.mouse.move(60, 30);
  await until(() => called("drag_session").length > 1, "it is dragged");
  await session.mouse.up();
  assert.deepEqual(called("drag_session").slice(0, 2).map(({ grab }) => grab?.every((edge) => edge > 0) ?? grab), [true, null]);
  const steps = called("drag_session").length;
  await session.mouse.move(80, 35);
  await changed();
  const { width } = called("resize_session").at(-1);
  await session.getByRole("button", { name: "Show the whole task" }).click();
  await session.getByText("history of volcanoes").waitFor();
  assert.equal(called("drag_session").length, steps);
  await until(() => called("resize_session").at(-1).width > width, "the window grows");
  await shot(session, "session-long");
  await session.getByRole("button", { name: "Show the short name" }).click();
  // The last ten seconds are red.
  await session.evaluate(() => { const now = Date.now(); Date.now = () => now + 3_600_000 - 2000; });
  await until(() => session.locator(".timer.last").count(), "the end is near", 15000).catch(async () => {
    await session.evaluate(() => { const now = Date.now(); Date.now = () => now + 5_000; });
    await session.locator(".timer.last").waitFor();
  });
  await session.close();
  delete windows.session;
});

test("the panel shows the state and ends the session", async () => {
  await bar.locator("#light").click();
  const panel = bar.locator(".panel");
  await panel.getByText("No browser connected").waitFor();
  await eventually(() => panel.getByText("AI model is ready").isVisible(), "the model is loaded");
  await shot(bar, "panel");
  const quit = bar.locator("#quit");
  assert.deepEqual([await quit.isDisabled(), await quit.textContent()], [true, "Quit Eclipse (after the focus session)"]);
  const before = (await state()).session.endsAt;
  await bar.locator("#extend").click();
  await until(async () => (await state()).session.endsAt === before + 15 * 60000, "extended");
  await bar.locator("#stop").click();
  await until(async () => (await state()).session === null, "ended");
  await changed();
  await eventually(() => quit.isEnabled(), "quitting works again");
  assert.equal(await quit.textContent(), "Quit Eclipse");
  await quit.click();
  await until(() => calls.some(({ command }) => command === "quit"), "the request to quit");
  await bar.locator("#light").click();
  assert.equal(await panel.count(), 0);
});

test("typing is kept when the state changes, and earlier tasks are suggested", async () => {
  await field().fill("half a sen");
  await backend.action("addTask", { title: "Prepare the talk" });
  await changed();
  assert.equal(await field().inputValue(), "half a sen");
  assert.equal(await field().evaluate((item) => item === document.activeElement), true);
  const group = bar.getByRole("group", { name: "Earlier tasks" });
  for (const [typed, found] of [["prepa", 1], ["TAL", 1], ["xyz", 0], ["", 0]]) {
    await field().fill(typed);
    assert.equal(await group.getByRole("button").count(), found, typed);
  }
  await field().fill("the t");
  await shot(bar, "suggestion");
  await field().press("ArrowUp");
  await bar.keyboard.press("Enter");
  assert.equal(await field().inputValue(), "Prepare the talk");
  await field().fill("");
});

test("something blocked changes the chatbar to an explanation", async () => {
  await backend.action("updateSettings", { patch: { blockNeutral: true } });
  await backend.action("startSession", { minutes: 30 });
  await started();
  await until(async () => { await backend.send({ window: { program: "bad-tool.exe" } }); return (await state()).blocked[0]; }, "the application was judged", 20000);
  await changed();
  await emit("open-bar"); // The engine asks the shell for it.
  assert.equal(await bar.getByLabel("Task or dispute").inputValue(), "dispute");
  await bar.locator("#address").getByText(/Application: .*tool/i).waitFor();
  assert.equal(await bar.getByLabel("Duration in minutes").isVisible(), false);
  await shot(bar, "dispute");
  await bar.getByLabel("Why do you need this application?").fill("I want it");
  await send().click();
  await until(() => message?.kind === "rejected", "rejected");
  assert.equal(await field().inputValue(), "I want it");
  await field().fill("because it is a source");
  await send().click();
  await until(() => message?.kind === "accepted", "accepted");
  await until(async () => (await state()).overrides.length === 1, "allowed");
  await changed();
  assert.equal(await bar.getByLabel("Task or dispute").inputValue().catch(() => "task"), "task");
  await settings.getByRole("button", { name: "Blocking", exact: true }).click();
  await settings.getByRole("button", { name: "Keep for this task" }).click();
  await until(async () => (await state()).tasks.some(({ exceptions }) => exceptions.length), "kept");
});

test("an application on the blocklist is explained", async () => {
  await backend.action("addSite", { list: "blockedApps", pattern: "game.exe", always: false });
  await until(async () => { await backend.send({ window: { program: "game.exe" } }); return (await state()).restriction; }, "minimized");
  await emit("open-bar");
  await bar.locator("#restriction").waitFor();
  await shot(bar, "restriction");
  await bar.locator("#restriction").getByRole("button", { name: "Dismiss" }).click();
  await until(async () => (await state()).restriction === null, "dismissed");
  await assert.rejects(backend.action("removeSite", { list: "blockedApps", pattern: "game.exe" }), /session/, "not during a session");
});

test("a session without working AI says so and offers another attempt", async () => {
  await eventually(async () => (await state()).ai.phase === "ready", "the model is ready", 20000);
  await backend.send({ ai: "crash" });
  await eventually(async () => (await state()).ai.phase === "failed", "noticed", 20000);
  await changed();
  assert.equal(await bar.locator("#light").getAttribute("data-tone"), "bad");
  await bar.locator("#problem").click();
  await shot(bar, "problem");
  await bar.getByRole("button", { name: "Open Local AI" }).click();
  await until(() => page === "ai", "the right page opens");
  await bar.locator("#retry").click();
  await eventually(async () => (await state()).ai.phase === "ready", "it works again", 20000);
  await backend.action("stopSession");
  await backend.action("removeSite", { list: "blockedApps", pattern: "game" });
  await changed();
  await bar.locator("#light").click();
});

test("settings open at the page that helps", async () => {
  await emit("settings-page");
  await settings.getByRole("heading", { name: "Local AI", level: 1 }).waitFor();
  await settings.getByRole("button", { name: "General", exact: true }).click();
  await settings.getByText("Version 0.").waitFor();
  await settings.getByText("This build has no source for updates").waitFor();
  await settings.locator("#licenses summary").click();
  await settings.getByText("MIT License <b>synthetic</b>").waitFor();
  await settings.locator("#licenses summary").click();
  await settings.locator("#privacy summary").click();
  await settings.getByText("is never saved").waitFor();
  await settings.locator("#privacy summary").click();
  const display = settings.getByLabel("While a page/app is checked");
  assert.equal(await display.inputValue(), "none");
  for (const value of ["indicator", "none"]) {
    await display.selectOption(value);
    await until(async () => (await state()).settings.assessingDisplay === value, "saved");
  }
  for (const appearance of ["dark", "light"]) {
    await settings.getByLabel("Appearance").selectOption(appearance);
    await until(async () => (await state()).settings.appearance === appearance, "saved");
    await changed();
    assert.equal(await bar.evaluate(() => document.documentElement.dataset.theme), appearance);
    await shot(settings, `general-${appearance}`);
    await shot(bar, `chatbar-${appearance}`);
  }
});

test("every page renders without a horizontal scroll bar, also in a small window", async () => {
  await settings.setViewportSize({ width: 640, height: 480 });
  const names = ["General", "Focus Sessions", "Blocklist", "Blocking", "Connection", "Local AI", "Advanced"];
  assert.deepEqual(await settings.locator("nav button").allTextContents(), names);
  for (const name of names) {
    await settings.getByRole("button", { name, exact: true }).click();
    await settings.getByRole("heading", { name, level: 1 }).waitFor();
    assert.equal(await settings.evaluate(() => document.querySelector("main").scrollWidth > document.querySelector("main").clientWidth), false, name);
  }
  await settings.setViewportSize({ width: 960, height: 720 });
});

test("the chatbar can stay open", async () => {
  await settings.getByRole("button", { name: "General", exact: true }).click();
  const choice = settings.getByRole("switch", { name: "Always show the chatbar" });
  await choice.check();
  await until(async () => (await state()).settings.alwaysShowChatbar, "saved");
  await changed();
  await field().waitFor();
  assert.equal(await bar.getByRole("button", { name: "Close the chatbar" }).isVisible(), false);
  await bar.keyboard.press("Escape");
  assert.equal(await field().isVisible(), true);
  await choice.uncheck();
  await until(async () => !(await state()).settings.alwaysShowChatbar, "saved");
  await changed();
});

test("blocked websites are normalized, kept and validated, and can be blocked always", async () => {
  await settings.getByRole("button", { name: "Blocklist" }).click();
  const entry = settings.getByLabel("Add a website");
  await entry.fill("https://www.News-Example.com/");
  await entry.press("Enter");
  await settings.getByText("news-example.com", { exact: true }).waitFor();
  assert.equal(await entry.inputValue(), "");
  await entry.fill("not a site");
  await entry.press("Enter");
  await settings.locator(".toast.bad").waitFor();
  assert.equal(await entry.inputValue(), "not a site");
  await entry.fill("");
  await settings.getByLabel("When news-example.com is blocked").selectOption("always");
  await until(async () => (await state()).settings.alwaysSites.includes("news-example.com"), "always");
  await settings.getByRole("button", { name: "Remove news-example.com" }).click();
  await until(async () => !(await state()).settings.strictList.includes("news-example.com"), "removed");
});

test("applications are chosen from a list, as a file or by name", async () => {
  await settings.locator("#installed-apps summary").click();
  await settings.getByLabel("Search installed applications").fill("game");
  assert.equal(await settings.getByRole("button", { name: "Notes", exact: true }).count(), 0);
  await settings.getByRole("button", { name: "Synthetic Game" }).click();
  await settings.getByRole("button", { name: "Remove synthetic-game" }).waitFor();
  await settings.getByRole("button", { name: "Choose a file" }).click();
  await settings.getByRole("button", { name: "Remove chosen tool" }).waitFor();
  await shot(settings, "blocklist");
  for (const name of ["synthetic-game", "chosen tool"]) await settings.getByRole("button", { name: `Remove ${name}` }).click();
  await until(async () => { const { strictApps } = (await state()).settings; if (strictApps.length) throw new Error(strictApps.join()); return true; }, "removed");
});

test("limits are created, changed and removed, and say when they do not work", async () => {
  await settings.getByLabel("Website or application").fill("https://www.News-Example.com/");
  await settings.getByLabel("Minutes a day", { exact: true }).fill("20");
  await settings.getByRole("button", { name: "Add limit" }).click();
  await settings.getByText("0 min of 20 min used today").waitFor();
  await settings.getByText("no browser is connected").waitFor();
  const minutes = settings.getByLabel("Minutes a day for news-example.com");
  await minutes.fill("45");
  await minutes.press("Enter");
  await until(async () => (await state()).limits[0].minutesPerDay === 45, "changed");
  await settings.getByRole("button", { name: "Remove limit for news-example.com" }).click();
  await until(async () => (await state()).limits.length === 0, "removed");
});

test("a schedule is created, edited, switched off and deleted", async () => {
  await settings.getByRole("button", { name: "Focus Sessions" }).click();
  await settings.getByLabel("Name").fill("Mornings");
  await settings.getByLabel("Fri").uncheck();
  await settings.getByLabel("Start").fill("08:30");
  await settings.getByRole("button", { name: "Add focus session" }).click();
  await settings.getByText("Mon, Tue, Wed, Thu, 08:30 to 12:00").waitFor();
  // The list and the form are drawn again a moment after the click.
  const name = (value) => until(async () => await settings.getByLabel("Name").inputValue() === value, `the name is "${value}"`);
  await name("");
  assert.equal(await settings.getByLabel("Fri").isChecked(), true);
  await settings.getByRole("button", { name: "Edit Mornings" }).click();
  await name("Mornings");
  // Another field has the focus while the window is drawn again.
  await settings.getByLabel("Name").fill("Early");
  await settings.getByLabel("Start").focus();
  const old = await settings.getByLabel("Name").elementHandle();
  await backend.action("addSite", { list: "strict", pattern: "drawn-again.com" });
  await changed();
  await until(() => old.evaluate((item) => !item.isConnected), "drawn again");
  await backend.action("removeSite", { list: "strict", pattern: "drawn-again.com" });
  assert.equal(await settings.getByLabel("Name").inputValue(), "Early");
  await settings.getByRole("button", { name: "Save changes" }).click();
  await settings.getByText("Early").waitFor();
  await shot(settings, "focus-sessions");
  await settings.getByRole("switch", { name: "Early" }).uncheck();
  await until(async () => (await state()).schedules[0].enabled === false, "disabled");
  await settings.getByRole("button", { name: "Delete Early" }).click();
  await until(async () => (await state()).schedules.length === 0, "deleted");
});

test("a schedule can bring its task along, which the chatbar then shows and keeps", async () => {
  await settings.getByRole("button", { name: "Focus Sessions" }).click();
  const assign = settings.getByLabel("Assign a specific task");
  const task = settings.getByLabel("Task", { exact: true });
  assert.equal(await assign.isChecked(), false);
  assert.equal(await task.isVisible(), false);
  await settings.getByLabel("Name").fill("Planned");
  await assign.check();
  await settings.getByRole("button", { name: "Add focus session" }).click();
  assert.equal((await state()).schedules.length, 0, "a description is needed");
  await task.fill("   ");
  await settings.getByRole("button", { name: "Add focus session" }).click();
  await settings.locator(".toast.bad").getByText("Describe the task").waitFor();
  assert.equal(await task.isVisible(), true, "the form stays as it was");
  await task.fill("Write the synthetic report");
  // Another change draws the page again.
  const old = await task.elementHandle();
  await settings.getByLabel("Start").fill("08:30");
  await backend.action("addSite", { list: "strict", pattern: "drawn-again.com" });
  await changed();
  await until(() => old.evaluate((item) => !item.isConnected), "drawn again");
  await backend.action("removeSite", { list: "strict", pattern: "drawn-again.com" });
  assert.equal(await task.inputValue(), "Write the synthetic report");
  assert.equal(await task.isVisible(), true);
  await shot(settings, "assign-task");
  // Not now, whatever the time of the test is.
  const today = (new Date().getDay() + 6) % 7;
  for (const day of [today, (today + 6) % 7]) await settings.locator(`#day-${day}`).uncheck();
  await settings.locator(`#day-${(today + 3) % 7}`).check();
  await settings.getByRole("button", { name: "Add focus session" }).click();
  await settings.getByText("Task: Write the synthetic report").waitFor();
  await until(async () => !await assign.isChecked() && !await task.isVisible(), "the form is empty again");
  // Changed, removed and assigned again before it begins.
  const edit = async (change) => {
    await settings.getByRole("button", { name: "Edit Planned" }).click();
    await until(async () => await settings.getByLabel("Name").inputValue() === "Planned", "the form is filled");
    await change();
    await settings.getByRole("button", { name: "Save changes" }).click();
  };
  await edit(async () => { assert.equal(await task.inputValue(), "Write the synthetic report"); await task.fill("Prepare the slides"); });
  await until(async () => (await state()).schedules[0].task === "Prepare the slides", "changed");
  await edit(() => assign.uncheck());
  await until(async () => (await state()).schedules[0].task === null, "removed");

  await field().fill("half a sen");
  const schedule = { ...(await state()).schedules[0], days: [0, 1, 2, 3, 4, 5, 6], startMinute: 1, endMinute: 1439, task: "Prepare the slides for the synthetic talk" };
  await backend.action("saveSchedule", { schedule });
  await started();
  const shown = bar.getByLabel("Assigned task");
  await until(async () => await shown.inputValue() === schedule.task, "the chatbar shows the task");
  assert.equal(await shown.isEditable(), false);
  assert.equal(await send().isDisabled(), true);
  await shot(bar, "assigned-task");
  await bar.locator("#light").click();
  await bar.getByRole("button", { name: "End this session" }).waitFor();
  assert.equal(await bar.getByRole("button", { name: "Finish task" }).count(), 0);
  await bar.locator("#light").click();
  // An explanation is still possible and does not touch the task.
  await bar.getByLabel("Task or dispute").selectOption("dispute");
  assert.equal(await field().inputValue(), "");
  await bar.getByLabel("Task or dispute").selectOption("task");
  assert.equal(await shown.inputValue(), schedule.task);
  await backend.action("stopSession");
  await changed();
  await until(async () => await bar.getByLabel("Describe the task").inputValue() === "half a sen", "what was typed is back");
  assert.equal(await field().isEditable(), true);
  await field().fill("");
  await backend.action("removeSchedule", { id: (await state()).schedules[0].id });
  await changed();
});

test("a schedule without a task covers the screen and can always be skipped", async () => {
  const shade = await open("shade", { width: 1280, height: 720 }, "shade.html?first");
  await backend.action("saveSchedule", { schedule: { id: "", name: "Now", days: [0, 1, 2, 3, 4, 5, 6], startMinute: 1, endMinute: 1439, enabled: true } });
  await eventually(async () => (await state()).gate?.covered, "covered");
  await shade.getByText("What are you working on?").waitFor();
  await field().waitFor();
  assert.equal(await bar.getByRole("button", { name: "Close the chatbar" }).isVisible(), false);
  assert.equal(await bar.getByLabel("Duration in minutes").isVisible(), false, "the schedule decides about the time");
  await shot(shade, "shade");
  await field().type("Pre");
  await field().fill("Prepare the talk");
  await send().click();
  await started();
  await settings.getByText("Active now, so it cannot be changed.").waitFor();
  assert.equal(await settings.getByRole("button", { name: "Delete Now" }).isDisabled(), true);
  await settings.getByText("A focus session is running.").waitFor();
  await backend.action("stopSession");
  await changed();
  await backend.action("removeSchedule", { id: (await state()).schedules[0].id });
  await shade.close();
  delete windows.shade;
  await emit("open-bar");
});

test("settings are saved and wrong numbers are refused", async () => {
  await settings.getByRole("button", { name: "Blocking", exact: true }).click();
  await changed();
  const limit = settings.getByLabel("Longest check in seconds");
  await limit.fill("30");
  await limit.press("Enter");
  await until(async () => (await state()).settings.assessmentTimeoutSeconds === 30, "saved");
  await limit.fill("9999");
  await limit.press("Tab");
  await settings.locator(".toast.bad").waitFor();
  assert.equal(await limit.inputValue(), "30");
  await settings.getByRole("switch", { name: "Strict block" }).uncheck();
  await until(async () => !(await state()).settings.blockNeutral, "saved");
  await settings.getByRole("button", { name: "Advanced", exact: true }).click();
  await settings.getByLabel("CPU threads").fill("4");
  await settings.getByLabel("CPU threads").press("Enter");
  await until(async () => (await state()).settings.model.threads === 4, "saved");
  await settings.getByLabel("CPU threads").fill("");
  await settings.getByLabel("CPU threads").press("Enter");
  await until(async () => (await state()).settings.model.threads === null, "automatic again");
  await settings.getByLabel("Context size in tokens").fill("4096");
  await settings.getByLabel("Context size in tokens").press("Enter");
  await until(async () => (await state()).settings.model.contextTokens === 4096, "saved");
  await shot(settings, "advanced");
  const reset = settings.locator("#reset-advanced");
  await reset.click();
  assert.equal((await state()).settings.model.contextTokens, 4096, "the first click only asks");
  await reset.click();
  await until(async () => (await state()).settings.model.contextTokens === 2048, "reset");
});

test("a setting that is being typed while the window is drawn again is saved", async () => {
  await settings.getByRole("button", { name: "Blocking", exact: true }).click();
  const entry = settings.getByLabel("Longest check in seconds");
  for (const [value, key] of [["41", "Tab"], ["42", "Enter"]]) {
    await entry.fill(value);
    const old = await entry.elementHandle();
    await backend.action("addSite", { list: "strict", pattern: `drawn-${value}.com` });
    await changed();
    await until(() => old.evaluate((item) => !item.isConnected), "drawn again");
    assert.equal(await entry.inputValue(), value);
    assert.notEqual((await state()).settings.assessmentTimeoutSeconds, Number(value), "not before it is finished");
    await entry.press(key);
    await until(async () => (await state()).settings.assessmentTimeoutSeconds === Number(value), `${value} is saved`);
    await backend.action("removeSite", { list: "strict", pattern: `drawn-${value}.com` });
  }
  // Without typing, the field shows the present value.
  await entry.focus();
  await backend.action("updateSettings", { patch: { assessmentTimeoutSeconds: 30 } });
  await changed();
  await until(async () => await entry.inputValue() === "30", "the new value is shown");
  // A number that is selected stays selected, so that typing replaces it.
  await entry.selectText();
  const selected = await entry.elementHandle();
  await backend.action("addSite", { list: "strict", pattern: "drawn-selected.com" });
  await changed();
  await until(() => selected.evaluate((item) => !item.isConnected), "drawn again");
  await settings.keyboard.type("45");
  assert.equal(await entry.inputValue(), "45");
  await backend.action("removeSite", { list: "strict", pattern: "drawn-selected.com" });
  await entry.fill("30");
  await entry.press("Tab");
  await until(async () => (await state()).settings.assessmentTimeoutSeconds === 30, "saved");
});

test("saved decisions and tasks are listed, renamed and deleted", async () => {
  await settings.getByText("Always allowed for").waitFor();
  const task = (await state()).tasks.find(({ exceptions }) => exceptions.length);
  await settings.locator(`[id="task-${task.id}"] summary`).click();
  const summary = settings.locator(`[id="summary-${task.id}"]`);
  await summary.fill("Photosynthesis experiment");
  await summary.press("Tab");
  await until(async () => (await state()).tasks.find(({ id }) => id === task.id).summary === "Photosynthesis experiment", "the short name is saved");
  await shot(settings, "blocking");
  await field().fill("photosyntesis");
  await changed();
  await bar.getByRole("button", { name: task.title, exact: true }).waitFor();
  await field().fill("");
  for (const id of ["delete-decisions", "delete-tasks"]) {
    await settings.locator(`#${id}`).click();
    await changed(); // The question stays when the page is drawn again.
    await settings.locator(`#${id}`).getByText("Click again to confirm").waitFor();
    await settings.locator(`#${id}`).click();
  }
  await until(async () => (await state()).tasks.length === 0 && (await state()).overrides.length === 0, "deleted");
});

test("browsers are listed with their state and their setup", async () => {
  await backend.send({ browsers: ["chrome", "firefox", "safari"] });
  await changed();
  await settings.getByRole("button", { name: "Connection" }).click();
  await settings.getByRole("heading", { name: "Google Chrome" }).waitFor();
  await settings.getByText("Not supported").waitFor();
  await settings.locator("#steps-firefox summary").click();
  await settings.getByText("has to be signed by Mozilla").waitFor();
  await settings.locator("#set-up-firefox").click();
  await settings.getByText("Open for 10 min").waitFor();
  await until(() => called("open_place").at(-1).place === "firefoxFolder", "the folder opens");
  await shot(settings, "connection");
});

test("a minimized browser leads to its setup", async () => {
  // Kept in front longer than the period of grace.
  await until(async () => { await backend.send({ window: { program: "msedge.exe" } }); return (await state()).restriction?.browser === "edge"; }, "Edge is minimized", 30000);
  await emit("open-bar");
  await bar.locator("#restriction").getByText("Microsoft Edge").waitFor();
  await bar.locator("#set-up-browser").click();
  await until(() => page === "connection", "the page opens");
});

test("a model is downloaded, interrupted, continued and used", async () => {
  await settings.getByRole("button", { name: "Local AI" }).click();
  const list = settings.locator("#change-model");
  if (!(await list.evaluate((item) => item.open))) await list.locator("> summary").click();
  await until(async () => { await changed(); return (await state()).models[0].fit; }, "the hardware was checked");
  await changed();
  await settings.getByText("Recommended").first().waitFor();
  await settings.locator("#download-qwen3\\.5-4b").click();
  await until(async () => (await state()).models[0].partialBytes === 1_500_000, "half of it is there");
  await until(async () => (await state()).download?.phase === "downloading", "progress is shown");
  await changed();
  assert.equal(await settings.locator("#download-qwen3\\.5-9b").isDisabled(), true);
  await settings.getByText(/^Downloading: 0.0 GB of 0.0 GB/).waitFor();
  await shot(settings, "local-ai");
  await settings.locator("#stop-qwen3\\.5-4b").click();
  await until(async () => (await state()).download === null, "stopped");
  await changed();
  await settings.getByRole("button", { name: "Continue", exact: true }).click();
  await until(() => release, "the rest is asked for");
  release();
  await until(async () => (await state()).models[0].selected, "it is complete and in use");
  await changed();
  await settings.locator("#change-model").getByText("In use").last().waitFor();
  assert.match((await state()).settings.model.modelPath, /Test-Q4_K_M\.gguf$/);
  assert.equal((await state()).models.filter((model) => model.installed).length, 1);
});

test("no errors or policy violations were reported", () => { assert.deepEqual(problems, []); });
