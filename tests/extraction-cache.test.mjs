import assert from "node:assert/strict";
import test from "node:test";
import { webcrypto } from "node:crypto";
import { createExtractionController, validateSnapshot } from "../apps/chrome-extension/extraction/cache.js";

const popup = { id: "eclipse", url: "chrome-extension://eclipse/popup/popup.html" };
const source = "https://example.test/article?synthetic=discard#section";
const get = { type: "GET_EXTRACTION_STATE" };
const set = (enabled) => ({ type: "SET_EXTRACTION_ENABLED", enabled });
const snapshotKey = (id) => `pageSnapshot:${id}`;
const navigationKey = (id) => `pageNavigation:${id}`;

function snapshot(url = source, changes = {}) {
  return {
    url: globalThis.EclipseExtraction.sanitizeURL(url),
    title: "Synthetic article",
    headings: ["Synthetic heading"],
    excerpt: "Synthetic article text",
    wordCount: 3,
    searchQuery: null,
    searchProvider: null,
    capturedAt: "2026-11-23T20:00:00.000Z",
    ...changes
  };
}

function deferred() {
  let resolve;
  const promise = new Promise((done) => { resolve = done; });
  return { promise, resolve };
}

function fixture(t, local = { extractionEnabled: true }, session = {}) {
  const originalChrome = Object.getOwnPropertyDescriptor(globalThis, "chrome");
  const originalCrypto = Object.getOwnPropertyDescriptor(globalThis, "crypto");
  if (!globalThis.crypto) Object.defineProperty(globalThis, "crypto", { value: webcrypto, configurable: true });
  const state = {
    local: structuredClone({ blockingEnabled: true, unrelated: "preserve", ...local }),
    session: structuredClone({ unrelatedSession: { preserve: true }, ...session }),
    frames: new Map(),
    calls: [],
    hooks: {}
  };
  const area = (name) => ({
    async get(keys) {
      state.calls.push({ area: name, method: "get", keys });
      await state.hooks[`${name}Get`]?.(keys);
      const data = state[name];
      if (keys === null) return structuredClone(data);
      const requested = typeof keys === "string" ? [keys] : Array.isArray(keys) ? keys : Object.keys(keys);
      return structuredClone(Object.fromEntries(requested.filter((key) => Object.hasOwn(data, key)).map((key) => [key, data[key]])));
    },
    async set(value) {
      state.calls.push({ area: name, method: "set", value: structuredClone(value) });
      await state.hooks[`${name}Set`]?.(value);
      Object.assign(state[name], structuredClone(value));
    },
    async remove(keys) {
      state.calls.push({ area: name, method: "remove", keys });
      await state.hooks[`${name}Remove`]?.(keys);
      for (const key of typeof keys === "string" ? [keys] : keys) delete state[name][key];
    },
    async setAccessLevel(value) {
      state.calls.push({ area: name, method: "setAccessLevel", value });
      await state.hooks[`${name}Access`]?.(value);
    }
  });
  globalThis.chrome = {
    runtime: { id: "eclipse", getURL: (path) => `chrome-extension://eclipse/${path}` },
    storage: { local: area("local"), session: area("session") },
    webNavigation: {
      async getFrame(details) {
        state.calls.push({ area: "navigation", method: "getFrame", details });
        await state.hooks.frame?.(details);
        assert.equal(details.frameId, 0);
        return structuredClone(state.frames.get(details.tabId) ?? null);
      }
    },
    tabs: {
      async query() { return [...state.frames.keys()].map((id) => ({ id })); },
      async sendMessage(tabId, message, options) {
        state.calls.push({ area: "tabs", method: "sendMessage", tabId, message, options });
        return await state.hooks.sendMessage?.() ?? { ok: true };
      }
    }
  };
  t.after(() => {
    if (originalChrome) Object.defineProperty(globalThis, "chrome", originalChrome);
    else delete globalThis.chrome;
    if (originalCrypto) Object.defineProperty(globalThis, "crypto", originalCrypto);
    else delete globalThis.crypto;
  });
  const controller = createExtractionController();
  function document(tabId = 1, url = source, documentId = `document-${tabId}`) {
    state.frames.set(tabId, { documentId, documentLifecycle: "active", url });
    return { id: "eclipse", frameId: 0, tab: { id: tabId }, documentId, documentLifecycle: "active", url };
  }
  const request = (message, sender = popup) => controller.handle(message, sender);
  const handshake = (sender, url = state.frames.get(sender.tab.id)?.url) => request({ ...get, sourceUrl: url }, sender);
  async function capture(sender, changes = {}, url = state.frames.get(sender.tab.id)?.url) {
    const permission = await handshake(sender, url);
    assert.equal(permission.ok, true);
    assert.equal(permission.extractionEnabled, true);
    assert.equal(typeof permission.generation, "string");
    assert.ok(permission.generation.length > 0);
    const message = { type: "PAGE_EXTRACTED", sourceUrl: url, generation: permission.generation, payload: snapshot(url, changes) };
    return { message, response: await request(message, sender) };
  }
  return { state, controller, document, request, handshake, capture };
}

