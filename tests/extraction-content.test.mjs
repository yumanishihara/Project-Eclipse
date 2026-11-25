import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setImmediate } from "node:timers/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";

const source = await readFile(new URL("../apps/chrome-extension/content.js", import.meta.url), "utf8");
function openContent({ frame = false, protocol = "https:", inspectDedupe = false, inspectSelection = false } = {}) {
  const requests = [];
  const timers = new Map();
  const events = new Map();
  const inspections = [];
  const location = { href: "https://example.org/article?q=private", protocol };
  let listener;
  let timerId = 0;
  const context = {
    location, document: {}, top: {}, self: {},
    addEventListener: (name, callback) => events.set(name, callback),
    setTimeout(callback, delay) { assert.equal(delay, 350); timers.set(++timerId, callback); return timerId; },
    clearTimeout(id) { timers.delete(id); },
    EclipseExtraction: {
      sanitizeURL(raw) { inspections.push("url"); return raw.split("?")[0]; },
      collectPage() { inspections.push("dom"); return { title: "Synthetic", headings: [], words: ["Example", "text"] }; },
      sampleExcerpt(words) { return { excerpt: words.join(" "), wordCount: words.length }; },
      parseSearchQuery() { inspections.push("query"); return { searchQuery: null, searchProvider: null }; }
    },
    chrome: { runtime: {
      id: "own-id", getURL: (path) => `chrome-extension://own-id/${path}`,
      onMessage: { addListener(callback) { listener = callback; } },
      sendMessage(message) { return new Promise((resolve, reject) => requests.push({ message: structuredClone(message), resolve, reject })); }
    } }
  };
  if (!frame) context.top = context.self;
  let instrumented = inspectDedupe ? source.replace("let lastSnapshot = null;",
    "let lastSnapshot = null; globalThis.readDedupeForTest = () => lastSnapshot;") : source;
  if (inspectSelection) instrumented = instrumented.replace("let selection = null;",
    "let selection = null; globalThis.readSelectionForTest = () => selection;");
  runInNewContext(instrumented, context, { filename: "content.js" });
  return {
    context, requests, timers, events, inspections, location,
    async tick() {
      const pending = [...timers.values()];
      timers.clear();
      pending.forEach((callback) => callback());
      await setImmediate();
    },
    refresh(sender = { id: "own-id" }) { listener?.({ type: "REFRESH_EXTRACTION" }, sender); },
    stop(sender = { id: "own-id" }, respond = () => {}) { return listener?.({ type: "STOP_EXTRACTION" }, sender, respond); }
  };
}
async function state(content, enabled = true, generation = "generation-1", index = content.requests.length - 1) {
  content.requests[index].resolve({ ok: true, extractionEnabled: enabled, generation });
  await setImmediate();
}
async function accept(content) {
  content.requests.at(-1).resolve({ ok: true });
  await setImmediate();
}

test("handshake precedes all DOM inspection and query parsing; OFF inspects nothing", async () => {
  const content = openContent();
  assert.equal(content.requests.length, 0);
  assert.deepEqual(content.inspections, []);
  await content.tick();
  assert.deepEqual(content.requests[0].message, { type: "GET_EXTRACTION_STATE", sourceUrl: content.location.href });
  assert.deepEqual(content.inspections, []);
  await state(content, false);
  assert.deepEqual(content.inspections, []);
  assert.equal(content.requests.length, 1);
  assert.equal(content.timers.size, 0);
});

test("enabled sends bounded helper payload, transient URL, handshake generation and ISO time", async () => {
  const content = openContent();
  await content.tick();
  await state(content);
  const message = content.requests[1].message;
  assert.equal(message.type, "PAGE_EXTRACTED");
  assert.equal(message.sourceUrl, content.location.href);
  assert.equal(message.generation, "generation-1");
  assert.deepEqual(message.payload, {
    url: "https://example.org/article", title: "Synthetic", headings: [], excerpt: "Example text", wordCount: 2,
    searchQuery: null, searchProvider: null, capturedAt: message.payload.capturedAt
  });
  assert.equal(new Date(message.payload.capturedAt).toISOString(), message.payload.capturedAt);
});

test("navigation during handshake or capture suppresses stale data", async () => {
  const content = openContent();
  await content.tick();
  content.location.href = "https://example.org/new";
  await state(content);
  assert.deepEqual(content.inspections, []);
  content.refresh();
  await content.tick();
  content.context.EclipseExtraction.collectPage = () => {
    content.location.href += "/later";
    return { title: "Synthetic", headings: [], words: [] };
  };
  await state(content);
  assert.equal(content.requests.filter(({ message }) => message.type === "PAGE_EXTRACTED").length, 0);
});

