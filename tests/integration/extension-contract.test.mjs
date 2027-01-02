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
  assert.deepEqual(manifest.permissions, ["declarativeNetRequestWithHostAccess", "storage", "webNavigation", "nativeMessaging", "alarms"]);
  assert.deepEqual(manifest.host_permissions, matches);
  assert.deepEqual(manifest.background, { service_worker: "background.js", type: "module" });
  const icons = Object.fromEntries([16, 32, 48, 128].map((size) => [size, `icons/icon-${size}.png`]));
  assert.deepEqual(manifest.icons, icons);
  assert.deepEqual(manifest.action, { default_title: "Eclipse", default_popup: "popup/popup.html", default_icon: icons });
  assert.equal(manifest.incognito, "spanning");
  assert.equal(manifest.side_panel, undefined);
  assert.deepEqual(manifest.content_scripts, [{
    matches,
    js: ["extraction/page-text.js", "extraction/search-query.js", "assessment/page-content.js", "assessment/overlay.js", "assessment/content.js"],
    run_at: "document_start", all_frames: false, world: "ISOLATED"
  }]);
  assert.deepEqual(manifest.web_accessible_resources, [{
    resources: ["pages/blocked.html", "pages/blocked.css", "pages/blocked.js"], matches
  }]);
  for (const path of [manifest.background.service_worker, manifest.action.default_popup, ...Object.values(manifest.icons),
    "popup/popup.js", "popup/popup.css",
    "blocking/rules.js", "blocking/state.js", "popup/desktop-status.js",
    "desktop/activity.js", "desktop/connection.js", "desktop/enforcement.js", "desktop/matching.js", "desktop/renewal.js", "build.js", "assessment/worker.js",
    ...manifest.content_scripts.flatMap(({ js }) => js),
    ...manifest.web_accessible_resources[0].resources]) {
    assert.ok((await readFile(new URL(path, root), "utf8")).length > 0);
  }
  const html = await readFile(new URL("popup/popup.html", root), "utf8");
  assert.equal((html.match(/role="switch"/g) ?? []).length, 1);
  assert.match(html, /src="popup\.js"/);
});

