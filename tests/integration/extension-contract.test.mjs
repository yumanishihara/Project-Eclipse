import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { Script } from "node:vm";

const root = new URL("../../apps/chrome-extension/", import.meta.url);

test("manifest declares only authorized permissions, packaged resources and scoped blocking access", async () => {
  const manifest = JSON.parse(await readFile(new URL("manifest.json", root), "utf8"));
  // Strict rules redirect any website the user lists, which Chrome allows only with host access.
  const matches = ["http://*/*", "https://*/*"];
  assert.equal(manifest.manifest_version, 3);
  assert.equal(manifest.version, "0.4.1");
  assert.equal(manifest.minimum_chrome_version, "116");
  assert.deepEqual(manifest.permissions, ["declarativeNetRequestWithHostAccess", "storage", "webNavigation", "sidePanel", "nativeMessaging", "alarms"]);
  assert.deepEqual(manifest.host_permissions, matches);
  assert.deepEqual(manifest.background, { service_worker: "background.js", type: "module" });
  assert.deepEqual(manifest.action, { default_title: "Project Eclipse", default_popup: "popup/popup.html" });
  assert.deepEqual(manifest.side_panel, { default_path: "sidepanel/sidepanel.html" });
  assert.deepEqual(manifest.content_scripts, [{
    matches,
    js: ["extraction/page-text.js", "extraction/search-query.js", "assessment/page-content.js", "assessment/overlay.js", "assessment/content.js"],
    run_at: "document_start", all_frames: false, world: "ISOLATED"
  }, {
    matches: ["http://*/*", "https://*/*"],
    js: ["extraction/page-text.js", "extraction/search-query.js", "content.js"],
    run_at: "document_idle", all_frames: false, world: "ISOLATED"
  }]);
  assert.deepEqual(manifest.web_accessible_resources, [{
    resources: ["pages/blocked.html", "pages/blocked.css", "pages/blocked.js"], matches
  }]);
  for (const path of [manifest.background.service_worker, manifest.action.default_popup,
    "popup/popup.js", "popup/extraction-control.js", "popup/popup.css", "popup/panel-open.js",
    "blocking/rules.js", "blocking/state.js", manifest.side_panel.default_path,
    "sidepanel/sidepanel.js", "sidepanel/sidepanel.css", "popup/desktop-status.js",
    "desktop/activity.js", "desktop/connection.js", "desktop/enforcement.js", "desktop/matching.js", "assessment/worker.js",
    ...manifest.content_scripts.flatMap(({ js }) => js),
    ...manifest.web_accessible_resources[0].resources]) {
    assert.ok((await readFile(new URL(path, root), "utf8")).length > 0);
  }
  const html = await readFile(new URL("popup/popup.html", root), "utf8");
  assert.equal((html.match(/role="switch"/g) ?? []).length, 2);
  assert.match(html, /src="popup\.js"/);
  assert.match(html, /src="extraction-control\.js"/);
  assert.equal(manifest.web_accessible_resources.some(({ resources }) => resources.some((path) => path.startsWith("sidepanel/"))), false);
});

test("worker dispatches panel reads once, preserves popup controls, and registers lifecycle listeners synchronously", async (t) => {
  const panelURL = "chrome-extension://eclipse/sidepanel/sidepanel.html?windowId=42&panelInstance=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const events = {};
  const port = { onMessage: { addListener() {} }, onDisconnect: { addListener() {} }, postMessage() {} };
  const event = (name) => ({ addListener(callback) { events[name] = callback; } });
  const local = { extractionEnabled: false, blockingEnabled: false };
  globalThis.chrome = {
    runtime: { id: "eclipse", getURL: (path) => `chrome-extension://eclipse/${path}`,
      onInstalled: event("installed"), onStartup: event("startup"), onMessage: event("message"),
      async getContexts() { return [{ contextType: "SIDE_PANEL", documentId: "panel-doc", documentUrl: panelURL, windowId: 42 }]; },
      connectNative(name) { assert.equal(name, "com.project_eclipse.host"); return port; } },
    alarms: { onAlarm: event("alarm"), async create() {}, async clear() {} },
    storage: { local: { async get() { return { ...local }; }, async set(values) { Object.assign(local, values); } },
      session: { async get() { return {}; }, async setAccessLevel() {}, async remove() {} } },
    declarativeNetRequest: { async getDynamicRules() { return []; } },
    permissions: { onAdded: event("permission-added"), onRemoved: event("permission-removed") },
    windows: { onFocusChanged: event("focus") },
    tabs: { async query() { return []; }, onRemoved: event("removed"), onReplaced: event("replaced"), onActivated: event("activated"),
      onAttached: event("attached"), onDetached: event("detached") },
    webNavigation: Object.fromEntries(["onBeforeNavigate", "onCommitted", "onHistoryStateUpdated", "onReferenceFragmentUpdated", "onErrorOccurred"]
      .map((name) => [name, event(name)]))
  };
  t.after(() => { delete globalThis.chrome; });
  await import(new URL("background.js?extension-contract", root));
  for (const name of ["installed", "startup", "message", "removed", "replaced", "activated", "attached", "detached", "focus", "permission-added", "permission-removed", "alarm",
    "onBeforeNavigate", "onCommitted", "onHistoryStateUpdated", "onReferenceFragmentUpdated", "onErrorOccurred"]) {
    assert.equal(typeof events[name], "function");
  }
  const panel = { id: "eclipse", url: panelURL, documentId: "panel-doc" };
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
  assert.deepEqual(await send({ type: "GET_DESKTOP_STATUS" }, popup), {
    ok: true, connection: "connecting", strictHeld: false, limitHeld: false, rulesOk: true, sessionActive: false, sessionEndsAt: null, gate: false, hasTasks: false, ai: null,
    page: { state: "unsupported" }, incognitoAccess: null
  });
  assert.deepEqual(await send({ type: "GET_DESKTOP_STATUS" }, { id: "eclipse", url: "https://example.com/", tab: { id: 1 }, frameId: 0 }),
    { ok: false, code: "invalid", message: "Unauthorized request." });
  assert.equal(events.message({ type: "UNKNOWN" }, panel, () => assert.fail()), undefined);
  assert.equal(events.message(null, panel, () => assert.fail()), undefined);
  assert.deepEqual(local, { extractionEnabled: false, blockingEnabled: false });
});

test("manual synthetic panel fixture compiles without running it or starting server", async () => {
  const html = await readFile(new URL("../fixtures/sidepanel.html", import.meta.url), "utf8");
  const source = html.match(/<script>([\s\S]*?)<\/script>/)[1];
  assert.doesNotThrow(() => new Script(source));
  assert.match(html, /meta name="description"/);
  assert.doesNotMatch(html, /https?:\/\//);
});
