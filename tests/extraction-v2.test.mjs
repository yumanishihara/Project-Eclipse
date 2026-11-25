import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";

const context = {};
const helperSource = await readFile(new URL("../apps/chrome-extension/extraction/page-text.js", import.meta.url), "utf8");
runInNewContext(helperSource, context);
const { collectPage, sampleExcerpt, extractPage } = context.EclipseExtraction;
const plain = (value) => JSON.parse(JSON.stringify(value));
const numbered = (count) => Array.from({ length: count }, (_, index) => `w${String(index + 1).padStart(4, "0")}`);

function element(tag, attrs = {}, ...children) {
  const node = {
    nodeType: 1, tagName: tag.toUpperCase(), parentElement: null, nextSibling: null,
    getAttribute: (name) => attrs[name] ?? null,
    hasAttribute: (name) => Object.hasOwn(attrs, name),
    style: attrs.style ?? {},
    get value() { throw new Error("Form values must not be read"); },
    get textContent() { throw new Error("Unfiltered textContent must not be read"); }
  };
  const nodes = children.map((child) => typeof child === "string" ? { nodeType: 3, nodeValue: child } : child);
  nodes.forEach((child, index) => {
    child.parentElement = node;
    child.nextSibling = nodes[index + 1] ?? null;
  });
  node.firstChild = nodes[0] ?? null;
  return node;
}

function document(body) {
  if (body) element("html", {}, body);
  return { title: "Synthetic primary topic", body, defaultView: { getComputedStyle: (node) => node.style } };
}

test("V2-07 later substantive article wins over a first small teaser", () => {
  const teaser = "TEASER_SENTINEL ".repeat(8);
  const body = element("body", {}, element("article", {}, element("p", {}, teaser)),
    element("main", {}, element("article", {}, element("p", {}, "Robotics learning material. ".repeat(100)))));
  const result = extractPage(document(body));
  assert.doesNotMatch(result.excerpt, /TEASER_SENTINEL/);
  assert.match(result.excerpt, /Robotics/);
});

test("V2-01 recommendation and advertisement widgets cannot dominate primary content", () => {
  const body = element("body", {}, element("main", {},
    element("div", { class: "recommendations" }, "RECOMMENDATION_SENTINEL ".repeat(100)),
    element("div", { id: "ad-slot" }, "ADVERTISEMENT_SENTINEL ".repeat(100)),
    element("article", {}, element("p", {}, "Substantive robotics teaching text. ".repeat(100)))));
  const result = extractPage(document(body));
  assert.doesNotMatch(result.excerpt, /SENTINEL/);
  assert.match(result.excerpt, /robotics/);
});

function longArticle() {
  return document(element("body", {},
    element("nav", {}, "NAV_SENTINEL"),
    element("main", {}, element("article", {}, element("p", {}, numbered(5000).join(" ")))),
    element("aside", {}, "SIDEBAR_SENTINEL")));
}

test("V2-01 collectPage returns the complete ordered 5000-word eligible pool", () => {
  const collected = collectPage(longArticle());
  assert.deepEqual(plain(collected.words), numbered(5000));
  assert.deepEqual(Object.keys(collected).sort(), ["headings", "title", "words"]);
});

for (const [id, random, start] of [["V2-02", 0, 0], ["V2-03", 0.5, 2000], ["V2-04", 0.999999, 4000]]) {
  test(`${id} exact injected RNG ${random} selects contiguous start ${start}`, () => {
    const result = extractPage(longArticle(), () => random);
    assert.equal(result.excerpt, numbered(5000).slice(start, start + 1000).join(" "));
    assert.equal(result.wordCount, 1000);
    assert.deepEqual(Object.keys(result).sort(), ["excerpt", "headings", "title", "wordCount"]);
  });
}

test("V2-05 boundaries 999/1000/1001 preserve all short pages and inclusive last start", () => {
  for (const count of [999, 1000, 1001]) {
    for (const random of [0, 0.5, 0.999999]) {
      let calls = 0;
      const words = numbered(count);
      const sampled = sampleExcerpt(words, () => { calls += 1; return random; });
      const start = count === 1001 ? Math.floor(random * 2) : 0;
      assert.equal(sampled.excerpt, words.slice(start, start + 1000).join(" "));
      assert.equal(sampled.wordCount, Math.min(count, 1000));
      assert.equal(calls, count > 1000 ? 1 : 0);
    }
  }
});

