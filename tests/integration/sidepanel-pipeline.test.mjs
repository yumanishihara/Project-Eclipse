import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setImmediate } from "node:timers/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";
import { createExtractionController } from "../../apps/chrome-extension/extraction/cache.js";

const root = new URL("../../apps/chrome-extension/", import.meta.url);
const helperSource = await readFile(new URL("extraction/page-text.js", root), "utf8");
const panelSource = await readFile(new URL("sidepanel/sidepanel.js", root), "utf8");
const panelURL = "chrome-extension://eclipse/sidepanel/sidepanel.html";
const popup = { id: "eclipse", url: "chrome-extension://eclipse/popup/popup.html" };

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
  set innerHTML(_value) { throw new Error("Metadata must not become markup"); }
  append(...nodes) { this.children.push(...nodes); }
  replaceChildren(...nodes) { this.value = ""; this.children = nodes; }
  addEventListener(type, callback) {
    if (!this.events.has(type)) this.events.set(type, new Set());
    this.events.get(type).add(callback);
  }
  removeEventListener(type, callback) { this.events.get(type)?.delete(callback); }
  emit(type, event = {}) { for (const callback of [...(this.events.get(type) ?? [])]) callback(event); }
}
function element(tag, attrs = {}, ...children) {
  const node = { nodeType: 1, tagName: tag.toUpperCase(), parentElement: null, nextSibling: null,
    getAttribute: (name) => attrs[name] ?? null, hasAttribute: (name) => Object.hasOwn(attrs, name),
    get value() { throw new Error("No input values"); }, get textContent() { throw new Error("No body text"); } };
  const nodes = children.map((child) => typeof child === "string" ? { nodeType: 3, nodeValue: child } : child);
  nodes.forEach((child, index) => { child.parentElement = node; child.nextSibling = nodes[index + 1] ?? null; });
  node.firstChild = nodes[0] ?? null;
  return node;
}
function webpage(title) {
  const head = element("head", {}, element("meta", { name: "description", content: `${title} description` }));
  const body = element("body", {}, element("main", {}, element("h1", {}, `${title} heading`),
    element("p", {}, { nodeType: 3, get nodeValue() { throw new Error("No paragraph inspection"); } })));
  element("html", {}, head, body);
  return { title, head, body, defaultView: { getComputedStyle: () => ({}) } };
}