test("only own worker refresh accepted and repeated triggers share one debounce timer", async () => {
  const content = openContent();
  await content.tick();
  await state(content, false);
  for (const sender of [{ id: "foreign" }, { id: "own-id", url: "https://example.org" },
    { id: "own-id", url: "chrome-extension://own-id/popup/popup.html" }]) content.refresh(sender);
  assert.equal(content.timers.size, 0);
  content.refresh({ id: "own-id", url: "chrome-extension://own-id/background.js" });
  content.refresh();
  content.refresh();
  assert.equal(content.timers.size, 1);
  await content.tick();
  assert.equal(content.requests.length, 2);
});

test("dedupes acknowledged route+payload but allows new generation and clears on OFF", async () => {
  const content = openContent();
  await content.tick(); await state(content); await accept(content);
  content.refresh(); await content.tick(); await state(content);
  assert.equal(content.requests.length, 3);
  content.refresh(); await content.tick(); await state(content, true, "generation-2"); await accept(content);
  assert.equal(content.requests.length, 5);
  content.refresh(); await content.tick(); await state(content, false);
  content.refresh(); await content.tick(); await state(content, true, "generation-2");
  assert.equal(content.requests.length, 8);
});

test("persisted pageshow schedules refresh; ordinary pageshow does not", async () => {
  const content = openContent();
  await content.tick(); await state(content, false);
  content.events.get("pageshow")({ persisted: false });
  assert.equal(content.timers.size, 0);
  content.events.get("pageshow")({ persisted: true });
  assert.equal(content.timers.size, 1);
});

test("retains only a bounded numeric dedupe signature, with no crypto dependency or readable payload", async () => {
  const content = openContent({ inspectDedupe: true, protocol: "http:" });
  await content.tick(); await state(content); await accept(content);
  const signature = content.context.readDedupeForTest();
  assert.match(signature, /^\d+:\d+:\d+$/);
  assert.ok(signature.length <= 40);
  assert.doesNotMatch(signature, /Synthetic|Example|example.org|generation/);
  content.context.EclipseExtraction.collectPage = () => ({
    title: "Changed", headings: [], words: ["Changed", "text"]
  });
  content.refresh(); await content.tick(); await state(content); await accept(content);
  assert.notEqual(content.context.readDedupeForTest(), signature);
  content.refresh(); await content.tick(); await state(content, false);
  assert.equal(content.context.readDedupeForTest(), null);
});

test("stale overlapping handshakes, malformed states and failures never retry continuously", async () => {
  const content = openContent();
  await content.tick();
  content.refresh(); await content.tick();
  await state(content, true, "old", 0);
  assert.deepEqual(content.inspections, []);
  await state(content, true, "", 1);
  assert.deepEqual(content.inspections, []);
  content.refresh(); await content.tick();
  content.requests.at(-1).reject(new Error("unavailable")); await setImmediate();
  assert.equal(content.timers.size, 0);
  assert.equal(content.requests.length, 3);
});

test("failed snapshot is not deduped and can retry only on explicit trigger", async () => {
  const content = openContent();
  await content.tick(); await state(content);
  content.requests.at(-1).resolve({ ok: false }); await setImmediate();
  assert.equal(content.timers.size, 0);
  content.refresh(); await content.tick(); await state(content);
  assert.equal(content.requests.length, 4);
});

test("invalid handshake shapes fail closed without inspecting content", async () => {
  for (const response of [null, {}, { ok: false }, { ok: true, extractionEnabled: 1, generation: "g" },
    { ok: true, extractionEnabled: true }, { ok: true, extractionEnabled: true, generation: 1 }]) {
    const content = openContent();
    await content.tick();
    content.requests[0].resolve(response); await setImmediate();
    assert.deepEqual(content.inspections, []);
    assert.equal(content.requests.length, 1);
    assert.equal(content.timers.size, 0);
  }
});

test("subframes and non-HTTP documents do not register or capture", () => {
  for (const options of [{ frame: true }, { protocol: "file:" }, { protocol: "chrome-extension:" }]) {
    const content = openContent(options);
    assert.equal(content.timers.size, 0);
    assert.equal(content.events.size, 0);
    assert.equal(content.requests.length, 0);
  }
});

test("STOP acknowledges synchronously and invalidates an old enabled handshake before any inspection", async () => {
  const content = openContent();
  await content.tick();
  const acknowledgements = [];
  assert.equal(content.stop({ id: "own-id", url: "chrome-extension://own-id/background.js" },
    (response) => acknowledgements.push(structuredClone(response))), undefined);
  assert.deepEqual(acknowledgements, [{ ok: true }]);
  await state(content, true);
  assert.deepEqual(content.inspections, []);
  assert.equal(content.requests.length, 1);
  assert.equal(content.timers.size, 0);
  content.refresh(); await content.tick(); await state(content, true, "new-opt-in");
  assert.equal(content.requests.at(-1).message.type, "PAGE_EXTRACTED");
  assert.deepEqual(content.inspections, ["url", "dom", "query"]);
});

