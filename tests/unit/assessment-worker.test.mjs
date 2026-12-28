import assert from "node:assert/strict";
import test from "node:test";
import { createAssessmentController, pageKey, validContent } from "../../apps/chrome-extension/assessment/worker.js";

const content = { title: "Synthetic", description: null, headings: ["One"], excerpt: "Text" };
const sender = (values = {}) => ({ id: "eclipse", frameId: 0, documentId: "doc", documentLifecycle: "active", tab: { id: 7, incognito: false }, ...values });
const sourceUrl = "https://example.com/a?q=1";

function setup(t, { connected = true, active = true } = {}) {
  const state = {
    frame: { documentId: "doc", url: sourceUrl }, sent: [], messages: [], connected,
    policy: { revision: 5, sessionActive: active, strictAlways: false, sessionEndsAt: null, hasTasks: true, ai: { phase: "ready" }, display: "indicator", excerptChars: 1000, timeoutMs: 20000 },
    answer: () => ({ outcome: "assess", revision: 5 })
  };
  globalThis.chrome = {
    runtime: { id: "eclipse", getURL: (path) => `chrome-extension://eclipse/${path}` },
    webNavigation: { async getFrame() { return state.frame; } },
    tabs: { async query() { return [{ id: 7 }, { id: 8 }]; }, async sendMessage(tab, message, options) { state.messages.push({ tab, message, options }); throw new Error("no receiver"); } }
  };
  t.after(() => { delete globalThis.chrome; });
  state.controller = createAssessmentController({
    connection: { connect() {}, status: () => "connected", async request(type, payload) { state.sent.push({ type, payload }); return state.answer(type); } },
    enforcement: { async load() {}, connected: () => state.connected, policy: () => state.policy, strictHeld: () => false }
  });
  return state;
}

test("page keys ignore tracking and scrolling, but not content parameters or app routes", async () => {
  const key = await pageKey("https://example.com/a?b=2&a=1");
  assert.match(key, /^[0-9a-f]{64}$/);
  for (const same of ["https://example.com/a?a=1&b=2", "https://example.com/a?a=1&b=2&utm_source=x&fbclid=y#part"]) assert.equal(await pageKey(same), key);
  for (const other of ["https://example.com/a?a=1&b=3", "https://example.com/b?a=1&b=2", "https://example.com/a?a=1&b=2#/route"]) assert.notEqual(await pageKey(other), key);
});

test("page content is accepted only with the documented fields and limits", () => {
  assert.equal(validContent(content), true);
  for (const value of [null, {}, { ...content, extra: 1 }, { ...content, title: "x".repeat(201) }, { ...content, headings: [1] }, { ...content, excerpt: "x".repeat(4001) }]) {
    assert.equal(validContent(value), false);
  }
});

test("a preflight sends a sanitized address and a digest", async (t) => {
  const state = setup(t);
  state.frame.url = "https://user:pass@example.com/a?q=1&token=synthetic-secret";
  const answer = await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl: state.frame.url }, sender());
  assert.deepEqual(answer, { ok: true, outcome: "assess", revision: 5, display: "indicator", excerptChars: 1000, timeoutMs: 20000 });
  assert.doesNotMatch(JSON.stringify(state.sent), /synthetic-secret|user|pass/);
});

test("private windows are answered without any request", async (t) => {
  const state = setup(t);
  const answer = await state.controller.handle({ type: "ECLIPSE_ASSESS", sourceUrl, content }, sender({ tab: { id: 7, incognito: true } }));
  assert.equal(answer.decision.action, "allow");
  assert.deepEqual(state.sent, []);
});

test("nothing is sent without a session or a connection", async (t) => {
  let state = setup(t, { active: false });
  assert.equal((await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender())).decision.source, "inactive");
  assert.deepEqual(state.sent, []);
  state = setup(t, { connected: false });
  assert.equal((await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender())).code, "desktop_unavailable");
  assert.deepEqual(state.sent, []);
});

test("other frames, extensions, prerendered and outdated documents are refused", async (t) => {
  const state = setup(t);
  for (const bad of [sender({ frameId: 3 }), sender({ id: "other" }), sender({ documentLifecycle: "prerender" }), sender({ tab: undefined })]) {
    assert.equal((await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, bad)).code, "invalid");
  }
  assert.equal((await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender({ documentId: "old" }))).code, "superseded");
  assert.equal((await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl: "https://example.com/forged" }, sender())).code, "superseded");
  assert.deepEqual(state.sent, []);
});

test("a decision is dropped if the page, policy or connection changed meanwhile", async (t) => {
  const decision = { action: "block", source: "ai", message: "", revision: 5 };
  for (const [label, change] of [
    ["none", () => {}],
    ["route", (state) => { state.frame = { documentId: "doc", url: "https://example.com/b" }; }],
    ["document", (state) => { state.frame = { documentId: "new", url: sourceUrl }; }],
    ["closed tab", (state) => { state.frame = null; }],
    ["policy", (state) => { state.policy = { ...state.policy, revision: 6 }; }],
    ["connection", (state) => { state.connected = false; }]
  ]) {
    const state = setup(t);
    state.answer = () => { change(state); return decision; };
    const answer = await state.controller.handle({ type: "ECLIPSE_ASSESS", sourceUrl, content }, sender());
    if (label === "none") assert.deepEqual(answer, { ok: true, decision });
    else assert.equal(answer.code, "superseded", label);
  }
});

test("internal errors are not passed to the page", async (t) => {
  const state = setup(t);
  state.answer = () => { throw Object.assign(new Error("internal detail"), { code: "timeout" }); };
  assert.deepEqual(await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender()), { ok: false, code: "timeout", message: "Eclipse could not answer." });
});

test("tabs hear about relevant changes only", async (t) => {
  const state = setup(t);
  await state.controller.changed();
  assert.deepEqual(state.messages.map(({ tab }) => tab), [7, 8]);
  state.messages.length = 0;
  state.policy = { ...state.policy, ai: { phase: "loading" } };
  await state.controller.changed();
  assert.equal(state.messages.length, 0);
  state.policy = { ...state.policy, ai: { phase: "failed" } };
  await state.controller.changed();
  assert.equal(state.messages.length, 0);
  state.policy = { ...state.policy, ai: { phase: "ready" } };
  await state.controller.changed();
  assert.equal(state.messages.length, 2, "AI became available");
  state.messages.length = 0;
  state.connected = false;
  await state.controller.changed();
  assert.equal(state.messages[0].message.active, false);
  state.controller.route({ tabId: 7, frameId: 0, documentId: "doc" });
  assert.equal(state.messages.length, 2, "no route messages without enforcement");
});
