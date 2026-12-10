import assert from "node:assert/strict";
import test from "node:test";
import { createHash, webcrypto } from "node:crypto";
import { createExtractionController } from "../../apps/chrome-extension/extraction/cache.js";

const panelBaseURL = "chrome-extension://eclipse/sidepanel/sidepanel.html";
const panelURL = `${panelBaseURL}?windowId=42&panelInstance=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa`;
const panel = { id: "eclipse", url: panelURL, documentId: "panel-doc", documentLifecycle: "active" };
const popup = { id: "eclipse", url: "chrome-extension://eclipse/popup/popup.html" };
const request = { type: "GET_ACTIVE_TAB_EXTRACTION", windowId: 42 };
const source = "https://example.test/article?synthetic=one#section";
const hash = (url) => createHash("sha256").update(url).digest("hex");
const data = (url = source, changes = {}) => ({
  url: globalThis.EclipseExtraction.sanitizeURL(url), title: "Synthetic title",
  metaDescription: "Synthetic publisher description", headings: ["Synthetic heading"],
  searchQuery: null, searchProvider: null, capturedAt: "2026-11-26T20:00:00.000Z", ...changes
});

function fixture(t) {
  const originalChrome = Object.getOwnPropertyDescriptor(globalThis, "chrome");
  const originalCrypto = Object.getOwnPropertyDescriptor(globalThis, "crypto");
  if (!globalThis.crypto) Object.defineProperty(globalThis, "crypto", { value: webcrypto, configurable: true });
  const state = {
    local: { extractionEnabled: true, blockingEnabled: true }, session: {},
    tabs: [{ id: 1, windowId: 42, active: true }], frames: new Map(), calls: [], hooks: {},
    contexts: [{ contextType: "SIDE_PANEL", documentId: panel.documentId, documentUrl: panelURL, windowId: 42 }], access: true
  };
  const area = (name) => ({
    async get(keys) {
      state.calls.push({ api: `${name}.get`, keys });
      await state.hooks[`${name}Get`]?.(keys);
      if (keys === null) return structuredClone(state[name]);
      const requested = typeof keys === "string" ? [keys] : Array.isArray(keys) ? keys : Object.keys(keys);
      return structuredClone(Object.fromEntries(requested.filter((key) => Object.hasOwn(state[name], key)).map((key) => [key, state[name][key]])));
    },
    async set(value) { state.calls.push({ api: `${name}.set`, value }); Object.assign(state[name], structuredClone(value)); },
    async remove(keys) {
      state.calls.push({ api: `${name}.remove`, keys });
      for (const key of typeof keys === "string" ? [keys] : keys) delete state[name][key];
    },
    async setAccessLevel(value) { state.calls.push({ api: `${name}.setAccessLevel`, value }); }
  });
  globalThis.chrome = {
    runtime: {
      id: "eclipse", getURL: (path) => `chrome-extension://eclipse/${path}`,
      async getContexts(filter) {
        state.calls.push({ api: "getContexts", filter });
        assert.deepEqual(filter.contextTypes, ["SIDE_PANEL"]);
        assert.equal(filter.documentUrls.length, 1);
        if (filter.documentIds) assert.equal(filter.documentIds.length, 1);
        await state.hooks.contexts?.();
        return structuredClone(state.contexts);
      }
    },
    storage: { local: area("local"), session: area("session") },
    permissions: {
      async contains(query) {
        state.calls.push({ api: "permissions.contains", query });
        await state.hooks.access?.(query);
        return state.access;
      }
    },
    tabs: {
      async query(query) {
        state.calls.push({ api: "tabs.query", query });
        await state.hooks.query?.(query);
        if (Object.keys(query).length === 0) return state.tabs.map(({ id }) => ({ id }));
        assert.deepEqual(query, { active: true, windowId: 42 });
        return structuredClone(state.tabs.filter((tab) => tab.active && tab.windowId === query.windowId));
      },
      async sendMessage(tabId, message, options) {
        state.calls.push({ api: "sendMessage", tabId, message, options });
        assert.equal(message.type, "STOP_EXTRACTION", "reads must not force capture");
        return { ok: true };
      }
    },
    webNavigation: {
      async getFrame(details) {
        state.calls.push({ api: "getFrame", details });
        assert.equal(details.frameId, 0);
        await state.hooks.frame?.(details);
        return structuredClone(state.frames.get(details.tabId) ?? null);
      }
    }
  };
  t.after(() => {
    if (originalChrome) Object.defineProperty(globalThis, "chrome", originalChrome); else delete globalThis.chrome;
    if (originalCrypto) Object.defineProperty(globalThis, "crypto", originalCrypto); else delete globalThis.crypto;
  });
  const controller = createExtractionController();
  function seed(tabId = 1, url = source, changes = {}) {
    const documentId = `document-${tabId}`;
    const generation = `generation-${tabId}`;
    state.frames.set(tabId, { documentId, documentLifecycle: "active", url });
    state.session[`pageNavigation:${tabId}`] = { documentId, generation, routeKey: hash(url), pending: false, updatedAt: 1 };
    state.session[`pageSnapshot:${tabId}`] = { tabId, documentId, frameId: 0, generation, data: data(url, changes) };
    return state.session[`pageSnapshot:${tabId}`];
  }
  seed();
  return { state, controller, seed, read: (message = request, sender = panel) => controller.handle(message, sender) };
}

