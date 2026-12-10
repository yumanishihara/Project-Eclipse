import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const root = new URL("../../apps/chrome-extension/sidepanel/", import.meta.url);
const source = readFileSync(new URL("sidepanel.js", root), "utf8");
const html = readFileSync(new URL("sidepanel.html", root), "utf8");
const css = readFileSync(new URL("sidepanel.css", root), "utf8");
const flush = async () => { for (let i = 0; i < 24; i += 1) await Promise.resolve(); };
const deferred = () => {
  let resolve;
  let reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
};
const data = (title = "Synthetic page", overrides = {}) => ({
  url: "https://example.com/robotics", title, metaDescription: "Synthetic description",
  headings: ["Robotics", "Actuators"], searchQuery: null, searchProvider: null,
  capturedAt: "2026-11-26T23:04:58.818Z", ...overrides
});
const ready = (title, tabId = 1, windowId = 10, overrides = {}) => ({
  ok: true, windowId, tabId, status: "ready", data: data(title), ...overrides
});
const disabled = (windowId = 10) => ({ ok: true, windowId, tabId: null, status: "disabled", data: null });
const panelBaseURL = "chrome-extension://eclipse/sidepanel/sidepanel.html";
const instance = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const boundURL = (windowId = 10) => `${panelBaseURL}?windowId=${windowId}&panelInstance=${instance}`;

class Event {
  listeners = new Set();
  addListener = (callback) => this.listeners.add(callback);
  removeListener = (callback) => this.listeners.delete(callback);
  emit(...args) { for (const callback of [...this.listeners]) callback(...args); }
}

class Node {
  children = [];
  value = "";
  events = new Map();
  constructor(tag = "div") { this.tagName = tag; }
  set textContent(value) { this.value = String(value); this.children = []; }
  get textContent() { return this.value + this.children.map((child) => child.textContent).join(""); }
  set innerHTML(_value) { throw new Error("Unsafe HTML insertion"); }
  append(...nodes) { this.children.push(...nodes); }
  replaceChildren(...nodes) { this.value = ""; this.children = [...nodes]; }
  addEventListener(type, callback) {
    if (!this.events.has(type)) this.events.set(type, new Set());
    this.events.get(type).add(callback);
  }
  removeEventListener(type, callback) { this.events.get(type)?.delete(callback); }
  emit(type, event = {}) { for (const callback of [...(this.events.get(type) ?? [])]) callback(event); }
}

