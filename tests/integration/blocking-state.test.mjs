import assert from "node:assert/strict";
import test from "node:test";
import { createBlockingController } from "../../apps/chrome-extension/blocking/state.js";
import { classifyBlockingRules, createBlockingRules } from "../../apps/chrome-extension/blocking/rules.js";

const popup = { id: "eclipse", url: "chrome-extension://eclipse/popup/popup.html" };
const get = { type: "GET_BLOCKING_STATE" };
const set = (enabled) => ({ type: "SET_BLOCKING_ENABLED", enabled });
const unrelated = { id: 999, priority: 1, action: { type: "block" }, condition: { requestDomains: ["example.test"] } };

function fixture(t, preference = {}, rules = []) {
  const data = { unrelatedKey: "preserve", ...preference };
  const state = { rules: structuredClone(rules), updates: 0, writes: 0, reads: 0 };
  globalThis.chrome = {
    runtime: { id: popup.id, getURL: (path) => `chrome-extension://eclipse/${path}` },
    storage: { local: {
      async get() {
        if (state.readStorage) await state.readStorage();
        return structuredClone(data);
      },
      async set(value) {
        state.writes += 1;
        if (state.writeStorage) await state.writeStorage(value);
        Object.assign(data, value);
      }
    } },
    declarativeNetRequest: {
      async getDynamicRules() {
        state.reads += 1;
        if (state.readRules) await state.readRules();
        return structuredClone(state.rules);
      },
      async updateDynamicRules(update) {
        state.updates += 1;
        if (state.updateRules) await state.updateRules(update);
        state.rules = state.rules.filter((rule) => !update.removeRuleIds.includes(rule.id));
        state.rules.push(...structuredClone(update.addRules));
      }
    }
  };
  const controller = createBlockingController();
  t.after(() => { delete globalThis.chrome; });
  return { data, state, controller, request: (message, sender = popup) => controller.handle(message, sender) };
}

test("fresh install saves false, removes owned rules, and retains unrelated keys/rules", async (t) => {
  const f = fixture(t, {}, [unrelated, ...createBlockingRules()]);
  assert.deepEqual(await f.controller.initialize(true), { ok: true, blockingEnabled: false });
  assert.deepEqual(f.data, { unrelatedKey: "preserve", blockingEnabled: false });
  assert.deepEqual(f.state.rules, [unrelated]);
});

test("complete legacy rules migrate ON without unnecessary DNR writes", async (t) => {
  const f = fixture(t, {}, [unrelated, ...createBlockingRules()]);
  assert.deepEqual(await f.request(get), { ok: true, blockingEnabled: true });
  assert.equal(f.data.blockingEnabled, true);
  assert.equal(f.state.updates, 0);
  await f.controller.initialize();
  assert.equal(f.state.writes, 1);
});

test("missing preference and no owned rules migrate OFF", async (t) => {
  const f = fixture(t, {}, [unrelated]);
  assert.deepEqual(await f.request(get), { ok: true, blockingEnabled: false });
  assert.equal(f.state.updates, 0);
});

test("partial legacy rules and invalid preference correct to OFF", async (t) => {
  const f = fixture(t, {}, [unrelated, createBlockingRules()[0]]);
  t.mock.method(console, "warn", () => {});
  assert.deepEqual(await f.request(get), { ok: true, blockingEnabled: false });
  assert.deepEqual(f.state.rules, [unrelated]);
  f.data.blockingEnabled = "false";
  f.state.rules = createBlockingRules();
  assert.deepEqual(await f.request(get), { ok: true, blockingEnabled: false });
  assert.equal(f.data.blockingEnabled, false);
});

test("saved preferences survive initialization and new controller/worker instances", async (t) => {
  const f = fixture(t, { blockingEnabled: true });
  assert.deepEqual(await f.controller.initialize(true), { ok: true, blockingEnabled: true });
  assert.equal(f.state.updates, 1);
  assert.deepEqual(await createBlockingController().handle(get, popup), { ok: true, blockingEnabled: true });
  assert.equal(f.state.updates, 1);
  await f.request(set(false));
  assert.deepEqual(await createBlockingController().initialize(), { ok: true, blockingEnabled: false });
  assert.equal(f.state.updates, 2);
});

test("SET verifies rules before saving, repeated SET/GET avoid redundant writes", async (t) => {
  const f = fixture(t, { blockingEnabled: false }, [unrelated]);
  f.state.writeStorage = async ({ blockingEnabled }) => {
    assert.equal(classifyBlockingRules(f.state.rules), blockingEnabled ? "on" : "off");
  };
  assert.deepEqual(await f.request(set(true)), { ok: true, blockingEnabled: true });
  await f.request(set(true));
  await f.request(get);
  assert.equal(f.state.updates, 1);
  assert.equal(f.state.writes, 1);
  await f.request(set(false));
  assert.deepEqual(f.state.rules, [unrelated]);
  assert.equal(f.data.blockingEnabled, false);
});