function noData(response, status) {
  assert.equal(response.ok, true);
  assert.equal(response.windowId, 42);
  assert.equal(response.data, null);
  if (status) assert.equal(response.status, status);
  else assert.ok(["disabled", "loading", "unavailable", "no_snapshot", "no_active_tab"].includes(response.status));
  assert.deepEqual(Object.keys(response).sort(), ["data", "ok", "status", "tabId", "windowId"]);
}
function error(response) { assert.deepEqual(response, { ok: false, error: "VIEW_UNAVAILABLE" }); }
function readOnly(state) {
  assert.equal(state.calls.some(({ api }) => /\.(set|remove|setAccessLevel)$/.test(api) || api === "sendMessage"), false);
  assert.equal(state.calls.some(({ api, keys }) => api === "session.get" && keys === null), false);
  for (const { api, keys } of state.calls) {
    if (api !== "session.get") continue;
    const requested = typeof keys === "string" ? [keys] : keys;
    assert.ok(requested.every((key) => ["extractionOptOutPending", "pageSnapshot:1", "pageNavigation:1"].includes(key)));
  }
}
function pauseOnce(state, hook, predicate = () => true) {
  let release;
  let entered;
  const waiting = new Promise((resolve) => { entered = resolve; });
  const blocked = new Promise((resolve) => { release = resolve; });
  state.hooks[hook] = async (...args) => {
    if (!predicate(...args)) return;
    delete state.hooks[hook];
    entered();
    await blocked;
  };
  return { waiting, release };
}

test("first panel read in a new worker returns only the seven metadata fields without writes or global scans", async (t) => {
  const f = fixture(t);
  f.state.session["pageSnapshot:99"] = { excerpt: "legacy unrelated sentinel" };
  const before = structuredClone({ local: f.state.local, session: f.state.session });
  const result = await f.read();
  assert.deepEqual(result, { ok: true, windowId: 42, tabId: 1, status: "ready", data: data() });
  assert.deepEqual(Object.keys(result.data).sort(), ["capturedAt", "headings", "metaDescription", "searchProvider", "searchQuery", "title", "url"]);
  assert.ok(f.state.calls.some(({ api }) => api === "getContexts"));
  assert.deepEqual({ local: f.state.local, session: f.state.session }, before);
  readOnly(f.state);
});

test("valid session snapshot survives controller suspension and reopening without capture", async (t) => {
  const f = fixture(t);
  assert.equal((await f.read()).status, "ready");
  const restarted = createExtractionController();
  assert.deepEqual(await restarted.handle(request, panel), await f.read());
  readOnly(f.state);
});

for (const contextWindow of [42, -1]) {
  test(`native bound panel works without optional sender document ID with context window ${contextWindow}`, async (t) => {
    const f = fixture(t);
    f.state.contexts[0].windowId = contextWindow;
    const sender = { ...panel };
    delete sender.documentId;
    const result = await f.read(request, sender);
    assert.equal(result.status, "ready");
    assert.deepEqual(result.data, data());
    const filter = f.state.calls.find(({ api }) => api === "getContexts").filter;
    assert.deepEqual(filter, { contextTypes: ["SIDE_PANEL"], documentUrls: [panelURL] });
    readOnly(f.state);
  });
}