function rejected(response) {
  assert.equal(response.ok, false);
  assert.equal(typeof response.error, "string");
  assert.ok(response.error.length > 0 && response.error.length < 300);
  assert.doesNotMatch(response.error, /Synthetic|synthetic=|document-1|quota sentinel/);
}

test("validateSnapshot accepts bounded synthetic content and valid empty pages", () => {
  const data = snapshot();
  assert.deepEqual(validateSnapshot(data, source), data);
  assert.notEqual(validateSnapshot(data, source), data);
  assert.equal(validateSnapshot(snapshot(source, { title: "", headings: [], excerpt: "", wordCount: 0 }), source).wordCount, 0);
  const max = snapshot(source, { title: "t".repeat(512), headings: Array.from({ length: 30 }, (_, i) => `${i}`.padEnd(250, "h")), excerpt: Array(1000).fill("word").join(" "), wordCount: 1000 });
  assert.deepEqual(validateSnapshot(max, source), max);
});

const invalidFields = [
  ["null", () => null], ["array", () => []],
  ["extra identity field", (p) => ({ ...p, tabId: 999 })],
  ["missing field", (p) => { delete p.title; return p; }],
  ["URL mismatch", (p) => ({ ...p, url: "https://other.test/" })],
  ["raw URL", (p) => ({ ...p, url: source })],
  ["title type", (p) => ({ ...p, title: 1 })],
  ["title whitespace", (p) => ({ ...p, title: " title  text " })],
  ["title length", (p) => ({ ...p, title: "t".repeat(513) })],
  ["headings type", (p) => ({ ...p, headings: "heading" })],
  ["heading count", (p) => ({ ...p, headings: Array.from({ length: 31 }, (_, i) => `Heading ${i}`) })],
  ["heading size", (p) => ({ ...p, headings: ["h".repeat(251)] })],
  ["heading empty", (p) => ({ ...p, headings: [""] })],
  ["heading duplicate", (p) => ({ ...p, headings: ["same", "same"] })],
  ["heading type", (p) => ({ ...p, headings: [null] })],
  ["excerpt whitespace", (p) => ({ ...p, excerpt: "Synthetic\narticle text" })],
  ["excerpt size", (p) => ({ ...p, excerpt: "e".repeat(12001), wordCount: 1 })],
  ["word count mismatch", (p) => ({ ...p, wordCount: 2 })],
  ["word count type", (p) => ({ ...p, wordCount: "3" })],
  ["word count fractional", (p) => ({ ...p, wordCount: 3.5 })],
  ["word count negative", (p) => ({ ...p, wordCount: -1 })],
  ["word count limit", (p) => ({ ...p, excerpt: Array(1001).fill("w").join(" "), wordCount: 1001 })],
  ["timestamp invalid", (p) => ({ ...p, capturedAt: "not a timestamp" })],
  ["timestamp noncanonical", (p) => ({ ...p, capturedAt: "2026-11-23T20:00:00+00:00" })],
  ["query spoof", (p) => ({ ...p, searchQuery: "synthetic", searchProvider: "Google" })]
];
for (const [name, change] of invalidFields) {
  test(`validateSnapshot rejects ${name}`, () => {
    assert.throws(() => validateSnapshot(change(snapshot()), source));
  });
}