test("GET repairs drift in both directions without touching unrelated rules", async (t) => {
  const f = fixture(t, { blockingEnabled: true }, [unrelated]);
  await f.request(get);
  f.state.rules.pop();
  assert.deepEqual(await f.request(get), { ok: true, blockingEnabled: true });
  assert.equal(f.state.rules.length, 6);
  f.data.blockingEnabled = false;
  await f.request(get);
  assert.deepEqual(f.state.rules, [unrelated]);
});

test("concurrent operations are serialized and later operations read durable state", async (t) => {
  const f = fixture(t, { blockingEnabled: false });
  let release;
  let reached;
  const firstUpdate = new Promise((resolve) => { reached = resolve; });
  f.state.updateRules = () => new Promise((resolve) => { release = resolve; reached(); });
  const first = f.request(set(true));
  const second = f.request(set(false));
  const third = f.request(get);
  await firstUpdate;
  assert.equal(f.state.updates, 1);
  f.state.updateRules = undefined;
  release();
  assert.deepEqual(await Promise.all([first, second, third]), [
    { ok: true, blockingEnabled: true }, { ok: true, blockingEnabled: false }, { ok: true, blockingEnabled: false }
  ]);
  assert.equal(f.state.updates, 2);
});

test("DNR rejection preserves preference and queue retries successfully", async (t) => {
  const f = fixture(t, { blockingEnabled: false });
  f.state.updateRules = () => { throw new Error("injected DNR failure"); };
  const result = await f.request(set(true));
  assert.equal(result.ok, false);
  assert.equal(result.actualState, "off");
  assert.equal(f.data.blockingEnabled, false);
  assert.equal(f.state.writes, 0);
  f.state.updateRules = undefined;
  assert.equal((await f.request(set(true))).ok, true);
});

test("storage failure after mutation rolls rules back and never claims success", async (t) => {
  const f = fixture(t, { blockingEnabled: false }, [unrelated]);
  f.state.writeStorage = () => { throw new Error("injected storage failure"); };
  assert.equal((await f.request(set(true))).ok, false);
  assert.equal(f.state.updates, 2);
  assert.deepEqual(f.state.rules, [unrelated]);
  assert.equal(f.data.blockingEnabled, false);
  f.state.writeStorage = undefined;
  assert.equal((await f.request(set(true))).ok, true);
});

test("storage that changes before rejection is restored with the previous rules", async (t) => {
  const f = fixture(t, { blockingEnabled: false });
  f.state.writeStorage = ({ blockingEnabled }) => {
    if (blockingEnabled) { f.data.blockingEnabled = true; throw new Error("write changed before rejection"); }
  };
  const result = await f.request(set(true));
  assert.equal(result.ok, false);
  assert.equal(result.actualState, "off");
  assert.equal(f.data.blockingEnabled, false);
});

test("post-mutation verification failure restores previous rules", async (t) => {
  const f = fixture(t, { blockingEnabled: false });
  f.state.readRules = () => { if (f.state.updates === 1) throw new Error("injected verification failure"); };
  const result = await f.request(set(true));
  assert.equal(result.ok, false);
  assert.equal(result.actualState, "off");
  assert.equal(f.state.updates, 2);
  assert.equal(f.state.writes, 0);
});

test("failed rollback reports actual ON with an error; GET later repairs durable OFF", async (t) => {
  const f = fixture(t, { blockingEnabled: false });
  t.mock.method(console, "warn", () => {});
  f.state.writeStorage = () => { throw new Error("storage unavailable"); };
  f.state.updateRules = () => { if (f.state.updates > 1) throw new Error("rollback unavailable"); };
  const result = await f.request(set(true));
  assert.equal(result.ok, false);
  assert.equal(result.actualState, "on");
  f.state.writeStorage = undefined;
  f.state.updateRules = undefined;
  assert.deepEqual(await f.request(get), { ok: true, blockingEnabled: false });
});

test("unavailable APIs report unknown and initialization can retry", async (t) => {
  const f = fixture(t);
  f.state.readRules = () => { throw new Error("DNR unavailable"); };
  const result = await f.controller.initialize();
  assert.equal(result.ok, false);
  assert.equal(result.actualState, "unknown");
  f.state.readRules = undefined;
  assert.equal((await f.request(get)).ok, true);
});

test("failed migration storage write does not change legacy rules and can retry", async (t) => {
  const f = fixture(t, {}, createBlockingRules());
  f.state.writeStorage = () => { throw new Error("storage unavailable"); };
  const result = await f.controller.initialize();
  assert.equal(result.ok, false);
  assert.equal(result.actualState, "on");
  assert.equal(f.state.updates, 0);
  assert.equal(Object.hasOwn(f.data, "blockingEnabled"), false);
  f.state.writeStorage = undefined;
  assert.deepEqual(await f.request(get), { ok: true, blockingEnabled: true });
});

test("storage read failure prevents a SET mutation and a later request recovers", async (t) => {
  const f = fixture(t, { blockingEnabled: false });
  f.state.readStorage = () => { throw new Error("storage unavailable"); };
  assert.equal((await f.request(set(true))).ok, false);
  assert.equal(f.state.updates, 0);
  assert.equal(f.state.writes, 0);
  f.state.readStorage = undefined;
  assert.equal((await f.request(get)).blockingEnabled, false);
});