test("two native panels with unassociated contexts stay bound to their own initial URL and window", async (t) => {
  const f = fixture(t);
  const secondURL = `${panelBaseURL}?windowId=43&panelInstance=bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb`;
  f.state.contexts = [{ ...f.state.contexts[0], windowId: -1 }, {
    contextType: "SIDE_PANEL", documentId: "other-panel", documentUrl: secondURL, windowId: -1
  }];
  f.state.tabs.push({ id: 2, windowId: 43, active: true });
  f.seed(2, "https://example.test/other-window", { title: "Other window metadata" });
  chrome.tabs.query = async (query) => {
    assert.equal(query.active, true);
    assert.deepEqual(Object.keys(query).sort(), ["active", "windowId"]);
    assert.ok([42, 43].includes(query.windowId));
    f.state.calls.push({ api: "tabs.query", query });
    return structuredClone(f.state.tabs.filter((tab) => tab.active && tab.windowId === query.windowId));
  };
  const firstSender = { ...panel, documentId: undefined };
  const secondSender = { ...firstSender, url: secondURL };
  assert.equal((await f.read(request, firstSender)).data.title, "Synthetic title");
  const second = await f.read({ ...request, windowId: 43 }, secondSender);
  assert.equal(second.data.title, "Other window metadata");
  assert.equal(second.windowId, 43);
  const queries = f.state.calls.filter(({ api }) => api === "tabs.query").length;
  error(await f.read({ ...request, windowId: 43 }, firstSender));
  error(await f.read(request, secondSender));
  assert.equal(f.state.calls.filter(({ api }) => api === "tabs.query").length, queries, "cross-window claims must fail before tab lookup");
});

test("duplicate matching native contexts are rejected instead of selecting the first panel", async (t) => {
  const f = fixture(t);
  f.state.contexts.push({ ...f.state.contexts[0], documentId: "duplicate-panel" });
  error(await f.read(request, { ...panel, documentId: undefined }));
  assert.equal(f.state.calls.some(({ api }) => api === "session.get"), false);
});

for (const windowId of [-2, undefined, null]) {
  test(`native context window ${windowId} is not treated as an unknown-window wildcard`, async (t) => {
    const f = fixture(t);
    f.state.contexts[0].windowId = windowId;
    error(await f.read());
  });
}

for (const suffix of ["", "?windowId=42", "?windowId=42&panelInstance=not-a-uuid",
  "?windowId=042&panelInstance=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
  "?windowId=42&panelInstance=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa&windowId=42",
  "?windowId=42&panelInstance=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa#unexpected"]) {
  test(`unbound or malformed native panel document is rejected: ${suffix || "base path"}`, async (t) => {
    const f = fixture(t);
    const url = panelBaseURL + suffix;
    f.state.contexts[0].documentUrl = url;
    error(await f.read(request, { ...panel, url }));
    assert.equal(f.state.calls.some(({ api }) => api === "session.get"), false);
  });
}

test("a valid still-open document cannot disclose cached metadata after website access is withheld", async (t) => {
  const f = fixture(t);
  f.state.access = false;
  noData(await f.read(), "unavailable");
  assert.ok(f.state.calls.some(({ api, query }) => api === "permissions.contains" && query.origins[0] === "https://example.test/*"));
  readOnly(f.state);
});

test("website access is rechecked after cache/frame awaits without adding permissions or reading page values", async (t) => {
  const f = fixture(t);
  let checks = 0;
  f.state.hooks.access = () => { if (++checks === 2) f.state.access = false; };
  noData(await f.read(), "unavailable");
  assert.equal(checks, 2);
  readOnly(f.state);
});

test("permission event invalidates an in-flight read even if access is removed then restored", async (t) => {
  const f = fixture(t);
  const gate = pauseOnce(f.state, "sessionGet", (keys) => Array.isArray(keys) && keys.includes("pageSnapshot:1"));
  const pending = f.read();
  await gate.waiting;
  f.controller.invalidateAccess();
  gate.release();
  noData(await pending);
});