test("validateSnapshot enforces serialized byte budget independently of character limits", () => {
  const data = snapshot(source, { title: "界".repeat(512), headings: Array.from({ length: 30 }, (_, i) => `${i}${"界".repeat(248)}`), excerpt: "界".repeat(12000), wordCount: 1 });
  assert.ok(new TextEncoder().encode(JSON.stringify(data)).length > 48 * 1024);
  assert.throws(() => validateSnapshot(data, source));
});

test("validateSnapshot verifies recognized search fields against raw source, never arbitrary q or spoof host", () => {
  const url = "https://www.google.com/search?q=synthetic+robot&discard=sentinel#results";
  const data = snapshot(url, { searchQuery: "synthetic robot", searchProvider: "Google" });
  assert.deepEqual(validateSnapshot(data, url), data);
  assert.throws(() => validateSnapshot({ ...data, searchQuery: "different" }, url));
  assert.throws(() => validateSnapshot({ ...data, searchProvider: "Bing" }, url));
  for (const raw of ["https://google.com.example.test/search?q=synthetic", "https://example.test/?q=synthetic", "https://google.com/article?q=synthetic"]) {
    assert.deepEqual(validateSnapshot(snapshot(raw), raw).searchQuery, null);
    assert.throws(() => validateSnapshot(snapshot(raw, { searchQuery: "synthetic", searchProvider: "Google" }), raw));
  }
});

test("fresh consent defaults OFF, purges extraction only, and preserves independent blocking", async (t) => {
  const f = fixture(t, {}, { "pageSnapshot:1": { synthetic: true }, "pageNavigation:1": { synthetic: true } });
  assert.deepEqual(await f.controller.initialize(), { ok: true, extractionEnabled: false });
  assert.deepEqual(f.state.local, { blockingEnabled: true, unrelated: "preserve", extractionEnabled: false });
  assert.deepEqual(f.state.session, { unrelatedSession: { preserve: true } });
  const sender = f.document();
  assert.deepEqual(await f.handshake(sender), { ok: true, extractionEnabled: false });
  rejected(await f.request({ type: "PAGE_EXTRACTED", sourceUrl: source, generation: "old", payload: snapshot() }, sender));
  assert.deepEqual(await f.request(set(true)), { ok: true, extractionEnabled: true });
  assert.equal((await f.capture(sender)).response.ok, true);
  assert.deepEqual(await f.request(set(false)), { ok: true, extractionEnabled: false });
  assert.deepEqual(f.state.session, { unrelatedSession: { preserve: true } });
  assert.equal(f.state.local.blockingEnabled, true);
});

test("invalid saved extraction setting defaults OFF without resetting blocking", async (t) => {
  const f = fixture(t, { extractionEnabled: "true", blockingEnabled: false });
  assert.equal((await f.controller.initialize()).extractionEnabled, false);
  assert.equal(f.state.local.blockingEnabled, false);
});

test("session access is trusted-only before reads; snapshots never enter durable storage", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  await f.controller.initialize();
  assert.deepEqual(f.state.calls[0], { area: "session", method: "setAccessLevel", value: { accessLevel: "TRUSTED_CONTEXTS" } });
  assert.equal((await f.capture(sender)).response.ok, true);
  assert.deepEqual(Object.keys(f.state.local).sort(), ["blockingEnabled", "extractionEnabled", "unrelated"]);
  assert.equal(f.state.calls.filter((c) => c.area === "local" && c.method === "set").length, 0);
  assert.equal(f.state.calls.filter((c) => c.method === "setAccessLevel").length, 1);
  assert.equal(f.state.calls.filter((c) => c.method === "sendMessage").length, 0);
});

test("private session setup failure is fail-closed and recoverable", async (t) => {
  const f = fixture(t);
  f.state.hooks.sessionAccess = () => { throw new Error("synthetic failure"); };
  rejected(await f.controller.initialize());
  assert.equal(f.state.calls.some((c) => c.area === "session" && c.method === "get"), false);
  delete f.state.hooks.sessionAccess;
  assert.equal((await f.controller.initialize()).extractionEnabled, true);
});

