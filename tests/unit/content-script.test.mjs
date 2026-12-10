import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setImmediate } from "node:timers/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";

const source = await readFile(new URL("../../apps/chrome-extension/content.js", import.meta.url), "utf8");
function openContent({ frame = false, protocol = "https:", inspect = false } = {}) {
  const requests = [], inspections = [], timers = new Map(), events = new Map();
  const location = { href: "https://example.org/article?q=private", protocol };
  let listener, timerId = 0, now = 0;
  class Clock extends Date { constructor(...args) { super(...(args.length ? args : [Date.UTC(2026, 10, 24, 0, 0, now++)])); } }
  const context = { location, document: {}, top: {}, self: {}, Date: Clock,
    addEventListener: (name, callback) => events.set(name, callback),
    setTimeout(callback, delay) { assert.equal(delay, 350); timers.set(++timerId, callback); return timerId; },
    clearTimeout(id) { timers.delete(id); },
    EclipseExtraction: {
      sanitizeURL(raw) { inspections.push("url"); return raw.split(/[?#]/)[0]; },
      extractPage() { inspections.push("dom"); return { title: "Synthetic", metaDescription: null, headings: ["Heading"] }; },
      parseSearchQuery() { inspections.push("query"); return { searchQuery: null, searchProvider: null }; }
    }, chrome: { runtime: { id: "own-id", getURL: (path) => `chrome-extension://own-id/${path}`,
      onMessage: { addListener(callback) { listener = callback; } },
      sendMessage(message) { return new Promise((resolve, reject) => requests.push({ message: structuredClone(message), resolve, reject })); }
    } }
  };
  if (!frame) context.top = context.self;
  const instrumented = inspect ? source.replace("let currentCapture = null;", "let currentCapture = null; globalThis.readCapture = () => currentCapture; globalThis.readAccepted = () => lastSnapshot;") : source;
  runInNewContext(instrumented, context);
  return { context, requests, timers, events, inspections, location,
    async tick() { const pending = [...timers.values()]; timers.clear(); pending.forEach((callback) => callback()); await setImmediate(); },
    refresh(sender = { id: "own-id" }) { listener?.({ type: "REFRESH_EXTRACTION" }, sender); },
    stop(sender = { id: "own-id" }, respond = () => {}) { return listener?.({ type: "STOP_EXTRACTION" }, sender, respond); }
  };
}
async function state(c, enabled = true, generation = "generation-1", index = c.requests.length - 1) {
  c.requests[index].resolve({ ok: true, extractionEnabled: enabled, generation }); await setImmediate();
}
async function accept(c) { c.requests.at(-1).resolve({ ok: true }); await setImmediate(); }
const captures = (c) => c.requests.filter(({ message }) => message.type === "PAGE_EXTRACTED");

test("handshake precedes all DOM inspection and query parsing; OFF inspects nothing", async () => {
  const c = openContent(); assert.equal(c.requests.length, 0); assert.deepEqual(c.inspections, []);
  await c.tick(); assert.deepEqual(c.requests[0].message, { type: "GET_EXTRACTION_STATE", sourceUrl: c.location.href });
  assert.deepEqual(c.inspections, []); await state(c, false); assert.deepEqual(c.inspections, []);
  assert.equal(c.requests.length, 1); assert.equal(c.timers.size, 0);
});
test("enabled sends seven-field metadata, transient URL, authoritative generation and ISO time", async () => {
  const c = openContent(); await c.tick(); await state(c); const m = c.requests[1].message;
  assert.deepEqual(m, { type: "PAGE_EXTRACTED", sourceUrl: c.location.href, generation: "generation-1", payload: {
    url: "https://example.org/article", title: "Synthetic", metaDescription: null, headings: ["Heading"],
    searchQuery: null, searchProvider: null, capturedAt: m.payload.capturedAt } });
  assert.equal(new Date(m.payload.capturedAt).toISOString(), m.payload.capturedAt);
});
test("navigation during handshake or capture suppresses stale data", async () => {
  const c = openContent(); await c.tick(); c.location.href = "https://example.org/new"; await state(c); assert.deepEqual(c.inspections, []);
  c.refresh(); await c.tick(); c.context.EclipseExtraction.extractPage = () => { c.location.href += "/later"; return { title: "Synthetic", metaDescription: null, headings: [] }; };
  await state(c); assert.equal(captures(c).length, 0);
});
test("only own worker refresh accepted and repeated triggers share one debounce timer", async () => {
  const c = openContent(); await c.tick(); await state(c, false);
  for (const sender of [{ id: "foreign" }, { id: "own-id", url: "https://example.org" }, { id: "own-id", url: "chrome-extension://own-id/popup/popup.html" }]) c.refresh(sender);
  assert.equal(c.timers.size, 0); c.refresh({ id: "own-id", url: "chrome-extension://own-id/background.js" }); c.refresh(); c.refresh();
  assert.equal(c.timers.size, 1); await c.tick(); assert.equal(c.requests.length, 2);
});
test("dedupes acknowledged metadata but new generation creates new timestamp and OFF clears", async () => {
  const c = openContent(); await c.tick(); await state(c); await accept(c); const first = captures(c)[0].message.payload;
  c.refresh(); await c.tick(); await state(c); assert.equal(captures(c).length, 1);
  c.refresh(); await c.tick(); await state(c, true, "generation-2");
  assert.equal(captures(c).length, 2); assert.notEqual(captures(c)[1].message.payload.capturedAt, first.capturedAt); await accept(c);
  c.refresh(); await c.tick(); await state(c, false); c.refresh(); await c.tick(); await state(c, true, "generation-2"); assert.equal(captures(c).length, 3);
});
test("persisted pageshow schedules refresh; ordinary pageshow does not", async () => {
  const c = openContent(); await c.tick(); await state(c, false); c.events.get("pageshow")({ persisted: false }); assert.equal(c.timers.size, 0);
  c.events.get("pageshow")({ persisted: true }); assert.equal(c.timers.size, 1);
});
test("stale overlapping handshakes, malformed states and failures never retry continuously", async () => {
  const c = openContent(); await c.tick(); c.refresh(); await c.tick(); await state(c, true, "old", 0); assert.deepEqual(c.inspections, []);
  await state(c, true, "", 1); assert.deepEqual(c.inspections, []); c.refresh(); await c.tick(); c.requests.at(-1).reject(new Error("unavailable"));
  await setImmediate(); assert.equal(c.timers.size, 0); assert.equal(c.requests.length, 3);
});
test("failed or lost snapshot retries exact metadata including timestamp only on explicit trigger", async () => {
  const c = openContent(); await c.tick(); await state(c); const first = captures(c)[0].message.payload;
  for (const response of ["lost", "failed"]) {
    if (response === "lost") c.requests.at(-1).reject(new Error("Lost response")); else c.requests.at(-1).resolve({ ok: false });
    await setImmediate(); assert.equal(c.timers.size, 0); c.refresh(); await c.tick(); await state(c);
    assert.deepEqual(c.requests.at(-1).message.payload, first);
  }
});
test("invalid handshake shapes fail closed without inspecting content", async () => {
  for (const response of [null, {}, { ok: false }, { ok: true, extractionEnabled: 1, generation: "g" }, { ok: true, extractionEnabled: true }, { ok: true, extractionEnabled: true, generation: 1 }]) {
    const c = openContent(); await c.tick(); c.requests[0].resolve(response); await setImmediate();
    assert.deepEqual(c.inspections, []); assert.equal(c.requests.length, 1); assert.equal(c.timers.size, 0);
  }
});
test("subframes and non-HTTP documents do not register or capture", () => {
  for (const options of [{ frame: true }, { protocol: "file:" }, { protocol: "chrome-extension:" }]) {
    const c = openContent(options); assert.equal(c.timers.size, 0); assert.equal(c.events.size, 0); assert.equal(c.requests.length, 0);
  }
});
test("STOP acknowledges synchronously and invalidates old enabled handshake before inspection", async () => {
  const c = openContent(); await c.tick(); const acks = [];
  assert.equal(c.stop({ id: "own-id", url: "chrome-extension://own-id/background.js" }, (r) => acks.push(structuredClone(r))), undefined);
  assert.deepEqual(acks, [{ ok: true }]); await state(c); assert.deepEqual(c.inspections, []); assert.equal(c.timers.size, 0);
  c.refresh(); await c.tick(); await state(c, true, "new-opt-in"); assert.equal(captures(c).length, 1); assert.deepEqual(c.inspections, ["url", "dom", "query"]);
});
test("STOP cancels timer and clears accepted and retry metadata before acknowledgement", async () => {
  const c = openContent({ inspect: true }); await c.tick(); await state(c); await accept(c); assert.ok(c.context.readAccepted()); c.refresh();
  let acks = 0; c.stop({ id: "own-id" }, (r) => { acks++; assert.deepEqual(structuredClone(r), { ok: true });
    assert.equal(c.timers.size, 0); assert.equal(c.context.readCapture(), null); assert.equal(c.context.readAccepted(), null); });
  assert.equal(acks, 1); await c.tick(); assert.equal(c.requests.length, 2);
  c.refresh(); await c.tick(); await state(c); assert.equal(captures(c).length, 2);
});
test("STOP prevents late accepted PAGE response from restoring accepted metadata", async () => {
  const c = openContent({ inspect: true }); await c.tick(); await state(c); c.stop(); await accept(c);
  assert.equal(c.context.readAccepted(), null); assert.equal(c.context.readCapture(), null);
});
test("unauthorized STOP neither acknowledges nor changes timer or accepted metadata", async () => {
  const c = openContent({ inspect: true }); await c.tick(); await state(c); await accept(c); const accepted = c.context.readAccepted(); c.refresh();
  let acks = 0; for (const sender of [null, {}, { id: "foreign" }, { id: "own-id", url: "https://example.org" }, { id: "own-id", url: "chrome-extension://own-id/popup/popup.html" }]) c.stop(sender, () => acks++);
  assert.equal(acks, 0); assert.equal(c.timers.size, 1); assert.equal(c.context.readAccepted(), accepted);
  await c.tick(); await state(c, true, "fresh-generation"); assert.equal(captures(c).length, 2);
});
test("STOP catches closed response channel once and still invalidates pending capture", async () => {
  const c = openContent(); await c.tick(); let responses = 0;
  assert.doesNotThrow(() => c.stop({ id: "own-id" }, () => { responses++; throw new Error("Closed channel"); }));
  assert.equal(responses, 1); await state(c); assert.deepEqual(c.inspections, []); assert.equal(c.requests.length, 1); assert.equal(c.timers.size, 0);
});
test("duplicate notification while send pending does not send twice or lose later acknowledgement", async () => {
  const c = openContent(); await c.tick(); await state(c); c.refresh(); await c.tick(); await state(c); assert.equal(captures(c).length, 1);
  c.requests[1].resolve({ ok: true }); await setImmediate(); c.refresh(); await c.tick(); await state(c); assert.equal(captures(c).length, 1);
});
test("raw route change captures again even at same sanitized URL", async () => {
  const c = openContent(); await c.tick(); await state(c); await accept(c); c.location.href = "https://example.org/article?q=another#route";
  c.refresh(); await c.tick(); await state(c, true, "new-route"); assert.equal(captures(c).length, 2);
  assert.equal(captures(c)[0].message.payload.url, captures(c)[1].message.payload.url);
  assert.notEqual(captures(c)[0].message.payload.capturedAt, captures(c)[1].message.payload.capturedAt);
});
test("changed metadata triggers new capture without full-body identity or random sampling", async () => {
  const c = openContent(); await c.tick(); await state(c); await accept(c);
  c.context.EclipseExtraction.extractPage = () => ({ title: "Synthetic", metaDescription: "Changed", headings: ["Heading"] });
  c.refresh(); await c.tick(); await state(c); assert.equal(captures(c).length, 2); assert.equal(captures(c)[1].message.payload.metaDescription, "Changed");
});
test("same-URL full reload creates a fresh capture in each content context", async () => {
  for (let reload = 0; reload < 2; reload++) { const c = openContent(); await c.tick(); await state(c); assert.equal(captures(c).length, 1); }
});
test("transient retry state holds bounded metadata only, no pool or raw source", async () => {
  const c = openContent({ inspect: true, protocol: "http:" }); await c.tick(); await state(c);
  const selected = c.context.readCapture(); assert.deepEqual(Object.keys(selected).sort(), ["comparison", "generation", "payload", "pending"]);
  assert.equal(Object.keys(selected.payload).length, 7); assert.doesNotMatch(JSON.stringify(selected), /q=private|sourceUrl|excerpt|wordCount|words/);
  assert.ok(JSON.stringify(selected).length < 2000); c.stop(); assert.equal(c.context.readCapture(), null);
});
test("obsolete OFF handshake cannot erase newer ON metadata or cause another send", async () => {
  const c = openContent(); await c.tick(); c.refresh(); await c.tick(); await state(c, true, "current", 1); await state(c, false, undefined, 0);
  c.requests[2].resolve({ ok: true }); await setImmediate(); c.refresh(); await c.tick(); await state(c, true, "current"); assert.equal(captures(c).length, 1);
});
test("current OFF handshake clears retry metadata after failed send", async () => {
  const c = openContent({ inspect: true }); await c.tick(); await state(c); c.requests[1].resolve({ ok: false }); await setImmediate(); assert.ok(c.context.readCapture());
  c.refresh(); await c.tick(); await state(c, false); assert.equal(c.context.readCapture(), null);
});
