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
let main;
let settings;
const problems = [];
const calls = [];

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
  calls.push(command);
  if (command === "snapshot") return backend.snapshot();
  if (command === "dispatch") { await backend.send({ action: values.action }); return backend.snapshot(); }
  if (command === "dispute") return backend.send({ dispute: values });
  if (command === "autostart") return values.enabled ?? false;
  if (command === "choose_file") return true;
  return null;
}

async function open(path, size) {
  const page = await browser.newPage({ viewport: size, deviceScaleFactor: shots ? 2 : 1 });
  page.setDefaultTimeout(5000);
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (line) => { if (line.type() === "error") problems.push(line.text()); });
  await page.exposeFunction("eclipseInvoke", async (command, values) => {
    try { return { value: await invoke(command, values) }; } catch (error) { return { error: JSON.parse(error.message) }; }
  });
  await page.addInitScript(() => {
    const callbacks = new Map();
    let running = 0;
    // Also waits until the answers were drawn.
    globalThis.stateChanged = async () => {
      for (const callback of callbacks.values()) callback({ event: "state-changed", payload: null });
      do await new Promise((resolve) => setTimeout(resolve, 5)); while (running);
    };
    globalThis.__TAURI_INTERNALS__ = {
      transformCallback(callback) { callbacks.set(callbacks.size + 1, callback); return callbacks.size; },
      async invoke(command, values) {
        if (command.startsWith("plugin:event")) return 1;
        running += 1;
        const result = await globalThis.eclipseInvoke(command, values ?? {}).finally(() => { running -= 1; });
        if (result.error) throw result.error;
        return result.value;
      }
    };
  });
  await page.goto(`http://127.0.0.1:${server.address().port}/${path}`);
  return page;
}
const changed = () => Promise.all([main, settings].filter(Boolean).map((page) => page.evaluate(() => stateChanged())));
const started = async () => { await until(async () => (await backend.snapshot()).session, "the task was checked"); await changed(); };
const shot = (page, name) => shots && page.screenshot({ path: join(shots, `${name}.png`) });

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
  main = await open("index.html", { width: 420, height: 660 });
});
after(async () => {
  modelServer?.closeAllConnections();
  modelServer?.close();
  await browser?.close();
  server?.close();
  await backend?.close();
  if (directory) rmSync(directory, { recursive: true, force: true });
});

test("the first start asks for permission to read pages", async () => {
  await main.getByText("May Eclipse read pages").waitFor();
  await shot(main, "onboarding");
  await main.getByRole("button", { name: "Allow page checks" }).click();
  await main.getByText("What are you working on? Tell me").waitFor();
  assert.equal((await backend.snapshot()).settings.pageReadingConsent, true);
});

test("a task is added with the keyboard and a session starts and ends", async () => {
  await main.getByLabel("What are you working on?").fill("Write the <b>synthetic</b> report");
  await main.keyboard.press("Enter");
  await main.locator(".bubble.own").waitFor();
  assert.equal(await main.locator(".bubble.own p").textContent(), "Write the <b>synthetic</b> report");
  assert.equal(await main.getByLabel("What are you working on?").inputValue(), "");
  await main.getByLabel("Session length").selectOption("25");
  await main.getByRole("button", { name: "Start" }).click();
  await started();
  await main.getByText("25 min left").waitFor();
  await main.getByRole("button", { name: "+15 min" }).click();
  await main.getByText("40 min left").waitFor();
  await shot(main, "session");
  await main.getByRole("button", { name: "End session" }).click();
  await main.getByText("No session").waitFor();
  assert.equal((await backend.snapshot()).session, null);
});

test("typing is kept when the state changes", async () => {
  const composer = main.getByLabel("What are you working on?");
  await composer.fill("half a sen");
  await backend.action("addTask", { title: "From elsewhere" });
  await changed();
  await main.getByText("From elsewhere").waitFor();
  assert.equal(await composer.inputValue(), "half a sen");
  await composer.fill("");
  await main.getByRole("button", { name: "Remove From elsewhere" }).click();
  await until(async () => (await backend.snapshot()).tasks.length === 1, "removed");
});