test("V2-06 empty/all-excluded content never substitutes UI text", () => {
  assert.deepEqual(plain(sampleExcerpt([], () => { throw new Error("No RNG for empty pool"); })), { excerpt: "", wordCount: 0 });
  for (const body of [null, element("body"), element("body", {},
    element("main", {}, element("form", {}, "SENTINEL")), element("nav", {}, "SENTINEL"))]) {
    const result = extractPage(document(body));
    assert.equal(result.excerpt, "");
    assert.equal(result.wordCount, 0);
  }
});

test("V2-07 substantial article inside main excludes surrounding nonsemantic chrome", () => {
  const prose = numbered(100).join(" ");
  const result = collectPage(document(element("body", {}, element("main", {},
    element("div", {}, "Ancillary labels"), element("article", {}, element("p", {}, prose))))));
  assert.equal(result.words.join(" "), prose);
});

test("V2-07 sibling articles retain a multiarticle main, not just its first article", () => {
  const result = collectPage(document(element("body", {}, element("main", {},
    element("h1", {}, "Reading collection"),
    element("article", {}, element("p", {}, "First subject ".repeat(30))),
    element("article", {}, element("p", {}, "Second subject ".repeat(30)))))));
  assert.match(result.words.join(" "), /First subject/);
  assert.match(result.words.join(" "), /Second subject/);
  assert.deepEqual(plain(result.headings), ["Reading collection"]);
});

test("V2-08 tiny semantic placeholders fall back to filtered substantive body", () => {
  const result = extractPage(document(element("body", {}, element("main", {}, "tiny"),
    element("div", { role: "menu" }, "MENU_SENTINEL"),
    element("div", { class: "sidebar" }, "SIDEBAR_SENTINEL"),
    element("p", {}, "Body fallback robotics lesson. ".repeat(20)))));
  assert.match(result.excerpt, /Body fallback/);
  assert.doesNotMatch(result.excerpt, /SENTINEL/);
  for (const content of ["Hi", "A short page."]) {
    assert.equal(extractPage(document(element("body", {}, element("article", {}, content)))).excerpt, content);
  }
});

test("V2-09 linked search results, docs lists, tables and code remain primary text", () => {
  const result = extractPage(document(element("body", {}, element("main", {},
    element("h1", {}, "Search results"),
    ...Array.from({ length: 5 }, (_, index) => element("article", {},
      element("a", {}, `Linked result ${index}`), element("p", {}, `Useful snippet ${index}.`))),
    element("ul", {}, element("li", {}, element("a", {}, "Documentation reference"))),
    element("table", {}, element("tr", {}, element("td", {}, "Column one"), element("td", {}, "Column two"))),
    element("pre", {}, element("code", {}, "const value = 42;"))))));
  for (const text of ["Linked result 0", "Linked result 4", "Useful snippet", "Documentation reference", "Column one Column two", "const value = 42;"]) {
    assert.ok(result.excerpt.includes(text), text);
  }
});

test("V2-09 high link density is a soft penalty, never a hard exclusion", () => {
  const words = numbered(200);
  const result = collectPage(document(element("body", {}, "Outside labels", element("main", {},
    ...words.map((word) => element("p", {}, element("a", {}, word)))))));
  assert.deepEqual(plain(result.words), words);
});

test("V2-10 nested roots do not duplicate text; meaningful article HEADER survives", () => {
  const result = extractPage(document(element("body", {}, element("main", {},
    element("div", { role: "main" }, element("article", {},
      element("header", {}, element("h1", {}, "Robotics overview")),
      element("p", {}, "One lesson with substantive prose. ".repeat(10))))))));
  assert.equal(result.excerpt, `Robotics overview ${"One lesson with substantive prose. ".repeat(10).trim()}`);
  assert.deepEqual(plain(result.headings), ["Robotics overview"]);
});

test("V2-08 body fallback excludes implicit global header banners but keeps main/article headers", () => {
  const body = element("body", {}, element("header", {}, element("h1", {}, "BANNER_SENTINEL")),
    element("div", {}, element("p", {}, "Ordinary primary text without semantic roots.")));
  const result = extractPage(document(body));
  assert.equal(result.excerpt, "Ordinary primary text without semantic roots.");
  assert.deepEqual(plain(result.headings), []);
  const main = collectPage(document(element("body", {}, element("main", {},
    element("header", {}, element("h1", {}, "Documentation title")), element("p", {}, "Useful lesson")))));
  assert.deepEqual(plain(main.headings), ["Documentation title"]);
  assert.ok(main.words.join(" ").includes("Documentation title"));
});

