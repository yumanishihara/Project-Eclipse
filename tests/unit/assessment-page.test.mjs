// What the page script reads, and when. The real pages are covered by the browser tests.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const source = readFileSync(new URL("../../apps/chrome-extension/assessment/content.js", import.meta.url), "utf8");

// Opens a page for which the desktop application gives this answer. Notes every access to it.
async function visit(outcome) {
  const reads = [];
  const sent = [];
  const note = (name, value) => { reads.push(name); return value; };
  const document = new Proxy({ readyState: "complete", visibilityState: "visible", documentElement: {}, addEventListener() {} }, {
    get: (target, name) => name in target ? target[name] : note(String(name), "synthetic secret")
  });
  let done;
  const assessed = new Promise((resolve) => { done = resolve; });
  const context = {
    document, location: { href: "https://mail.example/inbox?token=synthetic", protocol: "https:" },
    crypto: globalThis.crypto, setTimeout: (work, delay) => setTimeout(work, Math.min(delay, 5)).unref(), clearTimeout, setInterval: () => 0, clearInterval() {},
    addEventListener() {}, MutationObserver: class { observe() {} disconnect() {} },
    chrome: {
      extension: { inIncognitoContext: false },
      runtime: {
        id: "eclipse", onMessage: { addListener() {} },
        async sendMessage(message) {
          sent.push(message);
          if (message.type === "ECLIPSE_PREFLIGHT") return { ok: true, outcome, revision: 1, display: "none", excerptChars: 100, timeoutMs: 1000 };
          done();
          return { ok: true, decision: { action: "allow", source: "ai", revision: 1 } };
        }
      }
    },
    EclipseAssessment: {
      excerpt: () => note("excerpt", ""), visible: () => true, hasPasswordField: () => note("password field", false),
      stableTitle: (title) => title, changed: () => false,
      createOverlay: () => ({ clear() {}, assessing() {}, blocked() {}, note() {}, kind: () => "none" })
    },
    EclipseExtraction: { extractPage: () => note("metadata", { title: "synthetic secret", metaDescription: null, headings: [] }) }
  };
  context.top = context.self = context;
  vm.runInNewContext(source, context);
  await assessed;
  return { reads, request: sent.find(({ type }) => type === "ECLIPSE_ASSESS") };
}

test("nothing of a private website is read: no title, text, heading or field", async () => {
  const { reads, request } = await visit("private");
  assert.deepEqual(reads, []);
  assert.equal(request.private, true);
  assert.equal("content" in request, false);
});

test("an ordinary page is read as before", async () => {
  const { reads, request } = await visit("assess");
  for (const expected of ["title", "password field", "metadata", "excerpt"]) assert.ok(reads.includes(expected), expected);
  assert.equal(request.content.title, "synthetic secret");
  assert.equal("private" in request, false);
});