test("the menu opens the settings and closes with Escape", async () => {
  await main.getByRole("button", { name: "Menu" }).click();
  await shot(main, "menu");
  await main.keyboard.press("Escape");
  assert.equal(await main.getByRole("menu").count(), 0);
  await main.getByRole("button", { name: "Menu" }).click();
  await main.getByRole("menuitem", { name: "Settings and focus sessions" }).click();
  assert.ok(calls.includes("open_settings"));
  settings = await open("settings.html", { width: 960, height: 720 });
  await settings.getByRole("heading", { name: "Focus session", level: 1 }).waitFor();
});

test("website lists are normalized, kept and validated", async () => {
  await settings.getByRole("button", { name: "Websites" }).click();
  const field = settings.getByLabel("Add to Blocklist");
  await field.fill("https://www.News-Example.com/");
  await field.press("Enter");
  await settings.getByText("news-example.com", { exact: true }).waitFor();
  assert.equal(await field.inputValue(), "");
  await field.fill("not a site");
  await field.press("Enter");
  await settings.locator(".toast.bad").waitFor();
  assert.equal(await field.inputValue(), "not a site");
  await shot(settings, "websites");
  await settings.getByRole("button", { name: "Remove news-example.com" }).click();
  await until(async () => !(await backend.snapshot()).settings.strictList.includes("news-example.com"), "removed");
});

test("a schedule is created, edited, switched off and deleted", async () => {
  await settings.getByRole("button", { name: "Schedules" }).click();
  await settings.getByLabel("Name").fill("Mornings");
  await settings.getByLabel("Fri").uncheck();
  await settings.getByLabel("From").fill("08:30");
  await settings.getByRole("button", { name: "Add schedule" }).click();
  await settings.getByText("Mon, Tue, Wed, Thu, 08:30 to 12:00").waitFor();
  // The list and the form are drawn again a moment after the click.
  const name = (value) => until(async () => await settings.getByLabel("Name").inputValue() === value, `the name is "${value}"`);
  await name("");
  assert.equal(await settings.getByLabel("Fri").isChecked(), true);
  await settings.getByRole("button", { name: "Edit" }).click();
  await name("Mornings");
  // Another field has the focus while the window is drawn again.
  await settings.getByLabel("Name").fill("Early");
  await settings.getByLabel("From").focus();
  const old = await settings.getByLabel("Name").elementHandle();
  await backend.action("addSite", { list: "strict", pattern: "drawn-again.com" });
  await changed();
  await until(() => old.evaluate((item) => !item.isConnected), "drawn again");
  await backend.action("removeSite", { list: "strict", pattern: "drawn-again.com" });
  assert.equal(await settings.getByLabel("Name").inputValue(), "Early");
  await settings.getByLabel("Name").fill("Early");
  await settings.getByRole("button", { name: "Save changes" }).click();
  await settings.getByText("Early").waitFor();
  await shot(settings, "schedules");
  await settings.getByRole("checkbox", { name: "Early" }).uncheck();
  await until(async () => (await backend.snapshot()).schedules[0].enabled === false, "disabled");
  await settings.getByRole("button", { name: "Delete" }).click();
  await until(async () => (await backend.snapshot()).schedules.length === 0, "deleted");
});

test("settings are saved and wrong numbers are refused", async () => {
  await settings.getByRole("button", { name: "AI", exact: true }).click();
  // Drawn again while "fill" replaces the number, the field would get "2030".
  await changed();
  await settings.getByLabel("Longest check in seconds").fill("30");
  await settings.getByLabel("Longest check in seconds").press("Enter");
  await until(async () => (await backend.snapshot()).settings.assessmentTimeoutSeconds === 30, "saved");
  await settings.getByLabel("Longest check in seconds").fill("9999");
  await settings.getByLabel("Longest check in seconds").press("Tab");
  await settings.locator(".toast.bad").waitFor();
  assert.equal(await settings.getByLabel("Longest check in seconds").inputValue(), "30");
  await settings.getByText("Advanced").click();
  await settings.getByLabel("CPU threads").fill("4");
  await settings.getByLabel("CPU threads").press("Enter");
  await until(async () => (await backend.snapshot()).settings.model.threads === 4, "saved");
  await until(() => settings.locator("#advanced").evaluate((item) => item.open), "stays open");
  await settings.getByLabel("CPU threads").fill("");
  await settings.getByLabel("CPU threads").press("Enter");
  await until(async () => (await backend.snapshot()).settings.model.threads === null, "automatic again");
  await settings.getByRole("switch", { name: /without a clear connection/ }).check();
  await until(async () => (await backend.snapshot()).settings.blockNeutral, "saved");
  await shot(settings, "ai");
});

