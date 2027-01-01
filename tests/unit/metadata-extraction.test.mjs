import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";

const source = await readFile(new URL("../../apps/chrome-extension/extraction/page-text.js", import.meta.url), "utf8");
const context = {};
runInNewContext(source, context);
const plain = (v) => JSON.parse(JSON.stringify(v));
function element(tag, attrs = {}, ...children) {
  const node = { nodeType: 1, tagName: tag.toUpperCase(), parentElement: null, nextSibling: null,
    style: attrs.style ?? {}, getAttribute: (key) => attrs[key] ?? null, hasAttribute: (key) => Object.hasOwn(attrs, key),
    get value() { throw new Error("Form values must not be read"); },
    get innerText() { throw new Error("Unfiltered text must not be read"); },
    get textContent() { throw new Error("Unfiltered text must not be read"); } };
  const nodes = children.map((child) => typeof child === "string" ? { nodeType: 3, nodeValue: child } : child);
  nodes.forEach((child, i) => { child.parentElement = node; child.nextSibling = nodes[i + 1] ?? null; });
  node.firstChild = nodes[0] ?? null; return node;
}
const forbidden = () => ({ nodeType: 3, get nodeValue() { throw new Error("Private or body prose accessed"); } });
const meta = (content, attrs = { name: "description" }) => element("meta", { ...attrs, content });
function document(body = element("body"), title = " Synthetic   title\n", head = element("head")) {
  if (body) element("html", {}, head, body);
  const page = { title, head, body, defaultView: { getComputedStyle: (node) => node.style } };
  for (const key of ["cookie", "localStorage", "forms"]) Object.defineProperty(page, key, { get() { throw new Error(`Forbidden ${key}`); } });
  return page;
}
const extract = (page) => plain(context.EclipseExtraction.extractPage(page));