test("STOP cancels scheduled capture and clears an acknowledged dedupe signature before acknowledgement", async () => {
  const content = openContent({ inspectDedupe: true });
  await content.tick(); await state(content); await accept(content);
  assert.equal(typeof content.context.readDedupeForTest(), "string");
  content.refresh();
  assert.equal(content.timers.size, 1);
  let acknowledgements = 0;
  content.stop({ id: "own-id" }, (response) => {
    acknowledgements += 1;
    assert.deepEqual(structuredClone(response), { ok: true });
    assert.equal(content.timers.size, 0);
    assert.equal(content.context.readDedupeForTest(), null);
  });
  assert.equal(acknowledgements, 1);
  await content.tick();
  assert.equal(content.requests.length, 2);
  content.refresh(); await content.tick(); await state(content);
  assert.equal(content.requests.length, 4);
});

test("STOP also prevents a late accepted PAGE response from restoring the signature", async () => {
  const content = openContent({ inspectDedupe: true });
  await content.tick(); await state(content);
  content.stop();
  await accept(content);
  assert.equal(content.context.readDedupeForTest(), null);
});

test("unauthorized STOP neither acknowledges nor changes pending capture or signature", async () => {
  const content = openContent({ inspectDedupe: true });
  await content.tick(); await state(content); await accept(content);
  const signature = content.context.readDedupeForTest();
  content.refresh();
  let acknowledgements = 0;
  for (const sender of [undefined, {}, { id: "foreign" }, { id: "own-id", url: "https://example.org" },
    { id: "own-id", url: "chrome-extension://own-id/popup/popup.html" }]) {
    // Explicitly pass a missing sender through the listener instead of the harness default.
    content.stop(sender === undefined ? null : sender, () => { acknowledgements += 1; });
  }
  assert.equal(acknowledgements, 0);
  assert.equal(content.timers.size, 1);
  assert.equal(content.context.readDedupeForTest(), signature);
  await content.tick(); await state(content, true, "fresh-generation");
  assert.equal(content.requests.at(-1).message.type, "PAGE_EXTRACTED");
});

test("STOP catches a closed response channel once while still invalidating pending capture", async () => {
  const content = openContent();
  await content.tick();
  let responses = 0;
  assert.doesNotThrow(() => content.stop({ id: "own-id" }, () => {
    responses += 1;
    throw new Error("Closed response channel");
  }));
  assert.equal(responses, 1);
  await state(content);
  assert.deepEqual(content.inspections, []);
  assert.equal(content.requests.length, 1);
  assert.equal(content.timers.size, 0);
});

test("V2-12 duplicate refresh and a worker re-query do not resample an acknowledged pool", async () => {
  const content = openContent();
  let samples = 0;
  content.context.EclipseExtraction.sampleExcerpt = () => ({ excerpt: `choice${++samples}`, wordCount: 1 });
  await content.tick(); await state(content); await accept(content);
  content.refresh(); await content.tick(); await state(content);
  content.refresh(); await content.tick(); await state(content);
  assert.equal(samples, 1);
  assert.equal(content.requests.filter(({ message }) => message.type === "PAGE_EXTRACTED").length, 1);
});

test("V2-12 a failed or lost response retries the exact chosen payload without resampling", async () => {
  const content = openContent();
  let samples = 0;
  content.context.EclipseExtraction.sampleExcerpt = () => ({ excerpt: `choice${++samples}`, wordCount: 1 });
  await content.tick(); await state(content);
  const first = structuredClone(content.requests[1].message.payload);
  content.requests[1].reject(new Error("Lost response")); await setImmediate();
  content.refresh(); await content.tick(); await state(content);
  assert.deepEqual(content.requests.at(-1).message.payload, first);
  content.requests.at(-1).resolve({ ok: false }); await setImmediate();
  content.refresh(); await content.tick(); await state(content);
  assert.deepEqual(content.requests.at(-1).message.payload, first);
  assert.equal(samples, 1);
  assert.equal(content.timers.size, 0);
});

test("V2-12 duplicate notification during a pending send neither resamples nor sends twice", async () => {
  const content = openContent();
  let samples = 0;
  content.context.EclipseExtraction.sampleExcerpt = () => ({ excerpt: `choice${++samples}`, wordCount: 1 });
  await content.tick(); await state(content);
  content.refresh(); await content.tick(); await state(content);
  assert.equal(content.requests.length, 3);
  content.requests[1].resolve({ ok: true }); await setImmediate();
  content.refresh(); await content.tick(); await state(content);
  assert.equal(content.requests.length, 4);
  assert.equal(samples, 1);
});