function harness(options = {}) {
  const nodes = Object.fromEntries(["status", "metadata", "refresh"].map((key) => [key, new Node()]));
  const document = new Node();
  document.visibilityState = "visible";
  document.getElementById = (key) => nodes[key];
  document.createElement = (tag) => new Node(tag);
  const window = new Node();
  const timers = new Map();
  let nextTimer = 0;
  const requests = [];
  const queries = [];
  const events = [];
  const event = () => { const item = new Event(); events.push(item); return item; };
  const h = {
    nodes, document, window, timers, requests, queries, events, active: 1, own: 10,
    response: () => ready("Synthetic page"), query: null, getCurrent: null, currentCalls: 0, navigations: []
  };
  const boundWindow = options.own ?? 10;
  const chrome = {
    windows: {
      getCurrent: async () => {
        h.currentCalls += 1;
        assert.ok(events.every((item) => item.listeners.size === 1), "listeners registered before initialization");
        return h.getCurrent ? h.getCurrent() : { id: h.own };
      },
      onRemoved: event()
    },
    tabs: {
      query: async (filter) => {
        assert.deepEqual(JSON.parse(JSON.stringify(filter)), { active: true, windowId: boundWindow });
        queries.push(filter);
        return h.query ? h.query() : h.active === null ? [] : [{ id: h.active, windowId: boundWindow, active: true }];
      },
      onActivated: event(), onUpdated: event(), onRemoved: event(), onReplaced: event(),
      onAttached: event(), onDetached: event()
    },
    webNavigation: Object.fromEntries(["onBeforeNavigate", "onCommitted", "onHistoryStateUpdated",
      "onReferenceFragmentUpdated", "onErrorOccurred"].map((name) => [name, event()])),
    storage: { onChanged: event() },
    permissions: { onAdded: event(), onRemoved: event() },
    runtime: { getURL: (path) => `chrome-extension://eclipse/${path}`, sendMessage: async (request) => {
      assert.deepEqual(JSON.parse(JSON.stringify(request)), { type: "GET_ACTIVE_TAB_EXTRACTION", windowId: boundWindow });
      requests.push(request);
      return h.response();
    } }
  };
  h.chrome = chrome;
  Object.assign(h, options);
  h.location = { href: options.url ?? boundURL(boundWindow), replace(url) {
    h.navigations.push(url);
    if (options.navigate) options.navigate(url);
  } };
  vm.runInNewContext(source, {
    document, window, chrome, URL, location: h.location,
    crypto: options.crypto ?? { randomUUID: () => instance },
    setTimeout(callback, delay) {
      assert.equal(delay, 75);
      assert.equal(timers.size, 0, "only one coalescing timer");
      timers.set(++nextTimer, callback);
      return nextTimer;
    },
    clearTimeout: (timer) => timers.delete(timer)
  });
  h.tick = async () => {
    await flush();
    const work = [...timers.values()];
    timers.clear();
    for (const callback of work) callback();
    await flush();
  };
  h.activate = (tabId, windowId = boundWindow) => {
    if (windowId === boundWindow) h.active = tabId;
    chrome.tabs.onActivated.emit({ tabId, windowId });
  };
  h.change = (changes, area = "session") => chrome.storage.onChanged.emit(changes, area);
  h.assertEmpty = () => assert.equal(nodes.metadata.textContent, "");
  return h;
}