test("V2-10 inline whitespace and split words are preserved with block separators", () => {
  const result = extractPage(document(element("body", {}, element("article", {},
    element("h1", {}, "Inline ", element("span", {}, "head"), element("b", {}, "ing")),
    element("p", {}, "Hello ", element("span", {}, "world"), " and co", element("em", {}, "operate"), "."),
    element("p", {}, "Next", element("br"), "line")))));
  assert.equal(result.excerpt, "Inline heading Hello world and cooperate. Next line");
  assert.deepEqual(plain(result.headings), ["Inline heading"]);
});

test("V2-10 computed block/layout displays separate text without splitting real inline words", () => {
  const page = document(element("body", {}, element("main", {},
    element("span", { style: { display: "block" } }, "First"),
    element("span", { style: { display: "block" } }, "Second"),
    element("x-section", { style: { display: "flow-root" } }, "Custom"),
    element("a", { style: { display: "block" } }, "Link"),
    element("span", { style: { display: "block flex" } }, "Layout"),
    element("p", {}, "co", element("em", { style: { display: "inline" } }, "operate")),
    element("div", { style: { display: "contents" } }, "in", element("b", {}, "line")))));
  assert.equal(extractPage(page).excerpt, "First Second Custom Link Layout cooperate inline");
});

test("V2-10 CSS-inline overrides of structural tags preserve the actual inline token boundary", () => {
  const page = document(element("body", {}, element("p", {},
    element("div", { style: { display: "inline" } }, "co"),
    element("div", { style: { display: "inline" } }, "operate"))));
  assert.equal(extractPage(page).excerpt, "cooperate");
});

test("V2-10 heading inline boundaries and omitted private descendants remain separated", () => {
  const result = extractPage(document(element("body", {}, element("h1", {},
    "First", element("br"), "second", element("span", { hidden: "" }, "PRIVATE"), "third"))));
  assert.equal(result.excerpt, "First second third");
  assert.deepEqual(plain(result.headings), ["First second third"]);
});

test("V2-01 title/headings stay bounded and independent of the sampled body window", () => {
  const page = document(element("body", {}, element("article", {},
    element("header", {}, element("h1", {}, "Opening heading")),
    element("p", {}, numbered(5000).join(" ")))));
  page.title = "t".repeat(600);
  const first = extractPage(page, () => 0);
  const last = extractPage(page, () => 0.999999);
  assert.equal(first.title.length, 512);
  assert.equal(last.title, first.title);
  assert.deepEqual(plain(last.headings), ["Opening heading"]);
  assert.deepEqual(plain(first.headings), plain(last.headings));
  assert.doesNotMatch(last.excerpt, /Opening heading/);
});

test("V2-10 exact ancillary signals exclude widgets without class substring false positives", () => {
  const result = extractPage(document(element("body", {},
    ...["adventure", "reader", "padding", "shadow", "download", "relatedness"].map((name) => element("p", { class: name }, name)),
    ...["ad", "ads", "advertisement", "recommendations", "related-posts", "cookie_notice", "cookie-consent", "sidebar"].map((name) => element("div", { class: name }, "SENTINEL")),
    ...["banner", "complementary", "dialog", "toolbar"].map((role) => element("div", { role }, "SENTINEL")))));
  assert.equal(result.excerpt, "adventure reader padding shadow download relatedness");
});

test("V2-10 privacy sentinels are not even accessed through excluded ancestors", () => {
  const forbidden = () => ({ nodeType: 3, get nodeValue() { throw new Error("Private text accessed"); } });
  const blocked = ["form", "input", "textarea", "select", "button", "iframe", "frame", "object", "embed", "script", "template", "menu", "dialog"];
  const attrs = [{ hidden: "" }, { inert: "" }, { contenteditable: "true" }, { "aria-hidden": "TRUE" },
    { style: { display: "none" } }, { style: { visibility: "collapse" } }, { style: { contentVisibility: "hidden" } }];
  const page = document(element("body", {},
    ...blocked.map((tag) => element(tag, {}, forbidden())),
    ...attrs.map((attr) => element("div", attr, element("h1", {}, forbidden()))),
    element("details", {}, forbidden(), element("summary", {}, "Visible summary"), element("h1", {}, forbidden())),
    element("p", { contenteditable: "false" }, "Allowed prose")));
  for (const key of ["cookie", "localStorage", "forms"]) Object.defineProperty(page, key, { get() { throw new Error(`Forbidden ${key}`); } });
  assert.equal(extractPage(page).excerpt, "Visible summary Allowed prose");
});

