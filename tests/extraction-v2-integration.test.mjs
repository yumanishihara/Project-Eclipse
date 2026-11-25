import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setImmediate } from "node:timers/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";
import { validateSnapshot } from "../apps/chrome-extension/extraction/cache.js";

const extension = new URL("../apps/chrome-extension/", import.meta.url);
const scripts = await Promise.all(["extraction/page-text.js", "extraction/search-query.js", "content.js"]
  .map((path) => readFile(new URL(path, extension), "utf8")));

function element(tag, attrs = {}, ...children) {
  const node = { nodeType: 1, tagName: tag.toUpperCase(), parentElement: null, nextSibling: null,
    getAttribute: (name) => attrs[name] ?? null, hasAttribute: (name) => Object.hasOwn(attrs, name),
    get value() { throw new Error("Must not read form values"); },
    get textContent() { throw new Error("Must not use unfiltered textContent"); } };
  const nodes = children.map((child) => typeof child === "string" ? { nodeType: 3, nodeValue: child } : child);
  nodes.forEach((child, index) => {
    child.parentElement = node;
    child.nextSibling = nodes[index + 1] ?? null;
  });
  node.firstChild = nodes[0] ?? null;
  return node;
}

function topic(prefix) {
  const words = Array.from({ length: 5000 }, (_, index) => `${prefix}${String(index + 1).padStart(4, "0")}`);
  const body = element("body", {}, element("nav", {}, "NAV_SENTINEL"), element("main", {},
    element("aside", {}, "SIDEBAR_SENTINEL"),
    element("div", { class: "recommendations" }, "RECOMMENDATION_SENTINEL"),
    element("article", {}, element("p", {}, words.join(" ")))));
  element("html", {}, body);
  return { title: `Synthetic ${prefix} topic`, body, defaultView: { getComputedStyle: () => ({}) } };
}

function open({ random = 0.5, loseFirstResponse = false } = {}) {
  const state = { generation: "document-A", random, samples: 0, messages: [], listener: null };
  const timers = new Map();
  let timerId = 0;
  const math = Object.create(Math);
  math.random = () => { state.samples += 1; return state.random; };
  const sameFrame = {};
  const context = { URL, document: topic("robot"), location: {
    href: "https://www.google.com/search?q=robotics&token=SYNTHETIC#ignored", protocol: "https:"
  }, top: sameFrame, self: sameFrame, Math: math,
  addEventListener() {}, setTimeout(callback) { timers.set(++timerId, callback); return timerId; },
  clearTimeout(id) { timers.delete(id); }, chrome: { runtime: {
    id: "eclipse", getURL: (path) => `chrome-extension://eclipse/${path}`,
    onMessage: { addListener(callback) { state.listener = callback; } },
    async sendMessage(message) {
      if (message.type === "GET_EXTRACTION_STATE") return { ok: true, extractionEnabled: true, generation: state.generation };
      const plain = JSON.parse(JSON.stringify(message));
      validateSnapshot(plain.payload, context.location.href);
      state.messages.push(plain);
      if (loseFirstResponse && state.messages.length === 1) throw new Error("Synthetic lost acknowledgement");
      return { ok: true };
    }
  } } };
  for (const source of scripts) runInNewContext(source, context);
  return { context, state,
    async flush() {
      const callbacks = [...timers.values()];
      timers.clear();
      callbacks.forEach((callback) => callback());
      await setImmediate();
    },
    refresh() { state.listener({ type: "REFRESH_EXTRACTION" }, { id: "eclipse" }); }
  };
}

test("V2 integration: real helpers send only a valid random window through unchanged PAGE_EXTRACTED schema", async () => {
  const content = open();
  await content.flush();
  assert.equal(content.state.samples, 1);
  const message = content.state.messages[0];
  assert.equal(message.type, "PAGE_EXTRACTED");
  assert.equal(message.payload.searchQuery, "robotics");
  assert.equal(message.payload.searchProvider, "Google");
  assert.equal(message.payload.url, "https://www.google.com/search");
  assert.equal(message.payload.wordCount, 1000);
  const words = message.payload.excerpt.split(" ");
  assert.equal(words[0], "robot2001");
  assert.equal(words.at(-1), "robot3000");
  assert.doesNotMatch(JSON.stringify(message.payload), /SENTINEL|robot5000|token=|generation|sourceUrl|words/);
  content.refresh(); await content.flush();
  assert.equal(content.state.samples, 1);
  assert.equal(content.state.messages.length, 1);
});

test("V2 integration: lost acknowledgement retries exact bounded payload without a new RNG call", async () => {
  const content = open({ loseFirstResponse: true });
  await content.flush();
  content.refresh(); await content.flush();
  assert.equal(content.state.messages.length, 2);
  assert.deepEqual(content.state.messages[1].payload, content.state.messages[0].payload);
  assert.equal(content.state.samples, 1);
});

test("V2-16 real helper route change captures the current synthetic topic rather than a prior window", async () => {
  const content = open();
  await content.flush();
  content.context.document = topic("star");
  content.context.location.href = "https://www.google.com/search?q=astronomy";
  content.state.generation = "document-B-route";
  content.state.random = 0.999999;
  content.refresh(); await content.flush();
  assert.equal(content.state.samples, 2);
  const current = content.state.messages.at(-1);
  assert.equal(current.generation, "document-B-route");
  assert.equal(current.payload.searchQuery, "astronomy");
  assert.match(current.payload.excerpt, /^star4001 /);
  assert.ok(current.payload.excerpt.endsWith("star5000"));
  assert.doesNotMatch(current.payload.excerpt, /robot/);
});
