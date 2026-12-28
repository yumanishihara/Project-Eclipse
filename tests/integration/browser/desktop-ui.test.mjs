// The desktop windows in Chromium, connected to the real engine through the headless
// backend. The Tauri shell itself is not part of this test.
import assert from "node:assert/strict";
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
    globalThis.stateChanged = () => { for (const callback of callbacks.values()) callback({ event: "state-changed", payload: null }); };
    globalThis.__TAURI_INTERNALS__ = {
      transformCallback(callback) { callbacks.set(callbacks.size + 1, callback); return callbacks.size; },
      async invoke(command, values) {
        if (command.startsWith("plugin:event")) return 1;
        const result = await globalThis.eclipseInvoke(command, values ?? {});
        if (result.error) throw result.error;
        return result.value;
      }
    };
  });
  await page.goto(`http://127.0.0.1:${server.address().port}/${path}`);
  return page;
}
const changed = () => Promise.all([main, settings].filter(Boolean).map((page) => page.evaluate(() => stateChanged())));
const shot = (page, name) => shots && page.screenshot({ path: join(shots, `${name}.png`) });

before(async () => {
  build();
  directory = mkdtempSync(join(tmpdir(), "eclipse-ui-"));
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
  assert.equal(await settings.getByLabel("Name").inputValue(), "");
  assert.equal(await settings.getByLabel("Fri").isChecked(), true);
  await settings.getByRole("button", { name: "Edit" }).click();
  assert.equal(await settings.getByLabel("Name").inputValue(), "Mornings");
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

test("every section renders", async () => {
  for (const [name, text] of [["Privacy", "Private websites"], ["Browser and help", "Developer mode"], ["Focus session", "Temporarily allowed pages"]]) {
    await settings.getByRole("button", { name, exact: true }).click();
    await settings.getByText(text).first().waitFor();
    await shot(settings, name.toLowerCase().replaceAll(" ", "-"));
    const wide = await settings.evaluate(() => document.querySelector("main").scrollWidth > document.querySelector("main").clientWidth);
    assert.equal(wide, false, name);
  }
});

test("no errors or policy violations were reported", () => { assert.deepEqual(problems, []); });