test("V2-11 character cap stops at complete tokens, including an oversized first token", () => {
  assert.deepEqual(plain(sampleExcerpt(["x".repeat(12001), "short"])), { excerpt: "", wordCount: 0 });
  for (const length of [11, 100, 12000]) {
    const words = Array.from({ length: 1000 }, () => "x".repeat(length));
    const result = sampleExcerpt(words);
    assert.ok(result.excerpt.length <= 12000);
    assert.equal(result.wordCount, result.excerpt.split(/\s+/).filter(Boolean).length);
    assert.ok(result.excerpt.split(/\s+/).every((word) => word.length === length));
  }
});

test("V2-11 one long text node is sampled beyond its first 12000 characters", () => {
  const pool = collectPage(longArticle()).words;
  assert.ok(pool.join(" ").length > 12000);
  assert.equal(sampleExcerpt(pool, () => 0.999999).excerpt, numbered(5000).slice(4000).join(" "));
});

test("V2-11 huge pools stop at shared character budget without partial trailing tokens", () => {
  const words = numbered(60000);
  const result = collectPage(document(element("body", {}, element("p", {}, words.join(" ")))));
  assert.ok(result.words.join(" ").length <= 250000);
  assert.ok(result.words.length > 1000 && result.words.length < words.length);
  assert.deepEqual(plain(result.words), words.slice(0, result.words.length));
  assert.equal(sampleExcerpt(result.words, () => 0.999999).wordCount, 1000);
  const hugeWord = collectPage(document(element("body", {}, "x".repeat(300000))));
  assert.deepEqual(plain(hugeWord.words), []);
  const prefix = "ok ".repeat(83332);
  const splitAtLimit = collectPage(document(element("body", {}, element("p", {}, prefix,
    element("span", {}, "unfinished"), "Continuation"))));
  assert.equal(splitAtLimit.words.length, 83332);
  assert.ok(splitAtLimit.words.every((word) => word === "ok"));
});

test("V2-11 text/node/depth/root work budgets remain shared and deterministic", () => {
  let reads = 0;
  const nodes = Array.from({ length: 11000 }, () => ({ nodeType: 3, get nodeValue() { reads += 1; return "w "; } }));
  assert.equal(collectPage(document(element("body", {}, ...nodes))).words.length, 10000);
  assert.equal(reads, 10000);
  const wide = element("body", {}, ...Array.from({ length: 21000 }, () => element("span")), "TOO_LATE");
  assert.deepEqual(plain(collectPage(document(wide)).words), []);
  let deep = element("p", {}, "TOO_DEEP");
  for (let index = 0; index < 300; index += 1) deep = element("div", {}, deep);
  assert.deepEqual(plain(collectPage(document(element("body", {}, deep))).words), []);
  const roots = Array.from({ length: 50 }, (_, index) => element("article", {}, element("p", {}, `Article${index} `)));
  const collection = collectPage(document(element("body", {}, element("main", {}, ...roots))));
  assert.equal(collection.words.length, 50);
  assert.equal(collection.words.at(-1), "Article49");
});

test("V2-15 helper does not persist or transmit the pool and wrapper returns only legacy fields", () => {
  const source = {};
  for (const key of ["chrome", "fetch", "localStorage", "sessionStorage", "XMLHttpRequest"]) {
    Object.defineProperty(source, key, { get() { throw new Error(`Unexpected external API ${key}`); } });
  }
  // The isolated helper namespace needs neither browser APIs nor DOM globals at load time.
  runInNewContext(helperSource, source);
  const result = source.EclipseExtraction.extractPage(longArticle(), () => 0);
  assert.equal(Object.hasOwn(result, "words"), false);
  assert.equal(JSON.stringify(result).includes("w5000"), false);
});
