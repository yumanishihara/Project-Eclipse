import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setImmediate } from "node:timers/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";
import { validateSnapshot } from "../../apps/chrome-extension/extraction/cache.js";

const root = new URL("../../apps/chrome-extension/", import.meta.url);
const scripts = await Promise.all(["extraction/page-text.js", "extraction/search-query.js", "content.js"].map((p) => readFile(new URL(p, root), "utf8")));
function element(tag, attrs = {}, ...children) {
  const node = { nodeType: 1, tagName: tag.toUpperCase(), parentElement: null, nextSibling: null,
    getAttribute: (key) => attrs[key] ?? null, hasAttribute: (key) => Object.hasOwn(attrs, key),
    get value() { throw new Error("Form values read"); }, get textContent() { throw new Error("Unfiltered text read"); } };
  const nodes = children.map((child) => typeof child === "string" ? { nodeType: 3, nodeValue: child } : child);
  nodes.forEach((child, i) => { child.parentElement = node; child.nextSibling = nodes[i + 1] ?? null; }); node.firstChild = nodes[0] ?? null; return node;
}
function topic(prefix) {
  const body = element("body", {}, element("nav", {}, element("h1", {}, "NAV_SENTINEL")), element("main", {},
    element("aside", {}, element("h2", {}, "SIDEBAR_SENTINEL")), element("div", { class: "recommendations" }, element("h2", {}, "RECOMMENDATION_SENTINEL")),
    element("article", {}, element("h1", {}, `${prefix} heading`), element("p", {}, { nodeType: 3, get nodeValue() { throw new Error("Body pool must not be collected"); } }))));
  const head = element("head", {}, element("meta", { name: "description", content: `${prefix} description` })); element("html", {}, head, body);
  return { title: `Synthetic ${prefix} topic`, head, body, defaultView: { getComputedStyle: () => ({}) } };
}
function open({ loseFirstResponse = false, enabled = true } = {}) {
  const state = { generation: "document-A", messages: [], listener: null, enabled }; const timers = new Map(); let id = 0;
  const sameFrame = {}, math = Object.create(Math); math.random = () => { throw new Error("Random sampling forbidden"); };
  const context = { URL, document: topic("robot"), location: { href: "https://www.google.com/search?q=robotics&token=SYNTHETIC#ignored", protocol: "https:" },
    top: sameFrame, self: sameFrame, Math: math, addEventListener() {}, setTimeout(callback) { timers.set(++id, callback); return id; }, clearTimeout(key) { timers.delete(key); },
    chrome: { runtime: { id: "eclipse", getURL: (path) => `chrome-extension://eclipse/${path}`, onMessage: { addListener(callback) { state.listener = callback; } },
      async sendMessage(message) {
        if (message.type === "GET_EXTRACTION_STATE") return { ok: true, extractionEnabled: state.enabled, generation: state.generation };
        const plain = JSON.parse(JSON.stringify(message)); validateSnapshot(plain.payload, context.location.href); state.messages.push(plain);
        if (loseFirstResponse && state.messages.length === 1) throw new Error("Synthetic lost acknowledgement"); return { ok: true };
      } } } };
  for (const source of scripts) runInNewContext(source, context);
  return { context, state, async flush() { const callbacks = [...timers.values()]; timers.clear(); callbacks.forEach((callback) => callback()); await setImmediate(); },
    refresh() { state.listener({ type: "REFRESH_EXTRACTION" }, { id: "eclipse" }); } };
}
test("real helpers send only valid seven-field metadata and submitted query through PAGE_EXTRACTED", async () => {
  const c = open(); await c.flush(); assert.equal(c.state.messages.length, 1); const m = c.state.messages[0];
  assert.equal(m.type, "PAGE_EXTRACTED"); assert.deepEqual(m.payload, { url: "https://www.google.com/search", title: "Synthetic robot topic", metaDescription: "robot description",
    headings: ["robot heading"], searchQuery: "robotics", searchProvider: "Google", capturedAt: m.payload.capturedAt });
  assert.doesNotMatch(JSON.stringify(m.payload), /SENTINEL|token=|generation|sourceUrl|words|excerpt|wordCount/);
  c.refresh(); await c.flush(); assert.equal(c.state.messages.length, 1);
});
test("real pipeline lost acknowledgement retries exact metadata and timestamp", async () => {
  const c = open({ loseFirstResponse: true }); await c.flush(); c.refresh(); await c.flush(); assert.equal(c.state.messages.length, 2);
  assert.deepEqual(c.state.messages[1].payload, c.state.messages[0].payload);
});
test("real helper route change captures current topic not prior metadata", async () => {
  const c = open(); await c.flush(); c.context.document = topic("star"); c.context.location.href = "https://www.google.com/search?q=astronomy"; c.state.generation = "document-B-route";
  c.refresh(); await c.flush(); assert.equal(c.state.messages.length, 2); const current = c.state.messages.at(-1);
  assert.equal(current.generation, "document-B-route"); assert.equal(current.payload.searchQuery, "astronomy"); assert.equal(current.payload.metaDescription, "star description");
  assert.deepEqual(current.payload.headings, ["star heading"]); assert.doesNotMatch(JSON.stringify(current.payload), /robot/);
});
test("real pipeline OFF performs no metadata reads or query collection", async () => {
  const c = open({ enabled: false }); Object.defineProperty(c.context.document, "title", { get() { throw new Error("Metadata read before consent"); } });
  await c.flush(); assert.deepEqual(c.state.messages, []);
});