test("V2-12 generation rollover alone reuses the sample but supplies the authoritative generation", async () => {
  const content = openContent();
  let samples = 0;
  content.context.EclipseExtraction.sampleExcerpt = () => ({ excerpt: `choice${++samples}`, wordCount: 1 });
  await content.tick(); await state(content); await accept(content);
  const first = structuredClone(content.requests[1].message.payload);
  content.refresh(); await content.tick(); await state(content, true, "new-generation");
  assert.equal(content.requests.at(-1).message.generation, "new-generation");
  assert.deepEqual(content.requests.at(-1).message.payload, first);
  assert.equal(samples, 1);
});

test("V2-13 a meaningful raw route change permits a fresh sample even at the same sanitized URL", async () => {
  const content = openContent();
  let samples = 0;
  content.context.EclipseExtraction.sampleExcerpt = () => ({ excerpt: `choice${++samples}`, wordCount: 1 });
  await content.tick(); await state(content); await accept(content);
  content.location.href = "https://example.org/article?q=another-synthetic-route";
  content.refresh(); await content.tick(); await state(content, true, "new-route");
  assert.equal(samples, 2);
  assert.equal(content.requests[1].message.payload.url, content.requests.at(-1).message.payload.url);
  assert.equal(content.requests.at(-1).message.payload.excerpt, "choice2");
});

test("V2-12 full-pool identity detects changed content beyond the sampled excerpt", async () => {
  const content = openContent();
  let tail = "old";
  let samples = 0;
  content.context.EclipseExtraction.collectPage = () => ({ title: "Synthetic", headings: [],
    words: [...Array(1500).fill("unchanged"), tail] });
  content.context.EclipseExtraction.sampleExcerpt = () => {
    samples += 1;
    return { excerpt: "unchanged", wordCount: 1 };
  };
  await content.tick(); await state(content); await accept(content);
  tail = "new";
  content.refresh(); await content.tick(); await state(content);
  assert.equal(samples, 2);
  assert.equal(content.requests.at(-1).message.type, "PAGE_EXTRACTED");
});

test("V2-13 same-URL full reload creates a new selection instead of a URL-seeded window", async () => {
  let samples = 0;
  for (let reload = 0; reload < 2; reload += 1) {
    const content = openContent();
    content.context.EclipseExtraction.sampleExcerpt = () => ({ excerpt: `choice${++samples}`, wordCount: 1 });
    await content.tick(); await state(content);
  }
  assert.equal(samples, 2);
});

test("V2-15 transient retry state retains only a bounded selected payload, never the pool/raw source", async () => {
  const content = openContent({ inspectSelection: true });
  const words = Array.from({ length: 5000 }, (_, index) => `w${index}`);
  content.context.EclipseExtraction.collectPage = () => ({ title: "Synthetic", headings: [], words });
  content.context.EclipseExtraction.sampleExcerpt = (pool) => ({ excerpt: pool.slice(0, 1000).join(" "), wordCount: 1000 });
  await content.tick(); await state(content);
  const selected = content.context.readSelectionForTest();
  assert.deepEqual(Object.keys(selected).sort(), ["fingerprint", "payload", "pending"]);
  assert.equal(selected.payload.wordCount, 1000);
  assert.ok(selected.payload.excerpt.length < 12000);
  assert.equal(selected.payload.words, undefined);
  assert.equal(selected.payload.sourceUrl, undefined);
  assert.doesNotMatch(JSON.stringify(selected), /w4999|q=private/);
  content.stop();
  assert.equal(content.context.readSelectionForTest(), null);
});

test("V2-12 obsolete OFF handshake cannot erase a newer ON selection or cause resampling", async () => {
  const content = openContent();
  let samples = 0;
  content.context.EclipseExtraction.sampleExcerpt = () => ({ excerpt: `choice${++samples}`, wordCount: 1 });
  await content.tick();
  content.refresh(); await content.tick();
  await state(content, true, "current-generation", 1);
  assert.equal(content.requests[2].message.type, "PAGE_EXTRACTED");
  await state(content, false, undefined, 0);
  content.requests[2].resolve({ ok: true }); await setImmediate();
  content.refresh(); await content.tick(); await state(content, true, "current-generation");
  assert.equal(samples, 1);
  assert.equal(content.requests.filter(({ message }) => message.type === "PAGE_EXTRACTED").length, 1);
});

test("V2-14 a current OFF handshake clears the transient chosen payload after a failed send", async () => {
  const content = openContent({ inspectSelection: true });
  await content.tick(); await state(content);
  content.requests[1].resolve({ ok: false }); await setImmediate();
  assert.ok(content.context.readSelectionForTest());
  content.refresh(); await content.tick(); await state(content, false);
  assert.equal(content.context.readSelectionForTest(), null);
});