test("verification detects incorrect rules even when DNR mutation resolves", async (t) => {
  const f = fixture(t, { blockingEnabled: false });
  f.state.readRules = () => { if (f.state.updates === 1) f.state.rules = f.state.rules.slice(1); };
  const result = await f.request(set(true));
  assert.equal(result.ok, false);
  assert.equal(result.actualState, "off");
  assert.equal(f.state.writes, 0);
});

test("unrepairable partial rules report inconsistent, not a false confirmed Boolean", async (t) => {
  const f = fixture(t, { blockingEnabled: true }, createBlockingRules().slice(1));
  f.state.updateRules = () => { throw new Error("repair unavailable"); };
  const result = await f.request(get);
  assert.equal(result.ok, false);
  assert.equal(result.actualState, "inconsistent");
  assert.equal(f.data.blockingEnabled, true);
});

test("malformed messages and non-popup senders cannot change rules or storage", async (t) => {
  const f = fixture(t, { blockingEnabled: false });
  for (const enabled of ["true", 1, null, undefined]) assert.equal((await f.request(set(enabled))).ok, false);
  for (const sender of [{ id: "other", url: popup.url },
    { id: popup.id, url: "https://example.org/", tab: { id: 3 } },
    { ...popup, tab: { id: 3 } }, { id: popup.id }]) {
    assert.equal((await f.request(set(true), sender)).ok, false);
  }
  assert.equal(f.state.updates, 0);
  assert.equal(f.state.writes, 0);
});

test("worker registers synchronous listeners, dispatches async once, and ignores unrelated messages", async (t) => {
  const f = fixture(t, { blockingEnabled: true });
  f.data.extractionEnabled = false;
  chrome.storage.session = { async get() { return {}; }, async setAccessLevel() {}, async remove() {} };
  const navigationListeners = {};
  chrome.webNavigation = Object.fromEntries([
    "onBeforeNavigate", "onCommitted", "onHistoryStateUpdated", "onReferenceFragmentUpdated", "onErrorOccurred"
  ].map((name) => [name, { addListener(callback) { navigationListeners[name] = callback; } }]));
  const tabListeners = {};
  chrome.windows = { onFocusChanged: { addListener() {} } };
  chrome.tabs = Object.fromEntries(["onRemoved", "onReplaced", "onActivated", "onAttached", "onDetached"]
    .map((name) => [name, { addListener(callback) { tabListeners[name] = callback; } }]));
  const permissionListeners = {};
  chrome.permissions = Object.fromEntries(["onAdded", "onRemoved"]
    .map((name) => [name, { addListener(callback) { permissionListeners[name] = callback; } }]));
  chrome.runtime.getContexts = async () => [{ contextType: "SIDE_PANEL", documentId: "panel-doc",
    documentUrl: "chrome-extension://eclipse/sidepanel/sidepanel.html", windowId: 42 }];
  chrome.alarms = { onAlarm: { addListener() {} }, async create() {}, async clear() {} };
  chrome.runtime.connectNative = () => ({ onMessage: { addListener() {} }, onDisconnect: { addListener() {} } });
  const listeners = {};
  for (const name of ["onInstalled", "onStartup", "onMessage"]) {
    chrome.runtime[name] = { addListener(callback) { listeners[name] = callback; } };
  }
  await import("../../apps/chrome-extension/background.js?blocking-state-events");
  assert.deepEqual(Object.keys(listeners), ["onInstalled", "onStartup", "onMessage"]);
  assert.equal(Object.keys(navigationListeners).length, 5);
  assert.equal(Object.keys(tabListeners).length, 5);
  assert.equal(Object.keys(permissionListeners).length, 2);
  assert.equal(globalThis.eclipseBlocking, undefined);
  assert.equal(listeners.onMessage({ type: "OTHER" }, popup, () => assert.fail()), undefined);
  let count = 0;
  const result = await new Promise((resolve) => {
    const keptOpen = listeners.onMessage(get, popup, (response) => { count += 1; resolve(response); });
    assert.equal(keptOpen, true);
  });
  assert.deepEqual(result, { ok: true, blockingEnabled: true });
  assert.equal(count, 1);
  const extractionState = await new Promise((resolve) => listeners.onMessage({ type: "GET_EXTRACTION_STATE" }, popup, resolve));
  assert.deepEqual(extractionState, { ok: true, extractionEnabled: false });
  assert.equal(f.data.blockingEnabled, true);
  let closedPopupReplies = 0;
  await new Promise((resolve) => listeners.onMessage(get, popup, () => {
    closedPopupReplies += 1;
    resolve();
    throw new Error("popup closed");
  }));
  assert.equal(closedPopupReplies, 1);
  listeners.onInstalled({ reason: "update" });
  listeners.onStartup();
  // A subsequent message waits behind lifecycle work in the same queue.
  await new Promise((resolve) => listeners.onMessage(get, popup, resolve));
  await new Promise((resolve) => listeners.onMessage({ type: "GET_EXTRACTION_STATE" }, popup, resolve));
  assert.equal(f.state.updates, 1);
  assert.equal(f.data.blockingEnabled, true);
});