test("a setting that is being typed while the window is drawn again is saved", async () => {
  await settings.getByRole("button", { name: "AI", exact: true }).click();
  const field = settings.getByLabel("Longest check in seconds");
  for (const [value, key] of [["41", "Tab"], ["42", "Enter"]]) {
    await field.fill(value);
    const old = await field.elementHandle();
    await backend.action("addSite", { list: "strict", pattern: `drawn-${value}.com` });
    await changed();
    await until(() => old.evaluate((item) => !item.isConnected), "drawn again");
    assert.equal(await field.inputValue(), value);
    assert.notEqual((await backend.snapshot()).settings.assessmentTimeoutSeconds, Number(value), "not before it is finished");
    await field.press(key);
    await until(async () => (await backend.snapshot()).settings.assessmentTimeoutSeconds === Number(value), `${value} is saved`);
    await backend.action("removeSite", { list: "strict", pattern: `drawn-${value}.com` });
  }
  // Without typing, the field shows the present value.
  await field.focus();
  await backend.action("updateSettings", { patch: { assessmentTimeoutSeconds: 30 } });
  await changed();
  await until(async () => await field.inputValue() === "30", "the new value is shown");
  await field.press("Tab");
  assert.equal((await backend.snapshot()).settings.assessmentTimeoutSeconds, 30);
});

test("every section renders", async () => {
  for (const [name, text] of [["Privacy", "Private websites"], ["Browsers and help", "Repair connections"], ["Focus session", "Temporarily allowed"]]) {
    await settings.getByRole("button", { name, exact: true }).click();
    await settings.getByText(text).first().waitFor();
    await shot(settings, name.toLowerCase().replaceAll(" ", "-"));
    const wide = await settings.evaluate(() => document.querySelector("main").scrollWidth > document.querySelector("main").clientWidth);
    assert.equal(wide, false, name);
  }
});

test("an unclear task is explained and can be changed", async () => {
  await main.getByLabel("What are you working on?").fill("unclear stuff");
  await main.keyboard.press("Enter");
  await main.getByRole("button", { name: "Start", exact: true }).click();
  await until(async () => (await backend.snapshot()).gate?.state === "unclear", "judged");
  await changed();
  await main.getByText("Please make your task clearer").waitFor();
  assert.equal((await backend.snapshot()).session, null);
  await shot(main, "unclear");
  await main.getByRole("button", { name: "Change" }).click();
  const composer = main.getByLabel("What are you working on?");
  assert.equal(await composer.inputValue(), "unclear stuff");
  await composer.fill("Prepare the talk");
  await main.getByRole("button", { name: "Save task" }).click();
  await started();
  await main.getByText(/min left/).waitFor();
  await main.getByText("No browser is connected, so websites are not covered now.").waitFor();
  await main.getByRole("button", { name: "End session" }).click();
  await main.getByText("No session").waitFor();
});

test("earlier tasks are suggested while typing and can be deleted", async () => {
  const item = main.locator("article", { hasText: "Prepare the talk" });
  await item.getByRole("button", { name: "Done" }).click();
  await item.getByRole("button", { name: "Reopen" }).waitFor();
  const composer = main.getByLabel("What are you working on?");
  const group = main.getByRole("group", { name: "Earlier tasks" });
  for (const [typed, found] of [["prep", 1], ["TAL", 1], ["xyz", 0], ["", 0]]) {
    await composer.fill(typed);
    assert.equal(await group.getByRole("button").count(), found, typed);
  }
  await composer.fill("the t");
  await shot(main, "suggestion");
  await group.getByRole("button", { name: "Prepare the talk" }).click();
  await until(async () => (await backend.snapshot()).tasks.find(({ title }) => title === "Prepare the talk").active, "active again");
  assert.equal((await backend.snapshot()).tasks.length, 2);
  await until(async () => (await composer.inputValue()) === "", "the field is empty again");
  await item.getByRole("button", { name: "Done" }).click();
  await main.getByRole("button", { name: "Delete finished tasks" }).click();
  await until(async () => (await backend.snapshot()).tasks.length === 1, "deleted");
});