function fixture(t) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "chrome");
  const changed = new Event();
  const local = { extractionEnabled: true, blockingEnabled: false };
  const session = {};
  const frames = new Map();
  const state = { active: 1, views: [], senderDocumentId: true, contexts: [{ contextType: "SIDE_PANEL", documentId: "panel-document",
    documentUrl: panelURL, windowId: 42 }], access: true };
  const area = (name, store) => ({
    async get(keys) {
      const requested = keys === null ? Object.keys(store) : typeof keys === "string" ? [keys] : keys;
      return structuredClone(Object.fromEntries(requested.filter((key) => Object.hasOwn(store, key)).map((key) => [key, store[key]])));
    },
    async set(values) {
      const changes = Object.fromEntries(Object.entries(values).map(([key, value]) => [key, { oldValue: store[key], newValue: value }]));
      Object.assign(store, structuredClone(values));
      changed.emit(structuredClone(changes), name);
    },
    async remove(keys) {
      const changes = {};
      for (const key of typeof keys === "string" ? [keys] : keys) {
        if (Object.hasOwn(store, key)) { changes[key] = { oldValue: store[key] }; delete store[key]; }
      }
      if (Object.keys(changes).length) changed.emit(changes, name);
    },
    async setAccessLevel() {}
  });
  const chrome = {
    runtime: { id: "eclipse", getURL: (path) => `chrome-extension://eclipse/${path}`,
      async getContexts(filter) { return structuredClone(state.contexts.filter((context) =>
        (!filter.documentIds || filter.documentIds.includes(context.documentId))
        && (!filter.documentUrls || filter.documentUrls.includes(context.documentUrl)))); } },
    storage: { local: area("local", local), session: area("session", session), onChanged: changed },
    permissions: { async contains() { return state.access; }, onAdded: new Event(), onRemoved: new Event() },
    windows: { async getCurrent() { return { id: 42 }; }, onRemoved: new Event() },
    tabs: { async query(query) { return [1, 2].filter((id) => !query.active || id === state.active)
      .map((id) => ({ id, windowId: 42, active: id === state.active })); },
      async sendMessage(_id, message) { assert.ok(["STOP_EXTRACTION", "REFRESH_EXTRACTION"].includes(message.type)); return { ok: true }; },
      ...Object.fromEntries(["onActivated", "onUpdated", "onRemoved", "onReplaced", "onAttached", "onDetached"].map((name) => [name, new Event()])) },
    webNavigation: { async getFrame({ tabId }) { return structuredClone(frames.get(tabId)); },
      ...Object.fromEntries(["onBeforeNavigate", "onCommitted", "onHistoryStateUpdated", "onReferenceFragmentUpdated", "onErrorOccurred"].map((name) => [name, new Event()])) }
  };
  globalThis.chrome = chrome;
  t.after(() => { if (previous) Object.defineProperty(globalThis, "chrome", previous); else delete globalThis.chrome; });
  let controller = createExtractionController();
  const helpers = {};
  runInNewContext(helperSource, helpers);
  async function capture(title, tabId = state.active, documentId = `document-${tabId}`, url = `https://example.test/topic-${tabId}`) {
    frames.set(tabId, { documentId, documentLifecycle: "active", url });
    const sender = { id: "eclipse", url, tab: { id: tabId }, frameId: 0, documentId, documentLifecycle: "active" };
    const grant = await controller.handle({ type: "GET_EXTRACTION_STATE", sourceUrl: url }, sender);
    if (grant.extractionEnabled !== true) return grant;
    const payload = { url, ...helpers.EclipseExtraction.extractPage(webpage(title)), searchQuery: null,
      searchProvider: null, capturedAt: new Date().toISOString() };
    const result = await controller.handle({ type: "PAGE_EXTRACTED", generation: grant.generation, sourceUrl: url, payload }, sender);
    assert.deepEqual(result, { ok: true });
    assert.deepEqual(session[`pageSnapshot:${tabId}`].data, JSON.parse(JSON.stringify(payload)));
    return result;
  }
  function openPanel({ url = `${panelURL}?windowId=42&panelInstance=${crypto.randomUUID()}` } = {}) {
    const nodes = Object.fromEntries(["status", "metadata", "refresh"].map((name) => [name, new Node()]));
    const document = new Node();
    document.visibilityState = "visible";
    document.getElementById = (name) => nodes[name];
    document.createElement = (tag) => new Node(tag);
    const timers = new Map();
    let timerId = 0;
    let lastRead;
    let navigation;
    const senderDocumentId = crypto.randomUUID();
    state.contexts[0].documentId = senderDocumentId;
    state.contexts[0].documentUrl = url;
    // Chrome can retain the initial messaging URL during same-document changes.
    // Only opening a new document below creates a new immutable sender URL.
    const location = { href: url, replace(target) { navigation = target; } };
    const panelChrome = { ...chrome, runtime: { ...chrome.runtime, sendMessage(message) {
      const sender = { id: "eclipse", url, documentLifecycle: "active",
        ...(state.senderDocumentId ? { documentId: senderDocumentId } : {}) };
      lastRead = controller.handle(message, sender).then((response) => { state.views.push(response); return response; });
      return lastRead;
    } } };
    const window = new Node();
    runInNewContext(panelSource, { document, window, URL, crypto: globalThis.crypto, location, chrome: panelChrome,
      setTimeout(callback) { timers.set(++timerId, callback); return timerId; }, clearTimeout(id) { timers.delete(id); } });
    return { nodes, window, get navigation() { return navigation; }, url, async flush() {
      await setImmediate();
      const callbacks = [...timers.values()]; timers.clear();
      for (const callback of callbacks) callback();
      await setImmediate();
      if (lastRead) await lastRead;
      await setImmediate();
    } };
  }
  return { state, session, frames, chrome, get controller() { return controller; }, capture, openPanel,
    restartWorker() { controller = createExtractionController(); } };
}

test("extraction helpers, worker storage and actual panel render a snapshot captured before opening", async (t) => {
  const f = fixture(t);
  await f.capture("Synthetic Robotics");
  const panel = f.openPanel();
  await panel.flush();
  assert.equal(f.state.views.at(-1).status, "ready");
  assert.equal(panel.nodes.status.textContent, "Ready");
  assert.match(panel.nodes.metadata.textContent, /Synthetic Robotics description/);
  assert.match(panel.nodes.metadata.textContent, /Synthetic Robotics heading/);
});

