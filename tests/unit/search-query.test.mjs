import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";

const context = { URL };
runInNewContext(await readFile(new URL("../../apps/chrome-extension/extraction/search-query.js", import.meta.url), "utf8"), context);
const { sanitizeURL, parseSearchQuery } = context.EclipseExtraction;
const plain = (value) => JSON.parse(JSON.stringify(value));
test("search helpers load without DOM globals in one namespace", () => {
  assert.deepEqual(Object.keys(context).sort(), ["EclipseExtraction", "URL"]);
  assert.deepEqual(Object.keys(context.EclipseExtraction).sort(), ["parseSearchQuery", "sanitizeURL"]);
});
for (const [provider, hosts, path, parameter] of [
  ["Google", ["google.com", "www.google.com"], "/search", "q"],
  ["Bing", ["bing.com", "www.bing.com"], "/search", "q"],
  ["DuckDuckGo", ["duckduckgo.com", "www.duckduckgo.com"], "/", "q"],
  ["Yahoo", ["search.yahoo.com"], "/search", "p"],
  ["YouTube", ["youtube.com", "www.youtube.com", "m.youtube.com"], "/results", "search_query"]
]) {
  test(`recognizes ${provider} submitted query without double decoding`, () => {
    for (const host of hosts) for (const scheme of ["http", "https"]) {
      assert.deepEqual(plain(parseSearchQuery(`${scheme}://${host}${path}?${parameter}=space++science%09`)), { searchProvider: provider, searchQuery: "space science" });
      assert.equal(parseSearchQuery(`${scheme}://${host}${path}?${parameter}=%2520`).searchQuery, "%20");
      assert.equal(parseSearchQuery(`${scheme}://${host}/other?${parameter}=example`).searchProvider, null);
      assert.equal(parseSearchQuery(`${scheme}://${host}.example.org${path}?${parameter}=example`).searchProvider, null);
    }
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
test("sanitizes credentials, queries, fragments and obvious sensitive paths", () => {
  assert.equal(sanitizeURL("https://user:secret@example.org/article?q=private#secret"), "https://example.org/article");
  for (const path of ["reset/abc", "password-reset/abc", "%74oken/abc", "session/abc", "api-key/abc", "user%40example.org/private", "a".repeat(32)]) {
    assert.equal(sanitizeURL(`https://example.org/${path}?secret=x`), "https://example.org/[redacted]");
  }
  assert.equal(sanitizeURL("http://example.org:8080/articles/hello%20world"), "http://example.org:8080/articles/hello%20world");
  for (const raw of [null, "not a URL", "chrome://settings", "https://example.org/%ZZ", "https://example.org/%FF"]) assert.equal(sanitizeURL(raw), null);
  assert.equal(sanitizeURL(`https://example.org/${"z".repeat(2048)}`), "https://example.org/");
  const maximum = `https://example.org/${"z".repeat(2028)}`;
  assert.equal(maximum.length, 2048);
  assert.equal(sanitizeURL(maximum), maximum);
  assert.equal(sanitizeURL(`${maximum}z`), "https://example.org/");
});