test("limits are created, changed and removed, and say when they do not work", async () => {
  await changed();
  await settings.getByRole("button", { name: "Limits" }).click();
  await settings.getByLabel("Website or application").fill("https://www.News-Example.com/");
  await settings.getByLabel("Minutes a day", { exact: true }).fill("20");
  await settings.getByRole("button", { name: "Add limit" }).click();
  await settings.getByText("0 min of 20 min used today").waitFor();
  await settings.getByText("Not tracked: no browser is connected").waitFor();
  await settings.getByLabel("Kind").selectOption("application");
  await settings.getByLabel("Website or application").fill("Game.exe");
  await settings.getByRole("button", { name: "Add limit" }).click();
  await settings.getByText("allow Eclipse to see the application").waitFor();
  await shot(settings, "limits");
  await settings.getByLabel("Minutes a day for news-example.com").fill("45");
  await settings.getByLabel("Minutes a day for news-example.com").press("Enter");
  await until(async () => (await backend.snapshot()).limits[0].minutesPerDay === 45, "changed");
  for (const target of ["news-example.com", "game"]) await settings.getByRole("button", { name: `Remove limit for ${target}` }).click();
  await until(async () => (await backend.snapshot()).limits.length === 0, "removed");
});

test("applications need a permission of their own, and a minimized one is explained", async () => {
  await settings.getByRole("button", { name: "Applications" }).click();
  const [observe, titles] = [/which application you use/, /window titles/].map((name) => settings.getByRole("switch", { name }));
  assert.deepEqual([await observe.isChecked(), await titles.isChecked()], [false, false]);
  await observe.check();
  await until(async () => (await backend.snapshot()).settings.applicationMonitoring, "saved");
  assert.equal((await backend.snapshot()).settings.windowTitles, false);
  await settings.getByLabel("Add to Blocked applications").fill("Game.exe");
  await settings.getByLabel("Add to Blocked applications").press("Enter");
  await settings.getByRole("button", { name: "Remove game" }).waitFor();
  await shot(settings, "applications");
  await changed();
  await main.getByRole("button", { name: "Start", exact: true }).click();
  await started();
  await until(async () => await backend.send({ window: { program: "game.exe", title: "" } }) > 0, "minimized");
  await changed();
  await main.getByText("is on your list of blocked applications").waitFor();
  await shot(main, "application");
  await main.getByRole("button", { name: "Dismiss" }).click();
  await until(async () => (await backend.snapshot()).restriction === null, "dismissed");
  // One that stays open says why. "Unclear" must not look like "fits".
  const check = main.locator("#application-check");
  const { blockNeutral } = (await backend.snapshot()).settings;
  await backend.action("updateSettings", { patch: { blockNeutral: false } });
  for (const [program, text] of [["slack.exe", "Eclipse could not tell how Slack helps with your tasks, so it stays open. Window titles would show more."], ["game.exe", null]]) {
    await until(async () => { await backend.send({ window: { program, title: "" } }); await changed(); return await check.isVisible() === (text !== null); }, `the check of ${program}`, 20000);
    if (text) await check.getByText(text).waitFor();
    if (text) await shot(main, "application-open");
  }
  await backend.action("updateSettings", { patch: { blockNeutral } });
  await main.getByRole("button", { name: "End session" }).click();
  await main.getByText("No session").waitFor();
});

test("a session without working AI says so and offers another attempt", async () => {
  await backend.action("startSession", { minutes: 30 });
  const problem = main.locator("#ai-problem");
  const shown = (expected) => until(async () => { await changed(); return await problem.isVisible() === expected; }, `the reason is ${expected ? "" : "not "}shown`, 20000);
  await until(async () => (await backend.snapshot()).ai.phase === "ready", "the model is ready", 20000);
  await shown(false);
  await backend.send({ ai: "crash" });
  await shown(true);
  await problem.getByText("AI does not work, so only your lists apply.").waitFor();
  await problem.getByRole("button", { name: "Try again" }).click();
  await shown(false);
  assert.equal((await backend.snapshot()).ai.phase, "ready");
  await backend.action("stopSession");
});

test("no errors or policy violations were reported", () => { assert.deepEqual(problems, []); });

test("browsers without the extension are listed with their setup", async () => {
  await backend.send({ browsers: ["chrome", "firefox", "safari"] });
  await changed();
  await settings.locator("#nav-browser").click();
  await settings.getByRole("heading", { name: "Google Chrome" }).waitFor();
  await settings.getByText("Not covered: Eclipse has no extension for this browser").waitFor();
  await settings.locator("#steps-firefox summary").click();
  await settings.getByText("has to be signed by Mozilla").waitFor();
  await settings.locator("#set-up-firefox").click();
  await settings.getByText("Firefox is not minimized for 5 min.").waitFor();
  assert.ok(calls.includes("open_place"));
  await shot(settings, "browsers");
});

