import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { createContext, runInContext } from "node:vm";

const root = new URL("../apps/chrome-extension/extraction/", import.meta.url);
const context = createContext({ URL });
for (const file of ["search-query.js", "page-text.js"]) {
  runInContext(await readFile(new URL(file, root), "utf8"), context, { filename: file });
}
const { sanitizeURL, parseSearchQuery, extractPage } = context.EclipseExtraction;
const plain = (value) => JSON.parse(JSON.stringify(value));

function element(tag, attrs = {}, ...children) {
  const node = {
    nodeType: 1, tagName: tag.toUpperCase(), parentElement: null, nextSibling: null,
    getAttribute: (name) => attrs[name] ?? null,
    hasAttribute: (name) => Object.hasOwn(attrs, name),
    style: attrs.style ?? {},
    get value() { throw new Error("Input values must never be read"); },
    get textContent() { throw new Error("Unfiltered textContent must never be read"); }
  };
  const nodes = children.map((child) => typeof child === "string" ? { nodeType: 3, nodeValue: child } : child);
  nodes.forEach((child, index) => {
    child.parentElement = node;
    child.nextSibling = nodes[index + 1] ?? null;
  });
  node.firstChild = nodes[0] ?? null;
  return node;
}

function document(body, title = " Synthetic   title\n") {
  element("html", {}, body);
  return { title, body, defaultView: { getComputedStyle: (node) => node.style } };
}

test("helpers share only one namespace and load without DOM globals", () => {
  assert.deepEqual(Object.keys(context).sort(), ["EclipseExtraction", "URL"]);
  assert.deepEqual(Object.keys(context.EclipseExtraction).sort(), ["collectPage", "extractPage", "parseSearchQuery", "sampleExcerpt", "sanitizeURL"]);
});

for (const [url, provider, query] of [
  ["https://www.google.com/search?q=space++science%09", "Google", "space science"],
  ["https://bing.com/search?q=%2520", "Bing", "%20"],
  ["https://www.duckduckgo.com/?q=synthetic", "DuckDuckGo", "synthetic"],
  ["https://search.yahoo.com/search?p=test", "Yahoo", "test"],
  ["https://m.youtube.com/results?search_query=robotics", "YouTube", "robotics"]
]) {
  test(`recognizes ${provider} submitted query without double decoding`, () => {
    assert.deepEqual(plain(parseSearchQuery(url)), { searchQuery: query, searchProvider: provider });
  });
}

test("rejects unsupported, ambiguous, malformed, empty and oversized search URLs", () => {
  for (const raw of [null, "/search?q=test", "file:///search?q=test", "https://google.com.example.org/search?q=test",
    "https://google.com/?q=test", "https://google.com/search/?q=test", "https://google.co.uk/search?q=test",
    "https://google.com/search?q=", "https://google.com/search?q=+%09", "https://google.com/search?q=%ZZ",
    "https://google.com/search?q=%FF", "https://google.com/search?q=a&q=b", "https://user@google.com/search?q=test",
    "https://google.com:8443/search?q=test", `https://google.com/search?q=${"a".repeat(501)}`]) {
    assert.deepEqual(plain(parseSearchQuery(raw)), { searchQuery: null, searchProvider: null });
  }
  assert.equal(parseSearchQuery(`https://google.com/search?q=${"a".repeat(500)}`).searchQuery.length, 500);
});

test("accepts only the explicit host aliases and exact results routes", () => {
  for (const [provider, hosts, path, parameter] of [
    ["Google", ["google.com", "www.google.com"], "/search", "q"],
    ["Bing", ["bing.com", "www.bing.com"], "/search", "q"],
    ["DuckDuckGo", ["duckduckgo.com", "www.duckduckgo.com"], "/", "q"],
    ["Yahoo", ["search.yahoo.com"], "/search", "p"],
    ["YouTube", ["youtube.com", "www.youtube.com", "m.youtube.com"], "/results", "search_query"]
  ]) {
    for (const host of hosts) {
      assert.equal(parseSearchQuery(`http://${host}${path}?${parameter}=example`).searchProvider, provider);
      assert.equal(parseSearchQuery(`https://${host}/other?${parameter}=example`).searchProvider, null);
      assert.equal(parseSearchQuery(`https://${host}.example.org${path}?${parameter}=example`).searchProvider, null);
    }
  }
});

test("sanitizes credentials, queries, fragments and obvious sensitive paths", () => {
  assert.equal(sanitizeURL("https://user:secret@example.org/article?q=private#secret"), "https://example.org/article");
  for (const path of ["reset/abc", "password-reset/abc", "%74oken/abc", "session/abc", "api-key/abc", "user%40example.org/private", "a".repeat(32)]) {
    assert.equal(sanitizeURL(`https://example.org/${path}?secret=x`), "https://example.org/[redacted]");
  }
  assert.equal(sanitizeURL("http://example.org:8080/articles/hello%20world"), "http://example.org:8080/articles/hello%20world");
  for (const raw of [null, "not a URL", "chrome://settings", "https://example.org/%ZZ", "https://example.org/%FF", `https://example.org/${"z".repeat(2048)}`]) {
    assert.equal(sanitizeURL(raw), null);
  }
  const maximum = `https://example.org/${"z".repeat(2028)}`;
  assert.equal(maximum.length, 2048);
  assert.equal(sanitizeURL(maximum), maximum);
  assert.equal(sanitizeURL(`${maximum}z`), null);
});

