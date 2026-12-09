import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { Script } from "node:vm";

const root = new URL("../apps/chrome-extension/chrome-extension/", import.meta.url);
const historical = new URL("../apps/chrome-extension/", import.meta.url);

test("Phase 4 manifest changes only authorized permission/version/path and keeps popup, scripts, DNR hosts and WAR", async () => {
  const manifest = JSON.parse(await readFile(new URL("manifest.json", root), "utf8"));
  const baseline = JSON.parse(await readFile(new URL("manifest.json", historical), "utf8"));
  assert.equal(manifest.version, "0.4.0");
  assert.equal(manifest.minimum_chrome_version, "116");
  assert.deepEqual(manifest.permissions, [...baseline.permissions, "sidePanel"]);
  assert.deepEqual(manifest.side_panel, { default_path: "sidepanel/sidepanel.html" });
  for (const field of ["action", "host_permissions", "content_scripts", "web_accessible_resources", "background"]) {
    assert.deepEqual(manifest[field], baseline[field]);
  }
  for (const path of ["blocking/rules.js", "blocking/state.js", "pages/blocked.html", "pages/blocked.css", "popup/popup.js", "popup/extraction-control.js"]) {
    const normalize = (source) => source.replace(/\r\n/g, "\n");
    assert.equal(normalize(await readFile(new URL(path, root), "utf8")), normalize(await readFile(new URL(path, historical), "utf8")));
  }
  for (const path of [manifest.side_panel.default_path, "sidepanel/sidepanel.js", "sidepanel/sidepanel.css", "popup/panel-open.js"]) {
    assert.ok((await readFile(new URL(path, root), "utf8")).length);
  }
});

test("V3 worker dispatches panel reads once, preserves popup controls, and registers lifecycle listeners synchronously", async (t) => {
  const events = {};
  const event = (name) => ({ addListener(callback) { events[name] = callback; } });
  const local = { extractionEnabled: false, blockingEnabled: false };
  globalThis.chrome = {
    runtime: { id: "eclipse", getURL: (path) => `chrome-extension://eclipse/${path}`,
      onInstalled: event("installed"), onStartup: event("startup"), onMessage: event("message"),
      async getContexts() { return [{ contextType: "SIDE_PANEL", documentId: "panel-doc", documentUrl: "chrome-extension://eclipse/sidepanel/sidepanel.html", windowId: 42 }]; } },
    storage: { local: { async get() { return { ...local }; }, async set(values) { Object.assign(local, values); } },
      session: { async get() { return {}; }, async setAccessLevel() {}, async remove() {} } },
    declarativeNetRequest: { async getDynamicRules() { return []; } },
    permissions: { onAdded: event("permission-added"), onRemoved: event("permission-removed") },
    tabs: { onRemoved: event("removed"), onReplaced: event("replaced"), onActivated: event("activated"),
      onAttached: event("attached"), onDetached: event("detached") },
    webNavigation: Object.fromEntries(["onBeforeNavigate", "onCommitted", "onHistoryStateUpdated", "onReferenceFragmentUpdated", "onErrorOccurred"]
      .map((name) => [name, event(name)]))
  };
  t.after(() => { delete globalThis.chrome; });
  await import(new URL("background.js?phase4-integration", root));
  for (const name of ["installed", "startup", "message", "removed", "replaced", "activated", "attached", "detached", "permission-added", "permission-removed",
    "onBeforeNavigate", "onCommitted", "onHistoryStateUpdated", "onReferenceFragmentUpdated", "onErrorOccurred"]) {
    assert.equal(typeof events[name], "function");
  }
  const panel = { id: "eclipse", url: "chrome-extension://eclipse/sidepanel/sidepanel.html", documentId: "panel-doc" };
  const popup = { id: "eclipse", url: "chrome-extension://eclipse/popup/popup.html" };
  async function send(message, sender) {
    let replies = 0;
    const result = await new Promise((resolve) => {
      assert.equal(events.message(message, sender, (response) => { replies += 1; resolve(response); }), true);
    });
    assert.equal(replies, 1);
    return result;
  }
  assert.deepEqual(await send({ type: "GET_ACTIVE_TAB_EXTRACTION", windowId: 42 }, panel), {
    ok: true, windowId: 42, tabId: null, status: "disabled", data: null
  });
  assert.deepEqual(await send({ type: "GET_BLOCKING_STATE" }, popup), { ok: true, blockingEnabled: false });
  assert.deepEqual(await send({ type: "GET_EXTRACTION_STATE" }, popup), { ok: true, extractionEnabled: false });
  assert.deepEqual(await send({ type: "GET_ACTIVE_TAB_EXTRACTION", windowId: 42 }, popup), { ok: false, error: "VIEW_UNAVAILABLE" });
  assert.equal(events.message({ type: "UNKNOWN" }, panel, () => assert.fail()), undefined);
  assert.equal(events.message(null, panel, () => assert.fail()), undefined);
  assert.deepEqual(local, { extractionEnabled: false, blockingEnabled: false });
});

test("manual synthetic panel fixture compiles without running it or starting server", async () => {
  const html = await readFile(new URL("fixtures/sidepanel.html", import.meta.url), "utf8");
  const source = html.match(/<script>([\s\S]*?)<\/script>/)[1];
  assert.doesNotThrow(() => new Script(source));
  assert.match(html, /meta name="description"/);
  assert.doesNotMatch(html, /https?:\/\//);
});