test("only movement of the selected tab invalidates its pending view", async (t) => {
  const f = fixture(t);
  let gate = pauseOnce(f.state, "sessionGet", (keys) => Array.isArray(keys) && keys.includes("pageSnapshot:1"));
  let pending = f.read();
  await gate.waiting;
  f.controller.invalidateTabView(2);
  gate.release();
  assert.equal((await pending).status, "ready");
  gate = pauseOnce(f.state, "sessionGet", (keys) => Array.isArray(keys) && keys.includes("pageSnapshot:1"));
  pending = f.read();
  await gate.waiting;
  f.controller.invalidateTabView(1);
  gate.release();
  noData(await pending);
});

test("permission-check errors fail closed with no private error details", async (t) => {
  const f = fixture(t);
  f.state.hooks.access = () => { throw new Error("synthetic private failure"); };
  error(await f.read());
  readOnly(f.state);
});

test("localhost grants are queried by scheme/hostname without invalid match-pattern ports", async (t) => {
  const f = fixture(t);
  f.seed(1, "http://127.0.0.1:8765/p4/robotics");
  assert.equal((await f.read()).status, "ready");
  assert.ok(f.state.calls.filter(({ api }) => api === "permissions.contains").every(({ query }) => query.origins[0] === "http://127.0.0.1/*"));
});

for (const url of ["https://chromewebstore.google.com/detail/synthetic", "https://chrome.google.com/webstore/detail/synthetic"]) {
  test(`browser-restricted store cannot use even a synthetic matching cached record: ${url}`, async (t) => {
    const f = fixture(t);
    f.seed(1, url);
    noData(await f.read(), "unavailable");
    readOnly(f.state);
  });
}

test("same URL in distinct tabs/documents stays independently associated with the active tab", async (t) => {
  const f = fixture(t);
  f.seed(2, source, { title: "Second document" });
  f.state.tabs.push({ id: 2, active: false, windowId: 42 });
  assert.equal((await f.read()).data.title, "Synthetic title");
  f.state.tabs[0].active = false;
  f.state.tabs[1].active = true;
  const result = await f.read();
  assert.equal(result.tabId, 2);
  assert.equal(result.data.title, "Second document");
});

test("recognized search read validates against raw route but returns sanitized URL", async (t) => {
  const f = fixture(t);
  f.seed(1, "https://www.google.com/search?q=synthetic+robot#results", { searchQuery: "synthetic robot", searchProvider: "Google" });
  const result = await f.read();
  assert.equal(result.status, "ready");
  assert.equal(result.data.url, "https://www.google.com/search");
  assert.equal(result.data.searchQuery, "synthetic robot");
});

test("own-window active query never substitutes another window's active tab", async (t) => {
  const f = fixture(t);
  f.seed(2, source, { title: "Other window sentinel" });
  f.state.tabs.unshift({ id: 2, active: true, windowId: 43 });
  const result = await f.read();
  assert.equal(result.tabId, 1);
  assert.equal(result.data.title, "Synthetic title");
});
test("valid empty metadata remains a ready snapshot", async (t) => {
  const f = fixture(t);
  f.seed(1, source, { title: "", metaDescription: null, headings: [] });
  const result = await f.read();
  assert.equal(result.status, "ready");
  assert.deepEqual(result.data, data(source, { title: "", metaDescription: null, headings: [] }));
});
test("blocking preference alone does not hide metadata from an already loaded eligible page", async (t) => {
  const f = fixture(t);
  f.seed(1, "https://www.youtube.com/watch?synthetic=loaded");
  assert.equal(f.state.local.blockingEnabled, true);
  assert.equal((await f.read()).status, "ready");
  readOnly(f.state);
});

