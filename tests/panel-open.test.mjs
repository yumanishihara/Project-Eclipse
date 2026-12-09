import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import vm from "node:vm";

const popup = new URL("../apps/chrome-extension/chrome-extension/popup/", import.meta.url);
const source = await readFile(new URL("panel-open.js", popup), "utf8");
const html = await readFile(new URL("popup.html", popup), "utf8");
const css = await readFile(new URL("popup.css", popup), "utf8");
const flush = async () => { await Promise.resolve(); await Promise.resolve(); };

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

function setup({ current = Promise.resolve({ id: 42 }), open = () => Promise.resolve() } = {}) {
  const listeners = new Map();
  const button = {
    disabled: true,
    addEventListener(type, listener) { listeners.set(type, listener); }
  };
  const error = { textContent: "", hidden: true };
  const calls = [];
  const forbidden = new Proxy({}, {
    get(_target, key) { throw new Error(`Forbidden API access: ${String(key)}`); }
  });
  vm.runInNewContext(source, {
    document: {
      getElementById(id) {
        if (id === "open-side-panel") return button;
        if (id === "panel-open-error") return error;
        throw new Error(`Unexpected DOM access: ${id}`);
      }
    },
    chrome: {
      windows: { getCurrent() { calls.push(["getCurrent"]); return current; } },
      sidePanel: {
        open(options) { calls.push(["open", options.windowId]); return open(options); }
      },
      runtime: forbidden,
      storage: forbidden,
      tabs: forbidden
    }
  });
  return { button, error, calls, click: () => listeners.get("click")() };
}

test("stays disabled until own-window resolution, with no automatic open or other API effects", async () => {
  const current = deferred();
  const ui = setup({ current: current.promise });
  assert.equal(ui.button.disabled, true);
  await ui.click();
  assert.deepEqual(ui.calls, [["getCurrent"]]);
  current.resolve({ id: 42 });
  await flush();
  assert.equal(ui.button.disabled, false);
  assert.deepEqual(ui.calls, [["getCurrent"]]);
  assert.equal(ui.error.hidden, true);
});

test("click synchronously opens with cached window ID and suppresses pending duplicates", async () => {
  const opened = deferred();
  const ui = setup({ open: () => opened.promise });
  await flush();
  const completion = ui.click();
  // Assert before yielding: an await or message before open would fail this.
  assert.deepEqual(ui.calls, [["getCurrent"], ["open", 42]]);
  assert.equal(ui.button.disabled, true);
  await ui.click();
  assert.equal(ui.calls.length, 2);
  opened.resolve();
  await completion;
  assert.equal(ui.button.disabled, false);
  assert.equal(ui.error.hidden, true);
});

test("zero is a valid window ID", async () => {
  const ui = setup({ current: Promise.resolve({ id: 0 }) });
  await flush();
  await ui.click();
  assert.deepEqual(ui.calls, [["getCurrent"], ["open", 0]]);
});

for (const mode of ["rejection", "throw"]) {
  test(`open ${mode} shows only a generic error and allows retry`, async () => {
    const ui = setup({ open() {
      if (mode === "throw") throw new Error("PRIVATE_SENTINEL");
      return Promise.reject(new Error("PRIVATE_SENTINEL"));
    } });
    await flush();
    await ui.click();
    assert.equal(ui.error.hidden, false);
    assert.equal(ui.error.textContent, "Unable to open the side panel. Try reopening the popup.");
    assert.doesNotMatch(ui.error.textContent, /PRIVATE_SENTINEL/);
    assert.equal(ui.button.disabled, false);
    await ui.click();
    assert.equal(ui.calls.length, 3);
  });
}

for (const id of [-1, 1.5, "42", null, undefined, NaN, Infinity]) {
  test(`invalid window ID ${String(id)} leaves button disabled`, async () => {
    const ui = setup({ current: Promise.resolve({ id }) });
    await flush();
    assert.equal(ui.button.disabled, true);
    await ui.click();
    assert.deepEqual(ui.calls, [["getCurrent"]]);
    assert.equal(ui.error.hidden, false);
  });
}

test("missing window or failed lookup stays disabled with generic error", async () => {
  for (const current of [() => Promise.resolve(null), () => Promise.reject(new Error("PRIVATE_SENTINEL"))]) {
    const ui = setup({ current: current() });
    await flush();
    assert.equal(ui.button.disabled, true);
    await ui.click();
    assert.deepEqual(ui.calls, [["getCurrent"]]);
    assert.equal(ui.error.hidden, false);
    assert.doesNotMatch(ui.error.textContent, /PRIVATE_SENTINEL/);
  }
});

test("HTML preserves both independent switches, existing scripts and accessible opening controls", () => {
  assert.match(html, /<input id="blocking" type="checkbox" role="switch" aria-describedby="status" disabled>/);
  assert.match(html, /<input id="extraction" type="checkbox" role="switch" aria-describedby="extraction-status extraction-disclosure extraction-privacy extraction-reload" disabled>/);
  assert.equal((html.match(/role="switch"/g) || []).length, 2);
  assert.match(html, /<script src="popup\.js" defer><\/script>\s*<script src="extraction-control\.js" defer><\/script>\s*<script src="panel-open\.js" defer><\/script>/);
  assert.match(html, /<button id="open-side-panel" type="button" aria-describedby="panel-open-error" disabled>Open Side Panel<\/button>/);
  assert.match(html, /<p id="panel-open-error" role="alert" hidden><\/p>/);
});

test("popup resources remain packaged local only, without inline handlers or remote code", async () => {
  const resources = [...html.matchAll(/(?:src|href)="([^"]+)"/g)].map(match => match[1]);
  assert.deepEqual(resources, ["popup.css", "popup.js", "extraction-control.js", "panel-open.js"]);
  for (const resource of resources) {
    const content = await readFile(new URL(resource, popup), "utf8");
    assert.doesNotMatch(content, /\b(?:fetch|XMLHttpRequest|WebSocket|importScripts|eval)\s*\(|https?:\/\/|@import|url\s*\(/i);
  }
  assert.doesNotMatch(html, /\son\w+\s*=|<script(?!\s+src=)/i);
  assert.doesNotMatch(css, /@import|url\s*\(/i);
  assert.doesNotMatch(source, /sendMessage|setPanelBehavior|setOptions|storage|SET_EXTRACTION|SET_BLOCKING/);
});