test("stores only sanitized latest trusted records per tab with opaque hashed route metadata", async (t) => {
  const f = fixture(t);
  const first = f.document(1, "https://synthetic:password@example.test/reset/synthetic-token?token=synthetic-secret#secret");
  const second = f.document(2, "http://unrelated.test/article?q=discard");
  assert.equal((await f.capture(first)).response.ok, true);
  assert.equal((await f.capture(second, { title: "Second synthetic tab" })).response.ok, true);
  const latest = await f.capture(first, { title: "Latest synthetic title" });
  assert.equal(latest.response.ok, true);
  const record = f.state.session[snapshotKey(1)];
  assert.deepEqual(Object.keys(record).sort(), ["data", "documentId", "frameId", "generation", "tabId"]);
  assert.equal(record.tabId, 1);
  assert.equal(record.documentId, first.documentId);
  assert.equal(record.frameId, 0);
  assert.equal(record.data.title, "Latest synthetic title");
  assert.doesNotMatch(record.data.url, /password|synthetic-token|token=|#/);
  assert.equal(f.state.session[snapshotKey(2)].data.title, "Second synthetic tab");
  const meta = f.state.session[navigationKey(1)];
  assert.match(meta.routeKey, /^[a-f\d]{64}$/);
  assert.equal(meta.pending, false);
  assert.equal(meta.generation, latest.message.generation);
  assert.equal(typeof meta.updatedAt, "number");
  assert.doesNotMatch(JSON.stringify(f.state.session), /synthetic-secret|synthetic-token|sourceUrl/);
});

test("deduplicates unchanged content even when capture timestamp changes", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  const first = await f.capture(sender);
  assert.equal(first.response.ok, true);
  const writes = f.state.calls.filter((c) => c.area === "session" && c.method === "set").length;
  const duplicate = { ...first.message, payload: { ...first.message.payload, capturedAt: "2026-11-23T20:01:00.000Z" } };
  assert.deepEqual(await f.request(duplicate, sender), { ok: true });
  assert.equal(f.state.calls.filter((c) => c.area === "session" && c.method === "set").length, writes);
  assert.equal(f.state.session[snapshotKey(1)].data.capturedAt, first.message.payload.capturedAt);
});

test("unauthorized popup controls and malformed requests cannot mutate consent", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  for (const untrusted of [{ ...popup, id: "other" }, { ...popup, url: "chrome-extension://eclipse/pages/blocked.html" }, { ...popup, tab: { id: 1 } }, sender, {}]) {
    rejected(await f.request(set(false), untrusted));
  }
  for (const message of [null, [], {}, { type: "GET_ACTIVE_TAB_EXTRACTION" }, set("false"), set(null), set(0)]) rejected(await f.request(message));
  assert.equal(f.state.local.extractionEnabled, true);
});

test("untrusted content senders, iframes, inactive documents and invalid tab IDs are rejected", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  for (const change of [{ id: "other" }, { frameId: 1 }, { documentLifecycle: "prerender" }, { documentId: null }, { documentId: "x".repeat(129) }, { tab: { id: 1.5 } }, { tab: { id: -1 } }, { tab: { id: "1" } }, { url: "chrome://settings" }]) {
    rejected(await f.handshake({ ...sender, ...change }));
  }
  assert.equal(f.state.session[snapshotKey(1)], undefined);
});

test("rejects unverified document, raw source, origin and generation mismatches", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  const { message } = await f.capture(sender);
  for (const change of [{ generation: "stale" }, { generation: undefined }, { generation: "g".repeat(129) }, { sourceUrl: undefined }, { sourceUrl: "https://example.test/other" }, { sourceUrl: "chrome://settings" }]) rejected(await f.request({ ...message, ...change }, sender));
  rejected(await f.request(message, { ...sender, documentId: "stale-document" }));
  rejected(await f.request(message, { ...sender, url: "https://other.test/article" }));
  f.state.frames.set(1, { documentId: sender.documentId, url: source, documentLifecycle: "cached" });
  rejected(await f.request(message, sender));
  f.state.frames.delete(1);
  rejected(await f.request(message, sender));
});

test("payload identity spoof cannot select another tab or overwrite its record", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  const { message } = await f.capture(sender);
  rejected(await f.request({ ...message, payload: { ...message.payload, tabId: 999, documentId: "spoof" } }, sender));
  assert.equal(f.state.session[snapshotKey(999)], undefined);
  assert.equal(f.state.session[snapshotKey(1)].documentId, sender.documentId);
});