test("metadata helper exposes only extractPage without DOM globals or sampler APIs", () => {
  assert.deepEqual(Object.keys(context), ["EclipseExtraction"]);
  assert.deepEqual(Object.keys(context.EclipseExtraction), ["extractPage"]);
});
test("headings without a known style or outside the view of the user are not read", () => {
  const unknown = document(element("body", {}, element("h1", {}, "Shown"), element("h2", { secret: "" }, forbidden())));
  unknown.defaultView.getComputedStyle = (node) => (node.hasAttribute("secret") ? undefined : node.style);
  assert.deepEqual(extract(unknown).headings, ["Shown"]);
  const moved = document(element("body", {}, element("h1", {}, "Shown", element("span", { away: "" }, forbidden())), element("h2", { away: "" }, forbidden())));
  assert.deepEqual(plain(context.EclipseExtraction.extractPage(moved, (node) => !node.hasAttribute("away"))).headings, ["Shown"]);
});
test("first usable standard description beats earlier OG and respects mixed case", () => {
  assert.deepEqual(extract(document(element("body"), undefined, element("head", {}, meta("OG", { property: "og:description" }), meta(" \n "),
    meta(" First\n standard ", { name: "DeScRiPtIoN" }), meta("Second")))), { title: "Synthetic title", metaDescription: "First standard", headings: [] });
});
test("first usable OG fallback only when standard absent or blank", () => {
  assert.equal(extract(document(undefined, undefined, element("head", {}, meta(" "), meta(" First\n OG ", { property: "OG:DESCRIPTION" }), meta("Second OG", { property: "og:description" })))).metaDescription, "First OG");
});
test("missing description never reads body prose or hidden head sources", () => {
  const page = document(element("body", {}, element("p", {}, forbidden()), element("footer", {}, forbidden()),
    element("h1", {}, "Visible", element("span", { hidden: "" }, forbidden()))), undefined,
    element("head", {}, element("script", {}, forbidden())));
  assert.deepEqual(extract(page), { title: "Synthetic title", metaDescription: null, headings: ["Visible"] });
});
test("description head candidate and shared node budgets exclude late and body meta", () => {
  assert.equal(extract(document(element("body", {}, meta("Body sentinel")), "", element("head", {},
    ...Array.from({ length: 100 }, () => element("meta", { name: "other" })), meta("Over budget")))).metaDescription, null);
  const page = document(element("body", {}, element("h1", {}, "Too late")), "", element("head", {},
    ...Array.from({ length: 10000 }, () => element("span")), meta("Too late")));
  assert.deepEqual(extract(page), { title: "", metaDescription: null, headings: [] });
});
test("reads only allowlisted description content attributes", () => {
  const allowed = meta("Synthetic description"); const original = allowed.getAttribute;
  allowed.getAttribute = (key) => { assert.ok(["name", "property", "content"].includes(key)); return original(key); };
  const ignored = element("meta", { name: "auth-token" });
  ignored.getAttribute = (key) => { assert.notEqual(key, "content"); return key === "name" ? "auth-token" : null; };
  assert.equal(extract(document(undefined, undefined, element("head", {}, ignored, allowed))).metaDescription, "Synthetic description");
});
test("extracts normalized visible distinct headings without body text", () => {
  assert.deepEqual(extract(document(element("body", {}, element("main", {}, element("h1", {}, " One ", element("span", {}, "heading")),
    element("h2", {}, "One heading"), element("p", {}, forbidden()))))), { title: "Synthetic title", metaDescription: null, headings: ["One heading"] });
});
test("never enters hidden editable form frame or UI chrome subtrees", () => {
  const tags = ["script", "style", "noscript", "template", "nav", "footer", "aside", "menu", "dialog", "form", "input", "textarea", "select", "button", "iframe", "frame", "object", "embed"];
  const children = tags.map((tag) => element(tag, {}, element("h1", {}, forbidden())));
  for (const attrs of [{ hidden: "" }, { inert: "" }, { "aria-hidden": "TRUE" }, { contenteditable: "" }, { role: "navigation" },
    { style: { display: "none" } }, { style: { visibility: "hidden" } }, { style: { visibility: "collapse" } }, { style: { opacity: "0" } }, { style: { contentVisibility: "hidden" } }]) children.push(element("div", attrs, element("h2", {}, forbidden())));
  assert.deepEqual(extract(document(element("body", {}, ...children, element("h1", { contenteditable: "false" }, "Allowed")))).headings, ["Allowed"]);
});
test("ancestor visibility and heading-bearing root fallback are conservative", () => {
  const hidden = document(element("body", {}, element("h1", {}, forbidden()))); hidden.body.parentElement.style.display = "none";
  assert.deepEqual(extract(hidden).headings, []);
  assert.deepEqual(extract(document(element("body", {}, element("main", {}, element("p", {}, forbidden())), element("h2", {}, "Body fallback")))).headings, ["Body fallback"]);
  assert.deepEqual(extract(document(element("body", {}, element("h2", {}, "Outside"), element("article", {}, element("h1", {}, "Article"))))).headings, ["Article"]);
});
test("metadata caps title200 description500 and fifteen headings200 with post-truncation dedupe", () => {
  const headings = [element("h1", {}, "x".repeat(201)), element("h2", {}, `${"x".repeat(200)}different`),
    ...Array.from({ length: 40 }, (_, i) => element("h3", {}, `${i} ${"h".repeat(300)}`))];
  const result = extract(document(element("body", {}, ...headings), "t".repeat(600), element("head", {}, meta("d".repeat(600)))));
  assert.equal(result.title.length, 200); assert.equal(result.metaDescription.length, 500); assert.equal(result.headings.length, 15);
  assert.equal(result.headings[0], "x".repeat(200)); assert.ok(result.headings.every((h) => h.length === 200));
});
test("UTF16 bounds never split supplementary characters", () => {
  const result = extract(document(element("body", {}, element("h1", {}, `${"h".repeat(199)}\u{1F680}`)), `${"t".repeat(199)}\u{1F680}`, element("head", {}, meta(`${"d".repeat(499)}\u{1F680}`))));
  assert.equal(result.title, "t".repeat(199)); assert.equal(result.metaDescription, "d".repeat(499)); assert.deepEqual(result.headings, ["h".repeat(199)]);
});
test("final title and heading truncation cannot leave trailing whitespace", () => {
  const result = extract(document(element("body", {}, element("h1", {}, `${"h".repeat(199)} next`), element("h2", {}, "h".repeat(199))), `${"t".repeat(199)} next`));
  assert.equal(result.title, "t".repeat(199)); assert.deepEqual(result.headings, ["h".repeat(199)]);
});
test("closed details includes first direct summary heading only without reading hidden text", () => {
  const result = extract(document(element("body", {}, element("details", {}, forbidden(), element("div", {}, element("summary", {}, element("h1", {}, forbidden()))),
    element("summary", {}, element("h2", {}, "Summary heading")), element("summary", {}, element("h2", {}, forbidden())), element("h1", {}, forbidden())),
    element("details", {}, forbidden()))));
  assert.deepEqual(result.headings, ["Summary heading"]);
});
test("open details and nested closed details preserve only eligible headings", () => {
  assert.deepEqual(extract(document(element("body", {}, element("details", { open: "" }, element("h1", {}, "Open"),
    element("details", {}, element("summary", {}, element("h2", {}, "Nested")), element("h2", {}, forbidden())))))).headings, ["Open", "Nested"]);
  assert.deepEqual(extract(document(element("body", {}, element("details", {}, element("summary", { hidden: "" }, element("h1", {}, forbidden())), element("summary", {}, element("h1", {}, forbidden())))))).headings, []);
});
test("empty pages and bounded deep wide DOMs return safe eligible subset", () => {
  assert.deepEqual(extract({ title: "", body: null }), { title: "", metaDescription: null, headings: [] });
  let deep = element("h1", {}, forbidden()); for (let i = 0; i < 300; i++) deep = element("div", {}, deep);
  assert.deepEqual(extract(document(element("body", {}, deep))).headings, []);
  const wide = element("body", {}, ...Array.from({ length: 10001 }, () => element("span")), element("h1", {}, forbidden()));
  assert.deepEqual(extract(document(wide)).headings, []);
  assert.deepEqual(extract(document(element("body", {}, ...Array.from({ length: 11000 }, forbidden)))).headings, []);
});
test("heading discovery and text work budgets are shared deterministic and root-bounded", () => {
  let reads = 0; const nodes = Array.from({ length: 2000 }, () => ({ nodeType: 3, get nodeValue() { reads++; return "x"; } }));
  assert.equal(extract(document(element("body", {}, element("h1", {}, ...nodes)))).headings[0].length, 200); assert.equal(reads, 1000);
  const roots = Array.from({ length: 150 }, (_, i) => element("article", {}, element("h2", {}, `Article ${i}`)));
  assert.deepEqual(extract(document(element("body", {}, element("main", {}, ...roots)))).headings, Array.from({ length: 15 }, (_, i) => `Article ${i}`));
  const late = element("main", {}, element("h1", {}, "Late main"));
  assert.deepEqual(extract(document(element("body", {}, ...Array.from({ length: 100 }, (_, i) => element("h2", {}, `Heading ${i}`)), late))).headings, Array.from({ length: 15 }, (_, i) => `Heading ${i}`));
});
test("later heading-bearing main wins over first teaser without prose scoring", () => {
  assert.deepEqual(extract(document(element("body", {}, element("article", {}, element("h2", {}, "Teaser")),
    element("main", {}, element("article", {}, element("h1", {}, "Robotics")), element("p", {}, forbidden()))))).headings, ["Robotics"]);
});
test("recommendations advertisements and exact ancillary signals cannot dominate headings", () => {
  const allowed = ["adventure", "reader", "padding", "shadow", "download", "relatedness"];
  const blocked = ["ad", "ads", "advertisement", "recommendations", "related-posts", "cookie_notice", "cookie-consent", "sidebar"];
  const page = document(element("body", {}, ...allowed.map((name) => element("h2", { class: name }, name)),
    ...blocked.map((name) => element("div", { class: name }, element("h1", {}, forbidden()))),
    ...["banner", "complementary", "dialog", "toolbar"].map((role) => element("div", { role }, element("h1", {}, forbidden())))));
  assert.deepEqual(extract(page).headings, allowed);
});
test("sibling articles retain multiarticle main in DOM order rather than first teaser", () => {
  assert.deepEqual(extract(document(element("body", {}, element("main", {}, element("h1", {}, "Collection"),
    element("article", {}, element("h2", {}, "First")), element("article", {}, element("h2", {}, "Second")))))).headings, ["Collection", "First", "Second"]);
});
test("linked headings docs lists tables and code remain eligible without collecting their prose", () => {
  assert.deepEqual(extract(document(element("body", {}, element("main", {}, element("h1", {}, "Results"),
    element("article", {}, element("h2", {}, element("a", {}, "Linked result"))), element("ul", {}, element("li", {}, element("h3", {}, "Reference"))),
    element("table", {}, element("tr", {}, element("td", {}, element("h3", {}, "Table heading")))), element("pre", {}, element("code", {}, forbidden())))))).headings,
  ["Results", "Linked result", "Reference", "Table heading"]);
});
test("high link density does not exclude native headings", () => {
  assert.deepEqual(extract(document(element("body", {}, element("main", {}, ...Array.from({ length: 15 }, (_, i) => element("h2", {}, element("a", {}, `Link ${i}`))))))).headings,
    Array.from({ length: 15 }, (_, i) => `Link ${i}`));
});
test("nested roots do not duplicate headings and meaningful article HEADER survives", () => {
  assert.deepEqual(extract(document(element("body", {}, element("main", {}, element("div", { role: "main" }, element("article", {},
    element("header", {}, element("h1", {}, "Robotics")), element("h2", {}, "Lesson"))))))).headings, ["Robotics", "Lesson"]);
});
test("body fallback excludes global header but retains main and article headers", () => {
  assert.deepEqual(extract(document(element("body", {}, element("header", {}, element("h1", {}, forbidden())), element("h2", {}, "Body")))).headings, ["Body"]);
  for (const tag of ["main", "article"]) assert.deepEqual(extract(document(element("body", {}, element(tag, {}, element("header", {}, element("h1", {}, "Title")))))).headings, ["Title"]);
});
test("heading inline split words block separators and private omissions preserve boundaries", () => {
  assert.deepEqual(extract(document(element("body", {}, element("h1", {}, "Inline ", element("span", {}, "head"), element("b", {}, "ing")),
    element("h2", {}, "First", element("br"), "second", element("span", { hidden: "" }, forbidden()), "third")))).headings, ["Inline heading", "First second third"]);
});
test("heading computed block layout separates text while CSS inline preserves tokens", () => {
  const page = document(element("body", {}, element("h1", {}, element("span", { style: { display: "block" } }, "First"),
    element("x-section", { style: { display: "flow-root" } }, "Second"), element("span", { style: { display: "block flex" } }, "Layout")),
    element("h2", {}, element("div", { style: { display: "inline" } }, "co"), element("div", { style: { display: "inline" } }, "operate")),
    element("h3", {}, element("div", { style: { display: "contents" } }, "in", element("b", {}, "line")))));
  assert.deepEqual(extract(page).headings, ["First Second Layout", "cooperate", "inline"]);
});
test("huge prose and private getters never enter metadata or trigger external APIs", () => {
  const isolated = {}; for (const key of ["chrome", "fetch", "localStorage", "sessionStorage", "XMLHttpRequest"]) Object.defineProperty(isolated, key, { get() { throw new Error(`Unexpected ${key}`); } });
  runInNewContext(source, isolated);
  const result = plain(isolated.EclipseExtraction.extractPage(document(element("body", {}, element("p", {}, forbidden()), element("h1", {}, "Opening heading"),
    ...Array.from({ length: 50 }, () => element("p", {}, "word ".repeat(1000)))))));
  assert.deepEqual(result, { title: "Synthetic title", metaDescription: null, headings: ["Opening heading"] });
});
