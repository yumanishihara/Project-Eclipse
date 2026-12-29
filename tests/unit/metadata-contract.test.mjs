import assert from "node:assert/strict";
import test from "node:test";
import { readFile } from "node:fs/promises";
import vm from "node:vm";
import { validContent } from "../../apps/chrome-extension/assessment/worker.js";

const root = new URL("../../apps/chrome-extension/", import.meta.url);
const helperSource = await readFile(new URL("extraction/page-text.js", root), "utf8");
function element(tag, attrs = {}, children = []) {
  const node = {
    nodeType: 1, tagName: tag.toUpperCase(), parentElement: null,
    getAttribute: (key) => attrs[key] ?? null,
    hasAttribute: (key) => Object.hasOwn(attrs, key),
    get textContent() { throw new Error("must not read full element text"); },
    get innerText() { throw new Error("must not read full element text"); }
  };
  children.forEach((child, index) => { child.parentElement = node; child.nextSibling = children[index + 1] ?? null; });
  node.firstChild = children[0] ?? null;
  return node;
}
const text = (value) => ({ nodeType: 3, nodeValue: value });
const meta = (content, attrs = { name: "description" }) => element("meta", { ...attrs, content });
function extract({ title = " Synthetic\n title ", head = [], body = [] } = {}) {
  const context = vm.createContext({});
  vm.runInContext(helperSource, context);
  const result = context.EclipseExtraction.extractPage({
    title, head: element("head", {}, head), body: element("body", {}, body),
    defaultView: { getComputedStyle: () => ({ display: "block", visibility: "visible", opacity: "1" }) }
  });
  return JSON.parse(JSON.stringify(result));
}

test("head metadata prefers first usable standard description over earlier OG metadata", () => {
  const result = extract({ head: [meta("OG fallback", { property: "og:description" }), meta(" \n "), meta(" First\n standard ", { name: "DeScRiPtIoN" }), meta("Second standard")] });
  assert.deepEqual(result, { title: "Synthetic title", metaDescription: "First standard", headings: [] });
});
test("uses first usable OG description only when standard metadata is absent or blank", () => {
  assert.equal(extract({ head: [meta(" "), meta(" First\n OG ", { property: "OG:DESCRIPTION" }), meta("Second OG", { property: "og:description" })] }).metaDescription, "First OG");
});
test("missing metadata never reads body prose or falls back to copyright text", () => {
  const prose = { nodeType: 3, get nodeValue() { throw new Error("body prose must not be read"); } };
  const hidden = { nodeType: 3, get nodeValue() { throw new Error("excluded descendant must not be read"); } };
  const result = extract({
    head: [element("script", {}, [hidden])],
    body: [element("p", {}, [prose]), element("footer", {}, [hidden]),
      element("h1", {}, [text("Visible heading"), element("span", { hidden: "" }, [hidden])])]
  });
  assert.equal(result.metaDescription, null);
  assert.deepEqual(result.headings, ["Visible heading"]);
  assert.deepEqual(Object.keys(result).sort(), ["headings", "metaDescription", "title"]);
});
test("metadata bounds use UTF-16 units without splitting surrogate pairs", () => {
  const result = extract({ title: `${"t".repeat(199)}\u{1F680}`, head: [meta(`${"d".repeat(499)}\u{1F680}`)], body: [element("h1", {}, [text(`${"h".repeat(199)}\u{1F680}`)])] });
  assert.equal(result.title, "t".repeat(199));
  assert.equal(result.metaDescription, "d".repeat(499));
  assert.deepEqual(result.headings, ["h".repeat(199)]);
});
test("heading caps deduplicate after truncation and retain main-region DOM order", () => {
  const headings = [element("h1", {}, [text("x".repeat(201))]), element("h2", {}, [text(`${"x".repeat(200)}different`)])];
  for (let i = 0; i < 20; i += 1) headings.push(element("h3", {}, [text(`Heading ${i}`)]));
  const result = extract({ body: [element("nav", {}, [element("h1", {}, [text("Navigation sentinel")])]), element("h2", {}, [text("Outside main")]), element("main", {}, headings)] });
  assert.deepEqual(result.headings, ["x".repeat(200), ...Array.from({ length: 14 }, (_, i) => `Heading ${i}`)]);
});
test("head candidate work is bounded and never scans body meta tags", () => {
  const result = extract({ head: [...Array.from({ length: 100 }, () => element("meta", { name: "other" })), meta("Over budget")], body: [meta("Body description sentinel")] });
  assert.equal(result.metaDescription, null);
});
test("empty metadata remains empty rather than invented prose", () => {
  assert.deepEqual(extract({ title: "", body: [] }), { title: "", metaDescription: null, headings: [] });
});

// What the page sends is checked again by the worker, which adds address and search itself.
const content = (changes = {}) => ({ title: "Synthetic title", description: null, headings: [], excerpt: "", ...changes });
test("the worker accepts exactly the bounded fields including empty ones", () => {
  assert.equal(validContent(content()), true);
  assert.equal(validContent(content({ title: "t".repeat(200), description: "d".repeat(500), headings: Array.from({ length: 15 }, () => "h".repeat(200)), excerpt: "e".repeat(4000) })), true);
});
for (const [name, change] of [
  ["missing description", (p) => { delete p.description; return p; }],
  ["extra identity field", (p) => ({ ...p, tabId: 9 })],
  ["an address from the page", (p) => ({ ...p, url: "https://example.test/" })],
  ["a search from the page", (p) => ({ ...p, searchQuery: "synthetic" })],
  ["oversized title", (p) => ({ ...p, title: "t".repeat(201) })],
  ["oversized description", (p) => ({ ...p, description: "d".repeat(501) })],
  ["too many headings", (p) => ({ ...p, headings: Array.from({ length: 16 }, (_, i) => `Heading ${i}`) })],
  ["oversized heading", (p) => ({ ...p, headings: ["h".repeat(201)] })],
  ["heading that is no text", (p) => ({ ...p, headings: [{}] })],
  ["oversized text", (p) => ({ ...p, excerpt: "e".repeat(4001) })]
]) {
  test(`the worker rejects ${name}`, () => { assert.equal(validContent(change(content())), false); });
}
const { sanitizeURL, parseSearchQuery } = globalThis.EclipseExtraction;
for (const [url, provider] of [
  ["https://www.google.com/search?q=synthetic+robot", "Google"],
  ["https://www.bing.com/search?q=synthetic+robot", "Bing"],
  ["https://duckduckgo.com/?q=synthetic+robot", "DuckDuckGo"],
  ["https://search.yahoo.com/search?p=synthetic+robot", "Yahoo"],
  ["https://m.youtube.com/results?search_query=synthetic+robot", "YouTube"]
]) {
  test(`preserves recognized submitted ${provider} search`, () => {
    assert.doesNotMatch(sanitizeURL(url), /synthetic/);
    assert.deepEqual(parseSearchQuery(url), { searchQuery: "synthetic robot", searchProvider: provider });
  });
}
test("rejects arbitrary q parameters and provider-spoof hosts", () => {
  for (const url of ["https://google.com.example.test/search?q=synthetic", "https://example.test/?q=synthetic", "https://google.com/article?q=synthetic"]) {
    assert.deepEqual(parseSearchQuery(url), { searchQuery: null, searchProvider: null });
  }
});