test("packaged semantic UI, local resources, responsive light/dark styles", () => {
  assert.match(html, /role="status"/);
  assert.match(html, /aria-live="polite"/);
  assert.match(html, /<button id="refresh" type="button">Refresh/);
  assert.match(html, /<script src="sidepanel.js" defer>/);
  assert.doesNotMatch(html, /https?:|\son\w+=|type="module"/);
  assert.match(css, /prefers-color-scheme: dark/);
  assert.match(css, /overflow-wrap: anywhere/);
  assert.match(css, /focus-visible/);
  assert.doesNotMatch(source, /innerHTML|insertAdjacentHTML|fetch\(|storage\.(session|local)\.(get|set)|lastFocused|setInterval/);
});

test("initial read renders seven fields as inert text with explicit UTC", async () => {
  const hostile = '<script>alert("synthetic")</script>';
  const h = harness({ response: () => ready(hostile, 1, 10, {
    data: data(hostile, { headings: ['<img src=x onerror="synthetic">'], searchQuery: "robotics", searchProvider: "Google" })
  }) });
  await h.tick();
  assert.equal(h.nodes.status.textContent, "Ready");
  assert.match(h.nodes.metadata.textContent, /<script>/);
  assert.match(h.nodes.metadata.textContent, /<img/);
  assert.match(h.nodes.metadata.textContent, /GoogleQueryrobotics/);
  assert.match(h.nodes.metadata.textContent, /Captured \(UTC\)2026-11-26T23:04:58.818Z/);
  const tags = (node) => [node.tagName, ...node.children.flatMap(tags)];
  assert.ok(!tags(h.nodes.metadata).some((tag) => ["script", "img", "a"].includes(tag)));
  assert.equal(h.requests.length, 1);
  assert.equal(h.currentCalls, 1, "bind once until focus/visibility/resume validation");
  assert.equal(h.timers.size, 0);
});

test("base panel bootstraps with a full query navigation and never reads metadata in the old document", async () => {
  const h = harness({ url: panelBaseURL });
  await h.tick();
  assert.equal(h.navigations.length, 1);
  assert.equal(h.requests.length, 0);
  assert.equal(h.queries.length, 0);
  assert.equal(h.timers.size, 0);
  h.assertEmpty();
  const target = new URL(h.navigations[0]);
  assert.equal(target.protocol, "chrome-extension:");
  assert.equal(target.host, "eclipse");
  assert.equal(target.pathname, "/sidepanel/sidepanel.html");
  assert.equal(target.searchParams.get("windowId"), "10");
  assert.equal(target.searchParams.get("panelInstance"), instance);
  assert.equal(target.hash, "");
  assert.equal(h.location.href, panelBaseURL, "old sender/document URL is not rewritten in place");
  assert.ok(h.events.every((event) => event.listeners.size === 0));
  h.window.emit("focus"); h.nodes.refresh.emit("click");
  await h.tick();
  assert.equal(h.navigations.length, 1);
  assert.equal(h.requests.length, 0);
  const loaded = harness({ url: target.href });
  await loaded.tick();
  assert.equal(loaded.navigations.length, 0);
  assert.equal(loaded.nodes.status.textContent, "Ready");
});

test("bootstrap derives its window from Chrome rather than supplied URL claims", async () => {
  for (const url of [boundURL(20), `${boundURL()}&unknown=1`, `${boundURL()}#extra`, `${panelBaseURL}?windowId=10&panelInstance=bad`]) {
    const h = harness({ url });
    await h.tick();
    assert.equal(h.requests.length, 0);
    assert.equal(h.navigations.length, 1);
    assert.equal(h.navigations[0], boundURL(10));
  }
});

test("bootstrap UUID or local-navigation failures stop safely without retry loops or unhandled promises", async () => {
  for (const options of [{ crypto: { randomUUID() { throw new Error("synthetic"); } } },
    { navigate() { throw new Error("synthetic"); } }]) {
    const h = harness({ url: panelBaseURL, ...options });
    await h.tick();
    h.assertEmpty();
    assert.equal(h.nodes.status.textContent, "Metadata unavailable on this page.");
    assert.equal(h.nodes.refresh.disabled, true);
    assert.equal(h.requests.length, 0);
    assert.equal(h.timers.size, 0);
    const attempts = h.navigations.length;
    h.window.emit("focus"); h.nodes.refresh.emit("click");
    await h.tick();
    assert.equal(h.navigations.length, attempts);
    assert.equal(h.requests.length, 0);
  }
});

test("empty but valid metadata uses documented placeholders", async () => {
  const h = harness({ response: () => ready("", 1, 10, { data: data("", { metaDescription: null, headings: [] }) }) });
  await h.tick();
  for (const text of ["Untitled", "Not provided", "No relevant headings found", "No recognized search query"]) {
    assert.ok(h.nodes.metadata.textContent.includes(text));
  }
  assert.equal(h.nodes.status.textContent, "Ready");
});

test("worker consent-first disabled/null-tab response is valid with an active tab", async () => {
  const h = harness({ response: () => disabled() });
  await h.tick();
  h.assertEmpty();
  assert.equal(h.active, 1);
  assert.equal(h.nodes.status.textContent, "Page extraction is off. Enable it in the Eclipse popup.");
  assert.equal(h.queries.length, 2, "disabled response still rechecks the active selection");
});

test("Refresh and each resume path recover missed enabled-consent notifications", async () => {
  const actions = [
    (h) => h.nodes.refresh.emit("click"),
    (h) => h.window.emit("focus"),
    (h) => {
      h.document.visibilityState = "hidden";
      h.document.emit("visibilitychange");
      h.document.visibilityState = "visible";
      h.document.emit("visibilitychange");
    },
    (h) => {
      h.window.emit("pagehide", { persisted: true });
      h.window.emit("pageshow", { persisted: true });
    }
  ];
  for (const reconcile of actions) {
    const fresh = deferred();
    const h = harness({ response: () => disabled() });
    await h.tick();
    h.response = () => fresh.promise;
    reconcile(h);
    h.assertEmpty();
    await h.tick();
    assert.equal(h.requests.length, 2, "a cached disabled state must not prevent authoritative reconciliation");
    h.assertEmpty();
    fresh.resolve(ready("Newly authorized current page"));
    await flush();
    assert.match(h.nodes.metadata.textContent, /Newly authorized current page/);
    h.response = () => ready("Later metadata");
    h.change({ "pageSnapshot:1": {} });
    await h.tick();
    assert.match(h.nodes.metadata.textContent, /Later metadata/, "fresh authority clears the stale disabled latch");
  }
});

test("opt-out during explicit reconciliation invalidates its fresh ready response", async () => {
  const fresh = deferred();
  const h = harness({ response: () => disabled() });
  await h.tick();
  h.response = () => fresh.promise;
  h.nodes.refresh.emit("click");
  await h.tick();
  h.change({ extractionEnabled: { newValue: false } }, "local");
  fresh.resolve(ready("Late reconciliation"));
  await flush();
  h.assertEmpty();
  assert.match(h.nodes.status.textContent, /extraction is off/);
  await h.tick();
  assert.equal(h.requests.length, 2);
});

test("pending opt-out reads stay disabled, and fresh authority recovers a missed marker removal", async () => {
  const h = harness({ response: () => disabled() });
  await h.tick();
  h.change({ extractionOptOutPending: { newValue: true } });
  h.nodes.refresh.emit("click");
  await h.tick();
  assert.equal(h.requests.length, 2);
  h.assertEmpty();
  assert.match(h.nodes.status.textContent, /extraction is off/);
  // Deliberately omit consent and pending-marker clearance notifications.
  h.response = () => ready("New consent after missed pending removal");
  h.window.emit("focus");
  await h.tick();
  assert.match(h.nodes.metadata.textContent, /New consent after missed pending removal/);
});

test("a new pending opt-out invalidates an explicit reconciliation response before render", async () => {
  const fresh = deferred();
  const h = harness({ response: () => disabled() });
  await h.tick();
  h.response = () => fresh.promise;
  h.nodes.refresh.emit("click");
  await h.tick();
  h.change({ extractionOptOutPending: { newValue: true } });
  fresh.resolve(ready("Stale after new opt-out"));
  await flush();
  h.assertEmpty();
  assert.match(h.nodes.status.textContent, /extraction is off/);
});

test("rapid A-B-A delayed responses cannot restore old A or B", async () => {
  const a = deferred();
  const b = deferred();
  const latest = deferred();
  const responses = [a, b, latest];
  const h = harness({ response: () => responses.shift().promise });
  await h.tick();
  h.activate(2);
  h.assertEmpty();
  await h.tick();
  h.activate(1);
  await h.tick();
  a.resolve(ready("Old A"));
  b.resolve(ready("Old B", 2));
  await flush();
  h.assertEmpty();
  latest.resolve(ready("Latest A"));
  await flush();
  assert.match(h.nodes.metadata.textContent, /Latest A/);
  assert.doesNotMatch(h.nodes.metadata.textContent, /Old/);
});

test("top-frame navigation and same-document routes immediately clear all metadata", async () => {
  const h = harness();
  await h.tick();
  for (const name of Object.keys(h.chrome.webNavigation)) {
    h.chrome.webNavigation[name].emit({ tabId: 1, frameId: 0, url: "https://example.com/robotics#synthetic" });
    h.assertEmpty();
    assert.doesNotMatch(h.nodes.metadata.textContent, /2026/);
    await h.tick();
    assert.equal(h.nodes.status.textContent, "Ready");
  }
  for (const change of [{ status: "loading" }, { status: "complete" }, { url: "https://example.com/robotics" }]) {
    h.chrome.tabs.onUpdated.emit(1, change, { windowId: 10 });
    h.assertEmpty();
    await h.tick();
  }
});

test("two windows stay isolated; background updates, irrelevant properties and subframes ignored", async () => {
  const h = harness();
  await h.tick();
  h.activate(7, 20);
  h.chrome.tabs.onUpdated.emit(7, { status: "complete" }, { windowId: 20 });
  h.chrome.tabs.onUpdated.emit(1, { title: "Ignored" }, { windowId: 10 });
  h.chrome.tabs.onUpdated.emit(1, { status: "loading" }, { windowId: 20 });
  h.chrome.webNavigation.onCommitted.emit({ tabId: 1, frameId: 2 });
  h.chrome.webNavigation.onCommitted.emit({ tabId: 7, frameId: 0 });
  h.change({ "pageSnapshot:7": { newValue: data("Ignored") } });
  h.change({ blockingEnabled: { newValue: true } }, "local");
  await h.tick();
  assert.equal(h.requests.length, 1);
  assert.equal(h.nodes.status.textContent, "Ready");
  h.window.emit("focus");
  h.assertEmpty();
  await h.tick();
  assert.equal(h.requests.length, 2);
  h.own = 20;
  h.window.emit("focus");
  await h.tick();
  h.assertEmpty();
  assert.equal(h.nodes.status.textContent, "Metadata unavailable on this page.");
  assert.equal(h.requests.length, 2);
});

test("two simultaneous panel instances retain distinct owning windows", async () => {
  const first = harness({ response: () => ready("First window") });
  const second = harness({ own: 20, active: 7, response: () => ready("Second window", 7, 20) });
  await first.tick();
  await second.tick();
  first.activate(7, 20);
  second.activate(1, 10);
  first.window.emit("focus");
  second.window.emit("focus");
  await first.tick();
  await second.tick();
  assert.match(first.nodes.metadata.textContent, /First window/);
  assert.doesNotMatch(first.nodes.metadata.textContent, /Second window/);
  assert.match(second.nodes.metadata.textContent, /Second window/);
  assert.doesNotMatch(second.nodes.metadata.textContent, /First window/);
});

test("consent listeners apply even while initial owning-window lookup is pending", async () => {
  const own = deferred();
  const h = harness({ getCurrent: () => own.promise });
  h.change({ extractionEnabled: { newValue: false } }, "local");
  own.resolve({ id: 10 });
  await h.tick();
  h.assertEmpty();
  assert.match(h.nodes.status.textContent, /extraction is off/);
  assert.equal(h.requests.length, 0);
});

test("session snapshot/navigation values are notifications only and bursts coalesce", async () => {
  const h = harness();
  await h.tick();
  h.response = () => ready("Authoritative");
  for (let i = 0; i < 10; i += 1) {
    h.change({ "pageSnapshot:1": { newValue: ready("Event injection") } });
    h.change({ "pageNavigation:1": { newValue: { pending: true } } });
    h.assertEmpty();
  }
  assert.equal(h.timers.size, 1);
  await h.tick();
  assert.equal(h.requests.length, 2);
  assert.match(h.nodes.metadata.textContent, /Authoritative/);
  assert.doesNotMatch(h.nodes.metadata.textContent, /Event injection/);
});

test("origin revocation clears immediately, rejects pending response, and new grant re-reads authority", async () => {
  const h = harness();
  await h.tick();
  const stale = deferred();
  h.response = () => stale.promise;
  h.nodes.refresh.emit("click");
  await h.tick();
  h.response = () => ({ ok: true, windowId: 10, tabId: 1, status: "unavailable", data: null });
  h.chrome.permissions.onRemoved.emit({ origins: ["https://example.com/*"] });
  h.assertEmpty();
  stale.resolve(ready("Revoked stale data"));
  await flush();
  h.assertEmpty();
  await h.tick();
  assert.equal(h.nodes.status.textContent, "Metadata unavailable on this page.");
  assert.equal(h.requests.length, 3);
  const granted = deferred();
  h.response = () => granted.promise;
  h.chrome.permissions.onAdded.emit({ origins: ["https://example.com/*"], data: data("Event injection") });
  h.assertEmpty();
  await h.tick();
  h.assertEmpty();
  granted.resolve(ready("Verified newly granted page"));
  await flush();
  assert.match(h.nodes.metadata.textContent, /Verified newly granted page/);
  assert.doesNotMatch(h.nodes.metadata.textContent, /Revoked stale data|Event injection/);
  assert.equal(h.requests.length, 4);
});

test("origin changes clear ready metadata, coalesce globally, and ignore non-origin permission changes", async () => {
  const h = harness();
  await h.tick();
  for (const name of ["onAdded", "onRemoved"]) {
    for (const change of [{}, { permissions: ["storage"] }, { origins: [] }, { origins: "invalid" }]) {
      h.chrome.permissions[name].emit(change);
    }
  }
  assert.equal(h.nodes.status.textContent, "Ready");
  assert.equal(h.timers.size, 0);
  assert.equal(h.requests.length, 1);
  for (let i = 0; i < 5; i += 1) {
    h.chrome.permissions.onRemoved.emit({ origins: ["https://other.example/*"] });
    h.assertEmpty();
    h.chrome.permissions.onAdded.emit({ origins: ["https://*/*"] });
    h.assertEmpty();
  }
  assert.equal(h.timers.size, 1);
  h.response = () => ready("Current authorized read");
  await h.tick();
  assert.equal(h.requests.length, 2);
  assert.match(h.nodes.metadata.textContent, /Current authorized read/);
});

test("opt-out invalidates in-flight read and remains disabled until explicit new consent", async () => {
  const late = deferred();
  const h = harness({ response: () => late.promise });
  await h.tick();
  h.change({ extractionEnabled: { newValue: false } }, "local");
  h.assertEmpty();
  assert.match(h.nodes.status.textContent, /extraction is off/);
  late.resolve(ready("Late acknowledgement"));
  await flush();
  await h.tick();
  h.assertEmpty();
  assert.equal(h.requests.length, 1);
  h.change({ extractionOptOutPending: { newValue: true } });
  h.change({ extractionOptOutPending: { oldValue: true } });
  h.response = () => disabled();
  h.nodes.refresh.emit("click");
  await h.tick();
  h.assertEmpty();
  assert.equal(h.requests.length, 2, "explicit Refresh revalidates the disabled worker state");
  h.response = () => ready("New consent verified");
  h.change({ extractionEnabled: { newValue: true } }, "local");
  await h.tick();
  assert.match(h.nodes.metadata.textContent, /New consent verified/);
});

test("pending opt-out alone blocks late ready; consent while pending waits for clearance", async () => {
  const late = deferred();
  const h = harness({ response: () => late.promise });
  await h.tick();
  h.change({ extractionOptOutPending: { newValue: true } });
  late.resolve(ready("Late"));
  await flush();
  h.change({ extractionEnabled: { newValue: true } }, "local");
  await h.tick();
  h.assertEmpty();
  h.response = () => ready("Verified after clearance");
  h.change({ extractionOptOutPending: { newValue: false } });
  await h.tick();
  assert.match(h.nodes.metadata.textContent, /Verified after clearance/);
});

test("post-response active query rejects silent tab changes and epoch changes during await", async () => {
  const post = deferred();
  const h = harness();
  let calls = 0;
  h.query = () => ++calls === 2 ? post.promise : [{ id: h.active, windowId: 10 }];
  await h.tick();
  h.activate(2);
  h.activate(1);
  post.resolve([{ id: 1, windowId: 10 }]);
  await flush();
  h.assertEmpty();
  h.response = () => ready("Latest");
  await h.tick();
  assert.match(h.nodes.metadata.textContent, /Latest/);
  const second = harness();
  let queryCount = 0;
  second.query = () => [{ id: ++queryCount === 1 ? 1 : 2, windowId: 10 }];
  await second.tick();
  second.assertEmpty();
  assert.equal(second.timers.size, 1);
  second.active = 2;
  second.response = () => ready("Tab two", 2);
  await second.tick();
  assert.match(second.nodes.metadata.textContent, /Tab two/);
});

test("unstable silent selections have only one bounded recovery, not polling", async () => {
  let selected = 0;
  const h = harness({ query: () => [{ id: ++selected, windowId: 10 }] });
  await h.tick();
  assert.equal(h.timers.size, 1);
  await h.tick();
  assert.equal(h.timers.size, 0);
  const calls = h.queries.length;
  await h.tick();
  assert.equal(h.queries.length, calls);
  h.assertEmpty();
});

test("non-ready states remove every field and captured time", async () => {
  for (const state of ["disabled", "loading", "unavailable", "no_snapshot", "no_active_tab"]) {
    const h = harness();
    await h.tick();
    if (state === "no_active_tab") { h.active = null; h.chrome.tabs.onRemoved.emit(1, { windowId: 10 }); }
    h.response = () => state === "disabled" ? disabled() : { ok: true, windowId: 10, tabId: h.active, status: state, data: null };
    h.nodes.refresh.emit("click");
    await h.tick();
    h.assertEmpty();
    assert.notEqual(h.nodes.status.textContent, "Ready");
    assert.doesNotMatch(h.nodes.status.textContent, /Could not read/);
  }
});

test("malformed/error responses fail closed without exposing error details", async () => {
  const responses = [
    null, { ok: false, error: "sensitive-sentinel" }, ready("Wrong window", 1, 20), disabled(20),
    { ...disabled(), data: data() }, ready("Null-tab ready", null),
    ready("Wrong tab", 2), ready("Unknown", 1, 10, { status: "unknown" }),
    ready("Bad date", 1, 10, { data: data("Bad", { capturedAt: "yesterday" }) }),
    ready("Extra", 1, 10, { data: { ...data(), excerpt: "legacy" } }),
    ready("Long", 1, 10, { data: data("x".repeat(201)) }),
    ready("URL", 1, 10, { data: data("Bad", { url: "https://example.com/?token=synthetic" }) }),
    ready("Provider", 1, 10, { data: data("Bad", { searchProvider: "Unknown", searchQuery: "robot" }) }),
    ready("Heading", 1, 10, { data: data("Bad", { headings: ["same", "same"] }) }),
    { ok: true, windowId: 10, tabId: 1, status: "unavailable", data: data() }
  ];
  for (const response of responses) {
    const h = harness();
    await h.tick();
    h.response = () => response;
    h.nodes.refresh.emit("click");
    h.assertEmpty();
    await h.tick();
    h.assertEmpty();
    assert.equal(h.nodes.status.textContent, "Could not read current metadata. Try Refresh.");
  }
  const h = harness({ response: () => { throw new Error("sensitive-sentinel"); } });
  await h.tick();
  h.assertEmpty();
  assert.doesNotMatch(h.nodes.status.textContent, /sentinel/);
});

test("missing/invalid window identity and query failures clear without requests", async () => {
  for (const getCurrent of [() => ({}), () => { throw new Error("synthetic"); }]) {
    const h = harness({ getCurrent });
    await h.tick();
    h.assertEmpty();
    assert.equal(h.requests.length, 0);
    assert.equal(h.nodes.status.textContent, "Metadata unavailable on this page.");
  }
  const h = harness({ query: () => { throw new Error("synthetic"); } });
  await h.tick();
  h.assertEmpty();
  assert.equal(h.requests.length, 0);
});

test("active-tab removal/replacement/attachment/detachment resolve own window again", async () => {
  const cases = [
    (h) => h.chrome.tabs.onRemoved.emit(1, { windowId: 10 }),
    (h) => h.chrome.tabs.onReplaced.emit(2, 1),
    (h) => {
      h.chrome.tabs.onAttached.emit(2, { newWindowId: 10 });
      h.chrome.tabs.onActivated.emit({ tabId: 2, windowId: 10 });
    },
    (h) => h.chrome.tabs.onDetached.emit(1, { oldWindowId: 10 })
  ];
  for (const move of cases) {
    const h = harness();
    await h.tick();
    h.active = 2;
    h.response = () => ready("Moved tab", 2);
    move(h);
    h.assertEmpty();
    await h.tick();
    assert.match(h.nodes.metadata.textContent, /Moved tab/);
  }
  const h = harness();
  await h.tick();
  const before = h.nodes.metadata.textContent;
  h.chrome.tabs.onAttached.emit(7, { newWindowId: 20 });
  h.chrome.tabs.onDetached.emit(7, { oldWindowId: 20 });
  h.chrome.tabs.onRemoved.emit(7, { windowId: 20 });
  h.chrome.tabs.onAttached.emit(7, { newWindowId: 10 });
  h.chrome.tabs.onDetached.emit(7, { oldWindowId: 10 });
  h.chrome.tabs.onRemoved.emit(7, { windowId: 10 });
  h.chrome.tabs.onReplaced.emit(8, 7);
  await h.tick();
  assert.equal(h.requests.length, 1);
  assert.equal(h.nodes.metadata.textContent, before);
});

test("visibility and BFCache suspend/resume safely without listener accumulation", async () => {
  const h = harness();
  await h.tick();
  const count = h.events.reduce((sum, event) => sum + event.listeners.size, 0);
  for (let i = 0; i < 3; i += 1) {
    h.window.emit("pagehide", { persisted: true });
    h.assertEmpty();
    h.change({ "pageSnapshot:1": { newValue: data("Not rendered") } });
    await h.tick();
    assert.equal(h.requests.length, 1 + i);
    h.window.emit("pageshow", { persisted: true });
    await h.tick();
    assert.equal(h.nodes.status.textContent, "Ready");
    assert.equal(h.events.reduce((sum, event) => sum + event.listeners.size, 0), count);
  }
  h.document.visibilityState = "hidden";
  h.document.emit("visibilitychange");
  h.assertEmpty();
  await h.tick();
  assert.equal(h.requests.length, 4);
  h.document.visibilityState = "visible";
  h.document.emit("visibilitychange");
  await h.tick();
  assert.equal(h.requests.length, 5);
});

test("BFCache resume rejects a pre-suspension late response and verifies a fresh read", async () => {
  const old = deferred();
  const fresh = deferred();
  const h = harness({ response: () => old.promise });
  await h.tick();
  h.window.emit("pagehide", { persisted: true });
  h.response = () => fresh.promise;
  h.window.emit("pageshow", { persisted: true });
  await h.tick();
  old.resolve(ready("Pre-suspension"));
  await flush();
  h.assertEmpty();
  fresh.resolve(ready("Resumed current page"));
  await flush();
  assert.match(h.nodes.metadata.textContent, /Resumed current page/);
});

test("final pagehide or own window removal tears down listeners, timers and late work", async () => {
  for (const close of [(h) => h.window.emit("pagehide", { persisted: false }),
    (h) => h.chrome.windows.onRemoved.emit(10)]) {
    const late = deferred();
    const h = harness({ response: () => late.promise });
    await h.tick();
    close(h);
    h.assertEmpty();
    assert.equal(h.timers.size, 0);
    assert.ok(h.events.every((event) => event.listeners.size === 0));
    assert.ok([...h.window.events.values(), ...h.document.events.values(), ...h.nodes.refresh.events.values()].every((listeners) => listeners.size === 0));
    late.resolve(ready("Late closed view"));
    h.window.emit("focus");
    h.nodes.refresh.emit("click");
    await h.tick();
    h.assertEmpty();
    assert.equal(h.requests.length, 1);
  }
});