test("before navigation immediately invalidates, pending handshake fails, and commit establishes a fresh generation", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  const { message } = await f.capture(sender);
  await f.controller.navigate("before", { tabId: 1, frameId: 0, url: "https://example.test/next" });
  assert.equal(f.state.session[snapshotKey(1)], undefined);
  assert.equal(f.state.session[navigationKey(1)].pending, true);
  rejected(await f.request(message, sender));
  rejected(await f.handshake(sender));
  const next = f.document(1, source, "replacement-document");
  await f.controller.navigate("commit", { tabId: 1, frameId: 0, documentId: next.documentId, url: source });
  rejected(await f.request(message, sender));
  const fresh = await f.capture(next);
  assert.equal(fresh.response.ok, true);
  assert.notEqual(fresh.message.generation, message.generation);
  const refresh = f.state.calls.find((c) => c.method === "sendMessage");
  assert.deepEqual(refresh, { area: "tabs", method: "sendMessage", tabId: 1, message: { type: "REFRESH_EXTRACTION" }, options: { documentId: next.documentId, frameId: 0 } });
});

test("route and fragment changes reject prior generation but allow authoritative same-document URL with stale sender URL", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  let previous = (await f.capture(sender)).message;
  for (const url of ["https://example.test/route?synthetic=two", "https://example.test/route?synthetic=two#fragment"]) {
    f.state.frames.get(1).url = url;
    await f.controller.navigate("route", { tabId: 1, frameId: 0, documentId: sender.documentId, url });
    assert.equal(f.state.session[snapshotKey(1)], undefined);
    rejected(await f.request({ ...previous, sourceUrl: url, payload: snapshot(url) }, sender));
    const current = await f.capture(sender, {}, url);
    assert.equal(current.response.ok, true);
    assert.notEqual(current.message.generation, previous.generation);
    previous = current.message;
  }
});

test("navigation errors and unsupported destinations leave no stale snapshot; iframes are ignored", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  await f.capture(sender);
  const before = structuredClone(f.state.session);
  for (const kind of ["before", "commit", "route", "error"]) await f.controller.navigate(kind, { tabId: 1, frameId: 2, url: "https://iframe.test/" });
  assert.deepEqual(f.state.session, before);
  await f.controller.navigate("error", { tabId: 1, frameId: 0, url: source });
  assert.equal(f.state.session[snapshotKey(1)], undefined);
  rejected(await f.handshake(sender));
  for (const url of ["chrome://settings", "chrome-extension://eclipse/pages/blocked.html"]) {
    await f.controller.navigate("commit", { tabId: 1, frameId: 0, documentId: "restricted", url });
    assert.equal(f.state.session[snapshotKey(1)], undefined);
    assert.equal(f.state.session[navigationKey(1)], undefined);
  }
  assert.equal(f.state.calls.some((c) => c.method === "sendMessage"), false);
});

test("missing refresh receiver is a normal recoverable navigation outcome", async (t) => {
  const f = fixture(t);
  f.state.hooks.sendMessage = () => { throw new Error("No synthetic receiver"); };
  const sender = f.document();
  assert.deepEqual(await f.controller.navigate("route", { tabId: 1, frameId: 0, documentId: sender.documentId, url: source }), { ok: true });
  assert.equal((await f.capture(sender)).response.ok, true);
  assert.equal(f.state.calls.filter((c) => c.method === "sendMessage").length, 1);
});

test("navigation barrier rejects a capture whose session write is already in flight", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  const permission = await f.handshake(sender);
  const entered = deferred();
  const release = deferred();
  f.state.hooks.sessionSet = async (value) => {
    if (Object.hasOwn(value, snapshotKey(1))) { entered.resolve(); await release.promise; }
  };
  const capture = f.request({ type: "PAGE_EXTRACTED", sourceUrl: source, generation: permission.generation, payload: snapshot() }, sender);
  await entered.promise;
  const navigation = f.controller.navigate("before", { tabId: 1, frameId: 0, url: "https://example.test/next" });
  release.resolve();
  rejected(await capture);
  await navigation;
  assert.equal(f.state.session[snapshotKey(1)], undefined);
});