test("extracts normalized visible text and distinct eligible headings", () => {
  const body = element("body", {}, element("main", {},
    element("h1", {}, " One ", element("span", {}, "heading")),
    element("h2", {}, "One heading"),
    element("p", {}, "Useful  synthetic\nbody text.")));
  assert.deepEqual(plain(extractPage(document(body))), {
    title: "Synthetic title", headings: ["One heading"],
    excerpt: "One heading One heading Useful synthetic body text.", wordCount: 8
  });
});

test("never enters hidden, editable, form, frame or UI chrome subtrees", () => {
  const blocked = ["script", "style", "noscript", "template", "nav", "footer", "aside", "form", "input", "textarea", "select", "button", "iframe", "object"];
  const children = blocked.map((tag) => element(tag, {}, element("h1", {}, "SENTINEL")));
  for (const attrs of [{ hidden: "" }, { inert: "" }, { "aria-hidden": "true" }, { contenteditable: "" },
    { role: "navigation" }, { style: { display: "none" } }, { style: { visibility: "hidden" } },
    { style: { opacity: "0" } }, { style: { contentVisibility: "hidden" } }]) {
    children.push(element("div", attrs, element("h2", {}, "SENTINEL")));
  }
  const result = extractPage(document(element("body", {}, ...children, element("p", {}, "Allowed text"))));
  assert.equal(result.excerpt, "Allowed text");
  assert.deepEqual(plain(result.headings), []);
});

test("checks ancestors and prefers meaningful roots with tiny-root fallback", () => {
  const body = element("body", {}, element("main", {}, "tiny"), element("p", {}, "Fallback ".repeat(20)));
  assert.match(extractPage(document(body)).excerpt, /Fallback/);
  const meaningful = element("body", {}, "Outside text", element("article", {}, "Article ".repeat(20)));
  assert.doesNotMatch(extractPage(document(meaningful)).excerpt, /Outside/);
  const hiddenDocument = document(element("body", {}, "SENTINEL"));
  hiddenDocument.body.parentElement.style.display = "none";
  assert.equal(extractPage(hiddenDocument).excerpt, "");
});

test("caps title, headings, words and characters with final accurate word count", () => {
  const headings = Array.from({ length: 40 }, (_, index) => element("h2", {}, `${index} ${"h".repeat(300)}`));
  const result = extractPage(document(element("body", {}, ...headings, "word ".repeat(2000)), "t".repeat(600)));
  assert.equal(result.title.length, 512);
  assert.equal(result.headings.length, 30);
  assert.ok(result.headings.every((heading) => heading.length === 250));
  assert.ok(result.excerpt.length <= 12000);
  assert.ok(result.wordCount <= 1000);
  assert.equal(result.wordCount, result.excerpt.split(/\s+/).filter(Boolean).length);
  assert.equal(extractPage(document(element("body", {}, "word ".repeat(2000)))).wordCount, 1000);
});

test("final title and heading truncation cannot leave trailing whitespace", () => {
  const title = `${"t".repeat(511)} next`;
  const heading = `${"h".repeat(249)} next`;
  const result = extractPage(document(element("body", {}, element("h1", {}, heading),
    element("h2", {}, "h".repeat(249))), title));
  assert.equal(result.title, "t".repeat(511));
  assert.deepEqual(plain(result.headings), ["h".repeat(249)]);
  assert.equal(result.title, result.title.trim());
  assert.ok(result.headings.every((text) => text === text.trim()));
});

test("closed details includes only first direct summary, never hidden direct text or descendants", () => {
  const forbiddenText = { nodeType: 3, get nodeValue() { throw new Error("Closed details text read"); } };
  const result = extractPage(document(element("body", {},
    element("details", {}, forbiddenText,
      element("div", {}, element("summary", {}, "NESTED_SENTINEL")),
      element("summary", {}, "Visible ", element("h2", {}, "summary heading")),
      element("summary", {}, "SECOND_SENTINEL"),
      element("h1", {}, "HIDDEN_SENTINEL"), "DIRECT_SENTINEL"),
    element("details", {}, "NO_SUMMARY_SENTINEL"),
    element("p", {}, "Outside"))));
  assert.equal(result.excerpt, "Visible summary heading Outside");
  assert.deepEqual(plain(result.headings), ["summary heading"]);
});

test("open details includes normal content and nested closed details remains filtered", () => {
  const result = extractPage(document(element("body", {}, element("details", { open: "" },
    "Open direct text", element("summary", {}, "Open summary"), element("p", {}, "Open paragraph"),
    element("details", {}, element("summary", {}, "Nested summary"), "NESTED_SENTINEL")))));
  assert.equal(result.excerpt, "Open direct text Open summary Open paragraph Nested summary");
  const hiddenSummary = extractPage(document(element("body", {}, element("details", {},
    element("summary", { hidden: "" }, "HIDDEN_SUMMARY"), element("summary", {}, "SECOND_SENTINEL")))));
  assert.equal(hiddenSummary.excerpt, "");
});

test("empty pages and bounded deep/wide DOMs complete without unrestricted traversal", () => {
  assert.equal(extractPage({ title: "", body: null }).excerpt, "");
  let deep = element("p", {}, "TOO_DEEP");
  for (let index = 0; index < 300; index += 1) deep = element("div", {}, deep);
  assert.equal(extractPage(document(element("body", {}, deep))).excerpt, "");
  const wide = element("body", {}, ...Array.from({ length: 21000 }, () => element("span")), "TOO_LATE");
  assert.equal(extractPage(document(wide)).excerpt, "");
  let reads = 0;
  const whitespace = Array.from({ length: 100 }, () => ({
    nodeType: 3,
    get nodeValue() { reads += 1; return " ".repeat(12000); }
  }));
  assert.equal(extractPage(document(element("body", {}, ...whitespace, "TOO_LATE"))).excerpt, "");
  assert.equal(reads, 21);
});