const invalidRecords = [
  ["pending navigation", (f) => { f.state.session["pageNavigation:1"].pending = true; }, "loading"],
  ["missing snapshot", (f) => { delete f.state.session["pageSnapshot:1"]; }, "no_snapshot"],
  ["missing navigation", (f) => { delete f.state.session["pageNavigation:1"]; }],
  ["snapshot tab mismatch", (f) => { f.state.session["pageSnapshot:1"].tabId = 2; }],
  ["snapshot document mismatch", (f) => { f.state.session["pageSnapshot:1"].documentId = "old-document"; }],
  ["navigation document mismatch", (f) => { f.state.session["pageNavigation:1"].documentId = "old-document"; }],
  ["snapshot generation mismatch", (f) => { f.state.session["pageSnapshot:1"].generation = "old-generation"; }],
  ["iframe snapshot", (f) => { f.state.session["pageSnapshot:1"].frameId = 1; }],
  ["legacy excerpt", (f) => { Object.assign(f.state.session["pageSnapshot:1"].data, { excerpt: "legacy body", wordCount: 2 }); }],
  ["missing metadata description", (f) => { delete f.state.session["pageSnapshot:1"].data.metaDescription; }],
  ["extra payload field", (f) => { f.state.session["pageSnapshot:1"].data.secret = "synthetic sentinel"; }],
  ["oversized field", (f) => { f.state.session["pageSnapshot:1"].data.title = "t".repeat(201); }],
  ["oversized record", (f) => { f.state.session["pageSnapshot:1"].extra = "x".repeat(49 * 1024); }],
  ["new document at same URL", (f) => { f.state.frames.get(1).documentId = "reloaded-document"; }],
  ["query changed with same sanitized URL", (f) => { f.state.frames.get(1).url = source.replace("one", "two"); }],
  ["fragment changed with same sanitized URL", (f) => { f.state.frames.get(1).url = source.replace("section", "different"); }]
];
for (const [name, change, status] of invalidRecords) {
  test(`panel read does not disclose ${name}`, async (t) => {
    const f = fixture(t);
    change(f);
    noData(await f.read(), status);
    readOnly(f.state);
  });
}

for (const setting of [false, undefined, "true"]) {
  test(`panel read is disabled for extraction preference ${JSON.stringify(setting)} without initializing settings`, async (t) => {
    const f = fixture(t);
    if (setting === undefined) delete f.state.local.extractionEnabled;
    else f.state.local.extractionEnabled = setting;
    noData(await f.read(), "disabled");
    readOnly(f.state);
  });
}
test("pending opt-out blocks reads without doing cleanup in the read path", async (t) => {
  const f = fixture(t);
  f.state.session.extractionOptOutPending = true;
  noData(await f.read());
  readOnly(f.state);
});
test("no active tab has an honest null-tab view", async (t) => {
  const f = fixture(t);
  f.state.tabs = [];
  const result = await f.read();
  noData(result, "no_active_tab");
  assert.equal(result.tabId, null);
});
for (const url of ["chrome://extensions/", "chrome-extension://eclipse/pages/blocked.html", "https://chromewebstore.google.com/detail/synthetic"]) {
  test(`restricted page has no cached metadata: ${url}`, async (t) => {
    const f = fixture(t);
    f.state.frames.get(1).url = url;
    noData(await f.read());
  });
}
test("denied or unverified document never uses tab URL/title as fallback", async (t) => {
  const f = fixture(t);
  f.state.frames.delete(1);
  Object.assign(f.state.tabs[0], { url: source, title: "Do not use fallback" });
  noData(await f.read(), "unavailable");
});

for (const [name, change] of [
  ["generation changed during snapshot await", (f) => { f.state.session["pageNavigation:1"].generation = "new-generation"; }],
  ["active tab changed during snapshot await", (f) => { f.state.tabs = [{ id: 2, windowId: 42, active: true }]; f.seed(2); }],
  ["tab moved out of owning window", (f) => { f.state.tabs[0].windowId = 43; }],
  ["route changed during snapshot await", (f) => { f.state.frames.get(1).url += "changed"; }],
  ["consent changed during snapshot await", (f) => { f.state.local.extractionEnabled = false; }]
]) {
  test(name, async (t) => {
    const f = fixture(t);
    const gate = pauseOnce(f.state, "sessionGet", (keys) => (typeof keys === "string" ? [keys] : keys ?? []).includes("pageSnapshot:1"));
    const pending = f.read();
    await gate.waiting;
    change(f);
    gate.release();
    noData(await pending);
  });
}
test("navigation invalidates an in-flight queued read synchronously", async (t) => {
  const f = fixture(t);
  const gate = pauseOnce(f.state, "frame");
  const pending = f.read();
  await gate.waiting;
  const navigation = f.controller.navigate("before", { tabId: 1, frameId: 0, documentId: "next-document", url: source });
  gate.release();
  noData(await pending);
  assert.equal((await navigation).ok, true);
});
test("tab removal invalidates a read before queued cleanup", async (t) => {
  const f = fixture(t);
  const gate = pauseOnce(f.state, "frame");
  const pending = f.read();
  await gate.waiting;
  const removal = f.controller.removeTab(1);
  gate.release();
  noData(await pending);
  await removal;
});
test("own-window invalidation token rejects an in-flight old selection", async (t) => {
  const f = fixture(t);
  const gate = pauseOnce(f.state, "frame");
  const pending = f.read();
  await gate.waiting;
  f.controller.invalidateWindow(42);
  gate.release();
  noData(await pending);
});
test("popup opt-out invalidates in-flight read synchronously and then clears snapshots", async (t) => {
  const f = fixture(t);
  const gate = pauseOnce(f.state, "frame");
  const pending = f.read();
  await gate.waiting;
  const off = f.controller.handle({ type: "SET_EXTRACTION_ENABLED", enabled: false }, popup);
  gate.release();
  noData(await pending);
  assert.deepEqual(await off, { ok: true, extractionEnabled: false });
  assert.equal(f.state.local.extractionEnabled, false);
  assert.equal(Object.keys(f.state.session).some((key) => key.startsWith("pageSnapshot:")), false);
  assert.ok(f.state.calls.some(({ api, message }) => api === "sendMessage" && message.type === "STOP_EXTRACTION"));
});