test("opt-out serializes with in-flight capture and late capture cannot repopulate cleared session", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  const initial = await f.capture(sender);
  const entered = deferred();
  const release = deferred();
  f.state.hooks.sessionSet = async (value) => {
    if (Object.hasOwn(value, snapshotKey(1))) { entered.resolve(); await release.promise; }
  };
  const capture = f.request({ ...initial.message, payload: { ...initial.message.payload, title: "Changed synthetic title" } }, sender);
  await entered.promise;
  const off = f.request(set(false));
  release.resolve();
  await capture;
  assert.deepEqual(await off, { ok: true, extractionEnabled: false });
  rejected(await f.request(initial.message, sender));
  assert.deepEqual(f.state.session, { unrelatedSession: { preserve: true } });
  assert.equal(f.state.local.blockingEnabled, true);
});

test("failed purge keeps collection disabled, reports bounded error and retries on new worker activation", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  const { message } = await f.capture(sender);
  f.state.hooks.sessionRemove = () => { throw new Error("quota sentinel Synthetic article"); };
  rejected(await f.request(set(false)));
  assert.equal(f.state.local.extractionEnabled, false);
  rejected(await f.request(message, sender));
  rejected(await f.request(get));
  delete f.state.hooks.sessionRemove;
  assert.deepEqual(await createExtractionController().initialize(), { ok: true, extractionEnabled: false });
  assert.deepEqual(f.state.session, { unrelatedSession: { preserve: true } });
});

test("local opt-out write failure remains fail-closed until explicit successful recovery", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  const { message } = await f.capture(sender);
  f.state.hooks.localSet = () => { throw new Error("synthetic setting failure"); };
  rejected(await f.request(set(false)));
  rejected(await f.request(message, sender));
  assert.equal(f.state.session[snapshotKey(1)], undefined);
  delete f.state.hooks.localSet;
  assert.deepEqual(await f.request(set(false)), { ok: true, extractionEnabled: false });
  assert.deepEqual(await f.request(set(true)), { ok: true, extractionEnabled: true });
  assert.equal((await f.capture(sender)).response.ok, true);
});

test("new controller preserves valid session snapshots and removes stale document, route and malformed records", async (t) => {
  const f = fixture(t);
  for (let id = 1; id <= 5; id += 1) assert.equal((await f.capture(f.document(id))).response.ok, true);
  const valid = structuredClone(f.state.session[snapshotKey(1)]);
  f.state.frames.get(2).documentId = "replacement-document";
  f.state.frames.get(3).url = "https://example.test/other-route";
  f.state.session[snapshotKey(4)].data.wordCount = 999;
  f.state.frames.delete(5);
  assert.equal((await createExtractionController().initialize()).ok, true);
  assert.deepEqual(f.state.session[snapshotKey(1)], valid);
  for (let id = 2; id <= 5; id += 1) {
    assert.equal(f.state.session[snapshotKey(id)], undefined);
    assert.equal(f.state.session[navigationKey(id)], undefined);
  }
  assert.deepEqual(f.state.session.unrelatedSession, { preserve: true });
});

test("restart rejects pending, mismatched generation and unsupported frame snapshots", async (t) => {
  const f = fixture(t);
  for (let id = 1; id <= 3; id += 1) await f.capture(f.document(id));
  f.state.session[navigationKey(1)].pending = true;
  f.state.session[navigationKey(2)].generation = "mismatched";
  f.state.frames.get(3).url = "chrome://settings";
  assert.equal((await createExtractionController().initialize()).ok, true);
  assert.deepEqual(f.state.session, { unrelatedSession: { preserve: true } });
});

test("cache cap evicts oldest tab and metadata together while preserving 100 latest snapshots", async (t) => {
  const f = fixture(t);
  await f.capture(f.document(1));
  f.state.session[navigationKey(1)].updatedAt = 0;
  for (let id = 2; id <= 101; id += 1) assert.equal((await f.capture(f.document(id))).response.ok, true);
  assert.equal(Object.keys(f.state.session).filter((key) => key.startsWith("pageSnapshot:")).length, 100);
  assert.equal(Object.keys(f.state.session).filter((key) => key.startsWith("pageNavigation:")).length, 100);
  assert.equal(f.state.session[snapshotKey(1)], undefined);
  assert.equal(f.state.session[navigationKey(1)], undefined);
  assert.equal(f.state.session[snapshotKey(101)].tabId, 101);
});

