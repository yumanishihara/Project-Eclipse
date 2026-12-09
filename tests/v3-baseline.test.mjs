import assert from "node:assert/strict";
import test from "node:test";
import { readFile } from "node:fs/promises";
import vm from "node:vm";
import { validateSnapshot } from "../apps/chrome-extension/chrome-extension/extraction/cache.js";
import { createBlockingRules, classifyBlockingRules } from "../apps/chrome-extension/chrome-extension/blocking/rules.js";

const root = new URL("../apps/chrome-extension/chrome-extension/", import.meta.url);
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

test("V3 head metadata prefers first usable standard description over earlier OG metadata", () => {
  const result = extract({ head: [meta("OG fallback", { property: "og:description" }), meta(" \n "), meta(" First\n standard ", { name: "DeScRiPtIoN" }), meta("Second standard")] });
  assert.deepEqual(result, { title: "Synthetic title", metaDescription: "First standard", headings: [] });
});
test("V3 uses first usable OG description only when standard metadata is absent or blank", () => {
  assert.equal(extract({ head: [meta(" "), meta(" First\n OG ", { property: "OG:DESCRIPTION" }), meta("Second OG", { property: "og:description" })] }).metaDescription, "First OG");
});
test("V3 missing metadata never reads body prose or falls back to copyright text", () => {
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
test("V3 metadata bounds use UTF-16 units without splitting surrogate pairs", () => {
  const result = extract({ title: `${"t".repeat(199)}\u{1F680}`, head: [meta(`${"d".repeat(499)}\u{1F680}`)], body: [element("h1", {}, [text(`${"h".repeat(199)}\u{1F680}`)])] });
  assert.equal(result.title, "t".repeat(199));
  assert.equal(result.metaDescription, "d".repeat(499));
  assert.deepEqual(result.headings, ["h".repeat(199)]);
});
test("V3 heading caps deduplicate after truncation and retain main-region DOM order", () => {
  const headings = [element("h1", {}, [text("x".repeat(201))]), element("h2", {}, [text(`${"x".repeat(200)}different`)])];
  for (let i = 0; i < 20; i += 1) headings.push(element("h3", {}, [text(`Heading ${i}`)]));
  const result = extract({ body: [element("nav", {}, [element("h1", {}, [text("Navigation sentinel")])]), element("h2", {}, [text("Outside main")]), element("main", {}, headings)] });
  assert.deepEqual(result.headings, ["x".repeat(200), ...Array.from({ length: 14 }, (_, i) => `Heading ${i}`)]);
});
test("V3 head candidate work is bounded and never scans body meta tags", () => {
  const result = extract({ head: [...Array.from({ length: 100 }, () => element("meta", { name: "other" })), meta("Over budget")], body: [meta("Body description sentinel")] });
  assert.equal(result.metaDescription, null);
});
test("V3 empty metadata remains empty rather than invented prose", () => {
  assert.deepEqual(extract({ title: "", body: [] }), { title: "", metaDescription: null, headings: [] });
});

const raw = "https://example.test/article?discard=synthetic#section";
const snapshot = (changes = {}) => ({ url: "https://example.test/article", title: "Synthetic title", metaDescription: null, headings: [], searchQuery: null, searchProvider: null, capturedAt: "2026-11-26T20:00:00.000Z", ...changes });
test("V3 validator accepts exactly seven bounded fields including empty optional metadata", () => {
  assert.deepEqual(validateSnapshot(snapshot(), raw), snapshot());
  const maximum = snapshot({ title: "t".repeat(200), metaDescription: "d".repeat(500), headings: Array.from({ length: 15 }, (_, i) => `${i}`.padEnd(200, "h")) });
  assert.deepEqual(validateSnapshot(maximum, raw), maximum);
  assert.notEqual(validateSnapshot(maximum, raw), maximum);
});
for (const [name, change] of [
  ["legacy excerpt and wordCount", (p) => ({ ...p, excerpt: "legacy body text", wordCount: 3 })],
  ["missing metaDescription", (p) => { delete p.metaDescription; return p; }],
  ["extra identity field", (p) => ({ ...p, tabId: 9 })],
  ["oversized title", (p) => ({ ...p, title: "t".repeat(201) })],
  ["oversized description", (p) => ({ ...p, metaDescription: "d".repeat(501) })],
  ["empty description string", (p) => ({ ...p, metaDescription: "" })],
  ["too many headings", (p) => ({ ...p, headings: Array.from({ length: 16 }, (_, i) => `Heading ${i}`) })],
  ["oversized heading", (p) => ({ ...p, headings: ["h".repeat(201)] })],
  ["duplicate headings", (p) => ({ ...p, headings: ["same", "same"] })],
  ["raw URL", (p) => ({ ...p, url: raw })],
  ["invalid timestamp", (p) => ({ ...p, capturedAt: "not a timestamp" })],
  ["spoofed search", (p) => ({ ...p, searchQuery: "synthetic", searchProvider: "Google" })]
]) {
  test(`V3 validator rejects ${name}`, () => { assert.throws(() => validateSnapshot(change(snapshot()), raw)); });
}
for (const [url, provider] of [
  ["https://www.google.com/search?q=synthetic+robot", "Google"],
  ["https://www.bing.com/search?q=synthetic+robot", "Bing"],
  ["https://duckduckgo.com/?q=synthetic+robot", "DuckDuckGo"],
  ["https://search.yahoo.com/search?p=synthetic+robot", "Yahoo"],
  ["https://m.youtube.com/results?search_query=synthetic+robot", "YouTube"]
]) {
  test(`V3 preserves recognized submitted ${provider} search`, () => {
    const payload = snapshot({ url: globalThis.EclipseExtraction.sanitizeURL(url), searchQuery: "synthetic robot", searchProvider: provider });
    assert.deepEqual(validateSnapshot(payload, url), payload);
  });
}
test("V3 rejects arbitrary q parameters and provider-spoof hosts", () => {
  for (const url of ["https://google.com.example.test/search?q=synthetic", "https://example.test/?q=synthetic", "https://google.com/article?q=synthetic"]) {
    const payload = snapshot({ url: globalThis.EclipseExtraction.sanitizeURL(url) });
    assert.deepEqual(validateSnapshot(payload, url), payload);
    assert.throws(() => validateSnapshot({ ...payload, searchQuery: "synthetic", searchProvider: "Google" }, url));
  }
});
test("V3 root retains popup, two independent switches and only Phase4 permission/version changes", async () => {
  const manifest = JSON.parse(await readFile(new URL("manifest.json", root), "utf8"));
  const html = await readFile(new URL("popup/popup.html", root), "utf8");
  assert.equal(manifest.manifest_version, 3);
  assert.equal(manifest.action.default_popup, "popup/popup.html");
  assert.equal(manifest.side_panel.default_path, "sidepanel/sidepanel.html");
  assert.ok(Number(manifest.minimum_chrome_version.split(".")[0]) >= 116);
  assert.deepEqual([...manifest.permissions].sort(), ["declarativeNetRequestWithHostAccess", "sidePanel", "storage", "webNavigation"].sort());
  assert.equal((html.match(/role="switch"/g) ?? []).length, 2);
  assert.match(html, /src="popup\.js"/);
  assert.match(html, /src="extraction-control\.js"/);
  assert.deepEqual(manifest.content_scripts[0].matches, ["http://*/*", "https://*/*"]);
  assert.equal(manifest.content_scripts[0].all_frames, false);
  assert.deepEqual(manifest.host_permissions, ["youtube.com", "instagram.com", "x.com", "tiktok.com", "facebook.com"].map((domain) => `*://*.${domain}/*`));
  assert.equal(manifest.web_accessible_resources.some(({ resources }) => resources.some((path) => path.startsWith("sidepanel/"))), false);
});
test("V3 DNR helper preserves all five stable IDs/domains and main-frame redirects", () => {
  const domains = ["youtube.com", "instagram.com", "x.com", "tiktok.com", "facebook.com"];
  const rules = createBlockingRules();
  assert.deepEqual(rules, domains.map((domain, index) => ({ id: index + 1, priority: 1, action: { type: "redirect", redirect: { extensionPath: "/pages/blocked.html" } }, condition: { requestDomains: [domain], resourceTypes: ["main_frame"] } })));
  assert.equal(classifyBlockingRules(rules), "on");
  assert.equal(classifyBlockingRules([]), "off");
  assert.equal(classifyBlockingRules(rules.slice(1)), "inconsistent");
});