test("worker dispatches requests once, registers its listeners synchronously and moves the older blocking switch", async (t) => {
  const events = {};
  const port = { onMessage: { addListener(callback) { port.receive = callback; } }, onDisconnect: { addListener() {} }, postMessage(message) { port.sent.push(message); }, sent: [] };
  const event = (name) => ({ addListener(callback) { events[name] = callback; } });
  const local = { extractionEnabled: true, blockingEnabled: false, unrelated: 1 };
  const session = {};
  let rules = [];
  globalThis.chrome = {
    runtime: { id: "eclipse", getURL: (path) => `chrome-extension://eclipse/${path}`,
      onInstalled: event("installed"), onStartup: event("startup"), onMessage: event("message"),
      connectNative(name) { assert.equal(name, "com.project_eclipse.host"); return port; } },
    alarms: { onAlarm: event("alarm"), async create() {}, async clear() {} },
    storage: { local: { async get() { return { ...local }; }, async set(values) { Object.assign(local, values); }, async remove(key) { delete local[key]; } },
      session: { async get() { return { ...session }; }, async set(values) { Object.assign(session, values); }, async setAccessLevel() {}, async remove() {} } },
    declarativeNetRequest: { async getDynamicRules() { return structuredClone(rules); },
      async updateDynamicRules({ removeRuleIds = [], addRules = [] }) { rules = [...rules.filter(({ id }) => !removeRuleIds.includes(id)), ...structuredClone(addRules)]; } },
    windows: { onFocusChanged: event("focus") },
    tabs: { async query() { return []; }, onRemoved: event("removed"), onReplaced: event("replaced"), onActivated: event("activated") },
    webNavigation: Object.fromEntries(["onCommitted", "onHistoryStateUpdated", "onReferenceFragmentUpdated"].map((name) => [name, event(name)]))
  };
  t.after(() => { delete globalThis.chrome; });
  t.mock.method(globalThis, "setInterval", () => 0);
  await import(new URL("background.js?extension-contract", root));
  assert.deepEqual(Object.keys(events).sort(), ["activated", "alarm", "focus", "installed", "message", "onCommitted", "onHistoryStateUpdated", "onReferenceFragmentUpdated", "removed", "replaced", "startup"]);
  const popup = { id: "eclipse", url: "chrome-extension://eclipse/popup/popup.html" };
  async function send(message, sender) {
    let replies = 0;
    const result = await new Promise((resolve) => {
      assert.equal(events.message(message, sender, (response) => { replies += 1; resolve(response); }), true);
    });
    assert.equal(replies, 1);
    return result;
  }
  assert.deepEqual(await send({ type: "GET_BLOCKING_STATE" }, popup), { ok: true, blockingEnabled: false });
  assert.deepEqual(await send({ type: "GET_DESKTOP_STATUS" }, popup), {
    ok: true, connection: "connecting", strictHeld: false, limitHeld: false, rulesOk: true, sessionActive: false, sessionEndsAt: null, gate: false, hasTasks: false, ai: null,
    page: { state: "unsupported" }, incognitoAccess: null
  });
  const page = { id: "eclipse", url: "https://example.com/", tab: { id: 1 }, frameId: 0 };
  assert.deepEqual(await send({ type: "GET_DESKTOP_STATUS" }, page), { ok: false, code: "invalid", message: "Unauthorized request." });
  for (const type of ["UNKNOWN", "GET_ACTIVE_TAB_EXTRACTION", "PAGE_EXTRACTED", "SET_EXTRACTION_ENABLED"]) assert.equal(events.message({ type }, popup, () => assert.fail()), undefined);
  assert.equal(events.message(null, popup, () => assert.fail()), undefined);
  events.installed({ reason: "update" });
  assert.equal((await send({ type: "SET_BLOCKING_ENABLED", enabled: true }, popup)).blockingEnabled, true);
  assert.deepEqual(local, { blockingEnabled: true, unrelated: 1 }, "the setting of the removed side panel is gone");
  // Moving the switch: not for pages, not without Eclipse, and not before the new rules exist.
  const older = () => rules.filter(({ id }) => id <= 5).length;
  assert.equal((await send({ type: "MOVE_BLOCKING" }, page)).ok, false);
  port.receive({ v: 1, event: "host", payload: { desktop: true } });
  const moving = send({ type: "MOVE_BLOCKING" }, popup);
  let request;
  while (!(request = port.sent.find(({ type }) => type === "take_over_blocking"))) await new Promise((resolve) => setTimeout(resolve, 5));
  port.receive({ v: 1, replyTo: request.id, ok: true, payload: null });
  await new Promise((resolve) => setTimeout(resolve, 150));
  assert.equal(older(), 5, "the older rules stay until the new ones are in force");
  port.receive({ v: 1, event: "policy", payload: { revision: 1, strict: ["youtube.com", "instagram.com", "x.com", "tiktok.com", "facebook.com", "other.com"], strictAlways: true, sessionActive: false, sessionEndsAt: null, hasTasks: false, gate: false, limits: [],
    ai: { phase: "off" }, display: "indicator", excerptChars: 1000, timeoutMs: 20000 } });
  assert.deepEqual(await moving, { ok: true, blockingEnabled: false });
  assert.equal(older(), 0);
  assert.equal(rules.length, 6);
});

test("manual synthetic page fixture compiles without running it or starting server", async () => {
  const html = await readFile(new URL("../fixtures/page.html", import.meta.url), "utf8");
  const source = html.match(/<script>([\s\S]*?)<\/script>/)[1];
  assert.doesNotThrow(() => new Script(source));
  assert.match(html, /meta name="description"/);
  assert.doesNotMatch(html, /https?:\/\//);
});