test("quota or snapshot write failure removes previous data and recovers without worker crash", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  const { message } = await f.capture(sender);
  f.state.hooks.sessionSet = (value) => {
    if (Object.hasOwn(value, snapshotKey(1))) throw new Error("quota sentinel Synthetic article");
  };
  rejected(await f.request({ ...message, payload: { ...message.payload, title: "Changed synthetic title" } }, sender));
  assert.equal(f.state.session[snapshotKey(1)], undefined);
  delete f.state.hooks.sessionSet;
  assert.deepEqual(await f.request(message, sender), { ok: true });
  assert.equal(f.state.session[snapshotKey(1)].data.title, "Synthetic article");
});

test("failed metadata write yields no data and permits later handshake recovery", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  f.state.hooks.sessionSet = () => { throw new Error("synthetic failure"); };
  rejected(await f.handshake(sender));
  assert.equal(f.state.session[snapshotKey(1)], undefined);
  delete f.state.hooks.sessionSet;
  assert.equal((await f.capture(sender)).response.ok, true);
});

test("tab removal deletes only its snapshot and metadata and rejects a removed document", async (t) => {
  const f = fixture(t);
  const first = f.document(1);
  const old = await f.capture(first);
  await f.capture(f.document(2));
  assert.deepEqual(await f.controller.removeTab(1), { ok: true });
  f.state.frames.delete(1);
  assert.equal(f.state.session[snapshotKey(1)], undefined);
  assert.equal(f.state.session[navigationKey(1)], undefined);
  assert.equal(f.state.session[snapshotKey(2)].tabId, 2);
  rejected(await f.request(old.message, first));
  assert.deepEqual(f.state.session.unrelatedSession, { preserve: true });
});

test("failed opt-out setting write immediately purges and preserves stop intent across a new worker", async (t) => {
  const f = fixture(t);
  const sender = f.document();
  const { message } = await f.capture(sender);
  f.state.hooks.localSet = () => { throw new Error("settings unavailable"); };
  rejected(await f.request(set(false)));
  assert.equal(f.state.local.extractionEnabled, true);
  assert.equal(f.state.session[snapshotKey(1)], undefined);
  assert.equal(f.state.session[navigationKey(1)], undefined);
  assert.equal(f.state.session.extractionOptOutPending, true);
  const restarted = createExtractionController();
  rejected(await restarted.handle({ ...get, sourceUrl: source }, sender));
  rejected(await restarted.handle(message, sender));
  assert.equal(f.state.session.extractionOptOutPending, true);
  f.state.hooks.localSet = undefined;
  assert.deepEqual(await restarted.initialize(), { ok: true, extractionEnabled: false });
  assert.equal(f.state.local.extractionEnabled, false);
  assert.equal(f.state.session.extractionOptOutPending, undefined);
});

test("OFF waits for content cancellation acknowledgements before confirming or purging metadata", async (t) => {
  const f = fixture(t);
  await f.capture(f.document());
  const started = deferred();
  const release = deferred();
  f.state.hooks.sendMessage = async () => { started.resolve(); await release.promise; };
  let settled = false;
  const operation = f.request(set(false)).then((result) => { settled = true; return result; });
  await started.promise;
  assert.equal(settled, false);
  assert.equal(f.state.session.extractionOptOutPending, true);
  assert.ok(f.state.calls.some((call) => call.method === "sendMessage"
    && call.message.type === "STOP_EXTRACTION" && call.options.frameId === 0));
  release.resolve();
  assert.deepEqual(await operation, { ok: true, extractionEnabled: false });
  assert.equal(f.state.session[snapshotKey(1)], undefined);
});

test("unacknowledged cancellation reports an error but clears snapshots and retains retry intent", async (t) => {
  const f = fixture(t);
  await f.capture(f.document());
  f.state.hooks.sendMessage = () => ({ ok: false });
  rejected(await f.request(set(false)));
  assert.equal(f.state.local.extractionEnabled, false);
  assert.equal(f.state.session[snapshotKey(1)], undefined);
  assert.equal(f.state.session.extractionOptOutPending, true);
  f.state.hooks.sendMessage = undefined;
  assert.deepEqual(await f.request(get), { ok: true, extractionEnabled: false });
  assert.equal(f.state.session.extractionOptOutPending, undefined);
});