test("a minimized browser can be set up from the main window", async () => {
  await backend.action("updateSettings", { patch: { applicationMonitoring: true } });
  if (!(await backend.snapshot()).session) {
    await backend.action("addTask", { title: "Synthetic browser task" });
    await backend.action("startSession", { minutes: 30 });
    await started();
  }
  // Kept in front longer than the period of grace.
  await until(async () => { await backend.send({ window: { program: "msedge.exe" } }); return (await backend.snapshot()).restriction?.browser === "edge"; }, "Edge is minimized", 30000);
  await changed();
  await main.getByText("Microsoft Edge is not connected to Eclipse").waitFor();
  await main.locator("#set-up-browser").click();
  await until(async () => (await backend.snapshot()).restriction === null, "it may be used for the setup");
  assert.ok(calls.includes("open_settings"));
});

test("a model is downloaded, interrupted, continued and used", async () => {
  await settings.locator("#nav-ai").click();
  const ai = settings.locator("#download-qwen3\\.5-4b");
  await until(async () => { await changed(); return (await backend.snapshot()).models[0].fit; }, "the hardware was checked");
  await changed();
  await settings.getByText("Recommended").first().waitFor();
  await ai.click();
  await until(async () => (await backend.snapshot()).models[0].partialBytes === 1_500_000, "half of it is there");
  await until(async () => (await backend.snapshot()).download?.phase === "downloading", "progress is shown");
  await changed();
  assert.equal(await settings.locator("#download-qwen3\\.5-9b").isDisabled(), true);
  await settings.getByText(/^Downloading: 0.0 GB of 0.0 GB/).waitFor();
  await shot(settings, "download");
  await settings.locator("#stop-qwen3\\.5-4b").click();
  await until(async () => (await backend.snapshot()).download === null, "stopped");
  await changed();
  await settings.getByRole("button", { name: "Continue", exact: true }).click();
  await until(() => release, "the rest is asked for");
  release();
  await until(async () => (await backend.snapshot()).models[0].selected, "it is complete and in use");
  await changed();
  await settings.getByText("In use").waitFor();
  assert.match((await backend.snapshot()).settings.model.modelPath, /Test-Q4_K_M\.gguf$/);
  assert.equal((await backend.snapshot()).models.filter((model) => model.installed).length, 1);
});

test("earlier tasks have a summary, are found by it and keep what the user allowed", async () => {
  if ((await backend.snapshot()).session) await backend.action("stopSession");
  for (const { id } of (await backend.snapshot()).tasks) await backend.action("removeTask", { id });
  await backend.action("addTask", { title: "Synthetic lab report" });
  await backend.action("startSession", { minutes: 30 });
  await started();
  // An application that AI blocks because it is unclear, and an explanation that it accepts.
  await backend.action("updateSettings", { patch: { blockNeutral: true } });
  await until(async () => { await backend.send({ window: { program: "bad-tool.exe" } }); return (await backend.snapshot()).blocked[0]; }, "the application was judged", 20000);
  const [entry] = (await backend.snapshot()).blocked;
  await backend.send({ dispute: { id: entry.assessmentId, explanation: "because it is a source" } });
  await changed();
  await settings.locator("#nav-session").click();
  await settings.getByRole("button", { name: "Keep for this task" }).click();
  await settings.locator("#nav-tasks").click();
  await settings.getByText("Always allowed while you work on this task:").waitFor();
  await settings.getByLabel("Summary for yourself").fill("Photosynthesis experiment");
  await settings.getByLabel("Summary for yourself").press("Tab");
  await until(async () => (await backend.snapshot()).tasks[0].summary === "Photosynthesis experiment", "the summary is saved");
  await shot(settings, "tasks");
  await backend.action("stopSession");
  const [task] = (await backend.snapshot()).tasks;
  await backend.action("updateTask", { id: task.id, active: false, done: true });
  await changed();
  await main.locator("textarea, input[type=text], #input").first().fill("photosyntesis");
  await main.getByRole("button", { name: "Synthetic lab report", exact: true }).waitFor();
  await settings.getByRole("button", { name: "Remove", exact: true }).click();
  await until(async () => (await backend.snapshot()).tasks[0].exceptions.length === 0, "the exception is removed");
});