for (const [name, sender] of [
  ["foreign extension", { ...panel, id: "external" }],
  ["webpage", { ...panel, url: source }],
  ["unexpected extension path", { ...panel, url: "chrome-extension://eclipse/popup/popup.html" }],
  ["panel URL suffix", { ...panel, url: `${panelURL}?unexpected=1` }],
  ["content script", { ...panel, tab: { id: 1 }, frameId: 0 }],
  ["missing bound document URL", { id: "eclipse", url: panelBaseURL }],
  ["invalid supplied document identity", { ...panel, documentId: "" }],
  ["inactive document", { ...panel, documentLifecycle: "cached" }]
]) {
  test(`panel reader refuses ${name}`, async (t) => {
    const f = fixture(t);
    error(await f.read(request, sender));
    assert.equal(f.state.calls.some(({ api }) => api === "session.get"), false);
  });
}
for (const message of [null, [], { type: request.type }, { ...request, windowId: -1 }, { ...request, windowId: 42.5 }, { ...request, windowId: "42" }, { ...request, tabId: 1 }, { ...request, payload: {} }]) {
  test(`panel reader refuses malformed request ${JSON.stringify(message)}`, async (t) => {
    const f = fixture(t);
    const response = await f.read(message);
    if (message === null || Array.isArray(message)) {
      assert.equal(response.ok, false);
      assert.equal(typeof response.error, "string");
      assert.ok(response.error.length > 0 && response.error.length < 300);
      assert.deepEqual(Object.keys(response).sort(), ["error", "ok"]);
    } else error(response);
    assert.equal(f.state.calls.some(({ api }) => api === "session.get"), false);
  });
}
for (const [name, change] of [
  ["different window", (context) => { context.windowId = 43; }],
  ["different document", (context) => { context.documentId = "other-panel"; }],
  ["different URL", (context) => { context.documentUrl = "chrome-extension://eclipse/popup/popup.html"; }],
  ["not side panel", (context) => { context.contextType = "POPUP"; }]
]) {
  test(`runtime context verification refuses ${name}`, async (t) => {
    const f = fixture(t);
    change(f.state.contexts[0]);
    error(await f.read());
  });
}
test("missing runtime context is refused", async (t) => {
  const f = fixture(t);
  f.state.contexts = [];
  error(await f.read());
});
test("runtime context verification is mandatory, not an optional authorization fallback", async (t) => {
  const f = fixture(t);
  delete globalThis.chrome.runtime.getContexts;
  error(await f.read());
  assert.equal(f.state.calls.some(({ api }) => api === "session.get"), false);
});
test("frame API denial returns unavailable without exposing failure details", async (t) => {
  const f = fixture(t);
  f.state.hooks.frame = () => { throw new Error("synthetic private URL and metadata sentinel"); };
  noData(await f.read(), "unavailable");
});
for (const hook of ["localGet", "sessionGet", "query", "contexts"]) {
  test(`API failure in ${hook} returns a generic bounded error without internal details`, async (t) => {
    const f = fixture(t);
    f.state.hooks[hook] = () => { throw new Error("synthetic private URL and metadata sentinel"); };
    error(await f.read());
  });
}