for (const senderDocumentId of [false, true]) {
  test(`native panel compatibility: cached data renders with unassociated runtime window and sender document identity ${senderDocumentId}`, async (t) => {
    const f = fixture(t);
    f.state.senderDocumentId = senderDocumentId;
    f.state.contexts[0].windowId = -1;
    await f.capture("Synthetic native panel");
    assert.equal(f.session["pageSnapshot:1"].data.title, "Synthetic native panel");
    const panel = f.openPanel();
    await panel.flush();
    assert.equal(f.state.views.at(-1).status, "ready");
    assert.equal(panel.nodes.status.textContent, "Ready");
    assert.match(panel.nodes.metadata.textContent, /Synthetic native panel description/);
  });
}

test("native bootstrap requests no metadata until a full query navigation creates the bound document", async (t) => {
  const f = fixture(t);
  f.state.senderDocumentId = false;
  f.state.contexts[0].windowId = -1;
  await f.capture("Synthetic bootstrap");
  const bootstrap = f.openPanel({ url: panelURL });
  await bootstrap.flush();
  assert.equal(f.state.views.length, 0);
  assert.equal(bootstrap.nodes.metadata.textContent, "");
  const destination = new URL(bootstrap.navigation);
  assert.equal(destination.pathname, "/sidepanel/sidepanel.html");
  assert.equal(destination.searchParams.get("windowId"), "42");
  assert.equal(destination.hash, "");
  bootstrap.nodes.refresh.emit("click");
  await bootstrap.flush();
  assert.equal(f.state.views.length, 0);
  const bound = f.openPanel({ url: destination.href });
  await bound.flush();
  assert.equal(f.state.views.at(-1).status, "ready");
  assert.match(bound.nodes.metadata.textContent, /Synthetic bootstrap description/);
});

test("bound native panel reopens after worker suspension and reload without recapturing stored metadata", async (t) => {
  const f = fixture(t);
  f.state.senderDocumentId = false;
  f.state.contexts[0].windowId = -1;
  await f.capture("Stored before suspension");
  const panel = f.openPanel();
  await panel.flush();
  const before = structuredClone(f.session);
  f.restartWorker();
  panel.nodes.refresh.emit("click");
  await panel.flush();
  assert.equal(f.state.views.at(-1).status, "ready");
  panel.window.emit("pagehide", { persisted: false });
  const reloaded = f.openPanel({ url: panel.url });
  await reloaded.flush();
  assert.equal(reloaded.nodes.status.textContent, "Ready");
  assert.match(reloaded.nodes.metadata.textContent, /Stored before suspension/);
  assert.deepEqual(f.session, before);
});

test("stored updates and active-tab changes drive the connected panel without cross-tab metadata", async (t) => {
  const f = fixture(t);
  await f.capture("Robot"); await f.capture("Stars", 2);
  const panel = f.openPanel(); await panel.flush();
  await f.capture("Updated Robot");
  assert.equal(panel.nodes.metadata.textContent, "");
  await panel.flush();
  assert.match(panel.nodes.metadata.textContent, /Updated Robot/);
  f.state.active = 2;
  f.controller.invalidateWindow(42);
  f.chrome.tabs.onActivated.emit({ windowId: 42, tabId: 2 });
  assert.equal(panel.nodes.metadata.textContent, "");
  await panel.flush();
  assert.match(panel.nodes.metadata.textContent, /Stars/);
  assert.doesNotMatch(panel.nodes.metadata.textContent, /Robot/);
});

test("same-URL document replacement and missing snapshots never render prior data", async (t) => {
  const f = fixture(t);
  await f.capture("Original");
  const panel = f.openPanel(); await panel.flush();
  f.frames.get(1).documentId = "new-document-same-url";
  f.chrome.tabs.onUpdated.emit(1, { status: "loading" }, { windowId: 42 });
  await panel.flush();
  assert.equal(panel.nodes.metadata.textContent, "");
  assert.equal(f.state.views.at(-1).status, "no_snapshot");
  await f.capture("Replacement", 1, "new-document-same-url");
  await panel.flush();
  assert.match(panel.nodes.metadata.textContent, /Replacement/);
  assert.doesNotMatch(panel.nodes.metadata.textContent, /Original/);
});

test("connected panel clears during opt-out and cannot revive a stored snapshot", async (t) => {
  const f = fixture(t);
  await f.capture("Synthetic");
  const panel = f.openPanel(); await panel.flush();
  assert.equal(panel.nodes.status.textContent, "Ready");
  await f.controller.handle({ type: "SET_EXTRACTION_ENABLED", enabled: false }, popup);
  await panel.flush();
  assert.equal(panel.nodes.metadata.textContent, "");
  assert.match(panel.nodes.status.textContent, /extraction is off/);
  assert.equal(f.session["pageSnapshot:1"], undefined);
});
