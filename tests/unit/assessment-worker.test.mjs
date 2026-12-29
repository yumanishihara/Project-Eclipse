import assert from "node:assert/strict";
import test from "node:test";
import { createAssessmentController, pageKey, validContent } from "../../apps/chrome-extension/assessment/worker.js";

const content = { title: "Synthetic", description: null, headings: ["One"], excerpt: "Text" };
const sender = (values = {}) => ({ id: "eclipse", frameId: 0, documentId: "doc", documentLifecycle: "active", tab: { id: 7, incognito: false }, ...values });
const sourceUrl = "https://example.com/a?q=1";

function setup(t, { connected = true, active = true } = {}) {
  const state = {
    frame: { documentId: "doc", url: sourceUrl }, sent: [], messages: [], badge: [], connected, strictHeld: false,
    tab: { id: 7, windowId: 1, active: true }, window: { focused: true, state: "normal" },
    policy: { revision: 5, strict: [], sessionActive: active, strictAlways: false, gate: false, limits: [], sessionEndsAt: null, hasTasks: true, ai: { phase: "ready" }, display: "indicator", excerptChars: 1000, timeoutMs: 20000 },
    answer: () => ({ outcome: "assess", revision: 5 })
  };
  globalThis.chrome = {
    runtime: { id: "eclipse", getURL: (path) => `chrome-extension://eclipse/${path}` },
    webNavigation: { async getFrame() { return state.frame; } },
    windows: { async get() { return state.window; } },
    action: { async setBadgeText(value) { state.badge.push(value); }, async setBadgeBackgroundColor() {}, async setTitle({ title }) { state.title = title; } },
    tabs: { async get() { if (!state.tab) throw new Error("closed"); return state.tab; },
      async query(filter) { return filter.active ? [state.tab].filter(Boolean) : [{ id: 7 }, { id: 8 }]; }, async sendMessage(tab, message, options) { state.messages.push({ tab, message, options }); throw new Error("no receiver"); } }
  };
  t.after(() => { delete globalThis.chrome; });
  state.controller = createAssessmentController({
    connection: { connect() {}, status: () => "connected", async request(type, payload) { state.sent.push({ type, payload }); return state.answer(type); } },
    enforcement: { async load() {}, connected: () => state.connected, policy: () => state.policy, strictHeld: () => state.strictHeld,
      limitHeld: () => Boolean(state.limitHeld),
      interrupted: () => Boolean(state.interrupted), healthy: () => state.healthy ?? true, sessionActive: () => state.connected && state.policy.sessionActive }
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

const windows = [["regular", { id: 7, incognito: false }, false], ["Incognito", { id: 7, incognito: true }, true], ["unknown", { id: 7 }, true]];

test("every request says whether the page is an Incognito page, and unknown counts as yes", async (t) => {
  for (const [label, tab, incognito] of windows) {
    const state = setup(t);
    state.answer = (type) => type === "assess" ? { action: "allow", source: "ai", revision: 5 } : { outcome: "assess", revision: 5 };
    await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender({ tab }));
    await state.controller.handle({ type: "ECLIPSE_ASSESS", sourceUrl, content }, sender({ tab }));
    assert.deepEqual(state.sent.map(({ type, payload }) => [type, payload.incognito]), [["preflight", incognito], ["assess", incognito]], label);
  }
});

test("a decision about an Incognito page is dropped when the page is not in use any more", async (t) => {
  for (const [label, tab, incognito] of windows) {
    for (const [reason, leave] of [
      ["other window", async (state) => { state.window.focused = false; await state.controller.updateFocus(); }],
      ["other tab", async (state) => { state.tab = { id: 8, windowId: 1, active: true }; await state.controller.updateFocus(); }],
      ["closed or new document", async (state) => { state.controller.leaveTab(7); }],
      ["new route", async (state) => {
        state.frame.url = "https://example.com/b";
        await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl: state.frame.url }, sender({ tab }));
      }]
    ]) {
      const state = setup(t);
      state.answer = (type) => type === "assess" ? { action: "block", source: "ai", revision: 5 } : { outcome: "assess", revision: 5 };
      await state.controller.updateFocus();
      await state.controller.handle({ type: "ECLIPSE_ASSESS", sourceUrl, content }, sender({ tab }));
      const { context } = state.sent[0].payload;
      state.sent.length = 0;
      await leave(state);
      const dropped = state.sent.filter(({ type }) => type === "cancel").map(({ payload }) => payload.context);
      assert.deepEqual(dropped, incognito ? [context] : [], `${label}: ${reason}`);
    }
  }
});

test("an answer about an Incognito page that arrives too late is dropped everywhere", async (t) => {
  const state = setup(t);
  state.answer = (type) => { if (type === "assess") state.tab.active = false; return { action: "block", source: "ai", revision: 5 }; };
  const answer = await state.controller.handle({ type: "ECLIPSE_ASSESS", sourceUrl, content }, sender({ tab: { id: 7, incognito: true } }));
  assert.equal(answer.code, "inactive");
  assert.deepEqual(state.sent.map(({ type }) => type), ["assess", "cancel"]);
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
  for (const [label, change, code = "superseded"] of [
    ["none", () => {}],
    ["route", (state) => { state.frame = { documentId: "doc", url: "https://example.com/b" }; }],
    ["document", (state) => { state.frame = { documentId: "new", url: sourceUrl }; }],
    ["closed tab", (state) => { state.frame = null; }],
    ["policy", (state) => { state.policy = { ...state.policy, revision: 6 }; }],
    ["connection", (state) => { state.connected = false; }],
    ["other tab", (state) => { state.tab.active = false; }, "inactive"],
    ["other window", (state) => { state.window.focused = false; }, "inactive"],
    ["closed", (state) => { state.tab = null; }, "inactive"]
  ]) {
    const state = setup(t);
    state.answer = () => { change(state); return decision; };
    const answer = await state.controller.handle({ type: "ECLIPSE_ASSESS", sourceUrl, content }, sender());
    if (label === "none") assert.deepEqual(answer, { ok: true, decision });
    else assert.equal(answer.code, code, label);
  }
});

test("only the page in use is read, but rules cover every page", async (t) => {
  for (const change of [(state) => { state.tab.active = false; }, (state) => { state.window.focused = false; }, (state) => { state.window.state = "minimized"; }]) {
    const state = setup(t);
    change(state);
    assert.equal((await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender())).code, "inactive");
    assert.equal((await state.controller.handle({ type: "ECLIPSE_ASSESS", sourceUrl, content }, sender())).code, "inactive");
    assert.deepEqual(state.sent.map(({ type }) => type), ["preflight"]);
    const decision = { action: "block", source: "strict", message: "", revision: 5 };
    state.answer = () => ({ outcome: "decided", decision });
    assert.equal((await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender())).decision, decision);
  }
});

test("the answer to a dispute is dropped if anything it depends on changed", async (t) => {
  const result = { outcome: "accepted", message: "", expiresAt: 1, revision: 5 };
  const message = { type: "ECLIPSE_DISPUTE", sourceUrl, assessmentId: "a", explanation: "because" };
  for (const [label, change] of [
    ["none", () => {}],
    ["tab switch", (state) => { state.tab.active = false; }],
    ["route", (state) => { state.frame = { documentId: "doc", url: "https://example.com/b" }; }],
    ["document", (state) => { state.frame = { documentId: "new", url: sourceUrl }; }],
    ["policy", (state) => { state.policy = { ...state.policy, revision: 6 }; }],
    ["A-B-A", (state) => { state.policy = { ...state.policy, revision: 7 }; }],
    ["connection", (state) => { state.connected = false; }]
  ]) {
    const state = setup(t);
    state.answer = () => { change(state); return result; };
    const answer = await state.controller.handle(message, sender());
    if (["none", "tab switch"].includes(label)) assert.deepEqual(answer, { ok: true, result }, label);
    else assert.equal(answer.code, "superseded", label);
  }
  const state = setup(t);
  state.policy = { ...state.policy, sessionActive: false, strictAlways: true };
  assert.equal((await state.controller.handle(message, sender())).code, "superseded", "no disputes without a session");
  assert.deepEqual(state.sent, []);
});

test("requests of a page that is left are cancelled in the desktop application", async (t) => {
  for (const [label, leave] of [
    ["page", (state) => state.controller.handle({ type: "ECLIPSE_CANCEL" }, sender())],
    ["tab", (state) => state.controller.leaveTab(7)]
  ]) {
    const state = setup(t);
    let finish;
    state.answer = (type) => type === "assess" ? new Promise((resolve) => { finish = resolve; }) : null;
    const running = state.controller.handle({ type: "ECLIPSE_ASSESS", sourceUrl, content }, sender());
    while (!finish) await new Promise((resolve) => setTimeout(resolve, 1));
    await leave(state);
    const [assess, cancel] = state.sent;
    assert.deepEqual([cancel?.type, cancel?.payload.context], ["cancel", assess.payload.context], label);
    finish({ action: "allow", revision: 5 });
    await running;
    await leave(state);
    assert.equal(state.sent.length, 2, "nothing is left to cancel");
  }
});

test("the tab in use and the one before learn about a switch", async (t) => {
  const state = setup(t);
  const log = () => state.messages.splice(0).map(({ tab, message }) => `${tab} ${message.type} ${message.revision ?? ""}`.trim());
  await state.controller.updateFocus();
  assert.deepEqual(log(), ["7 ECLIPSE_ACTIVE 5"]);
  state.tab = { id: 8, windowId: 1, active: true };
  await state.controller.updateFocus();
  assert.deepEqual(log(), ["7 ECLIPSE_INACTIVE", "8 ECLIPSE_ACTIVE 5"]);
  state.window.focused = false;
  await state.controller.updateFocus();
  assert.deepEqual(log(), ["8 ECLIPSE_INACTIVE"]);
  await state.controller.updateFocus();
  assert.deepEqual(log(), []);
});

test("leaving a tab is noticed after a navigation and when changes follow each other quickly", async (t) => {
  let state = setup(t);
  const left = () => state.messages.splice(0).filter(({ message }) => message.type === "ECLIPSE_INACTIVE").map(({ tab }) => tab);
  await state.controller.updateFocus();
  state.controller.leaveTab(7); // A new document in the same tab.
  state.tab = { id: 8, windowId: 1, active: true };
  await state.controller.updateFocus();
  assert.deepEqual(left(), [7]);

  // The tab was never announced as the one in use, but its page is being checked.
  state = setup(t);
  let finish;
  state.answer = (type) => type === "assess" ? new Promise((resolve) => { finish = resolve; }) : null;
  const running = state.controller.handle({ type: "ECLIPSE_ASSESS", sourceUrl, content }, sender());
  while (!finish) await new Promise((resolve) => setTimeout(resolve, 1));
  state.tab = { id: 8, windowId: 1, active: true };
  await state.controller.updateFocus();
  assert.deepEqual(left(), [7]);
  finish({ action: "allow", revision: 5 });
  await running;
  await state.controller.updateFocus();
  assert.deepEqual(left(), []);
});

test("the reason for not checking pages is announced once", async (t) => {
  const state = setup(t);
  state.answer = () => ({ outcome: "decided", decision: { action: "allow", source: "fallback", message: "AI is off.", revision: 5 } });
  const ask = async () => (await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender())).announce;
  assert.deepEqual([await ask(), await ask()], [true, false]);
});

test("a reason that Eclipse cannot help is announced on every page", async (t) => {
  for (const [ai, expected] of [[{ phase: "failed" }, true], [{ phase: "suspended" }, true], [{ phase: "loading" }, true], [{ phase: "noRuntime" }, true],
    [{ phase: "noModel", message: "The file is missing." }, true], [{ phase: "noModel", message: null }, false], [{ phase: "off" }, false]]) {
    const state = setup(t);
    state.policy = { ...state.policy, ai };
    state.answer = () => ({ outcome: "decided", decision: { action: "allow", source: "fallback", message: "Reason.", revision: 5 } });
    const ask = async () => (await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender())).announce;
    assert.deepEqual([await ask(), await ask()], [true, expected], ai.phase);
  }
});

test("the button of the extension shows whether the session is enforced", async (t) => {
  const state = setup(t);
  const shown = async (change) => { Object.assign(state, change); await state.controller.changed(); return state.badge.at(-1)?.text; };
  const ai = (phase) => ({ policy: { ...state.policy, ai: { phase, message: null } } });
  assert.equal(await shown({}), "");
  for (const [phase, text] of [["loading", "…"], ["ready", ""], ["failed", "!"], ["ready", ""], ["suspended", "!"], ["off", ""], ["noModel", ""]]) assert.equal(await shown(ai(phase)), text, phase);
  assert.equal(await shown({ healthy: false }), "!");
  assert.equal(await shown({ healthy: true, connected: false, interrupted: true }), "!");
  assert.match(state.title, /Not connected/);
  assert.equal(await shown({ interrupted: false }), "", "closed on purpose");
  assert.equal(state.title, "Project Eclipse");
  await shown({ connected: true, ...ai("failed") });
  state.policy = { ...state.policy, sessionActive: false };
  assert.equal(await shown({}), "", "no session");
});

test("a page without a decision is marked, and the mark ends with a decision", async (t) => {
  const state = setup(t);
  for (const [source, text] of [["fallback", "!"], ["ai", null]]) {
    state.answer = () => ({ action: "allow", source, message: "", revision: 5 });
    await state.controller.handle({ type: "ECLIPSE_ASSESS", sourceUrl, content }, sender());
    assert.deepEqual(state.badge.at(-1), { tabId: 7, text });
  }
});

test("a lost connection is named during a session, and only then", async (t) => {
  const state = setup(t, { connected: false });
  const ask = () => state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender());
  assert.equal((await ask()).code, "desktop_unavailable");
  state.interrupted = true;
  const answer = await ask();
  assert.equal(answer.code, "interrupted");
  assert.match(answer.message, /not checked until it is back/);
  assert.equal(state.sent.length, 0);
});

test("a page is recognized although the browser hides parts of its address from it", async (t) => {
  const state = setup(t);
  for (const [reported, seen] of [["https://example.com/a?q=1#:~:text=word", "https://example.com/a?q=1"], ["https://example.com/a?q=1#part:~:text=word", "https://example.com/a?q=1#part"],
    ["https://name:word@example.com/a?q=1", "https://example.com/a?q=1"]]) {
    state.frame.url = reported;
    assert.equal((await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl: seen }, sender())).ok, true, reported);
  }
  for (const reported of ["https://example.com/a?q=2", "https://example.com/a?q=1#other", "https://example.org/a?q=1", "http://example.com/a?q=1"]) {
    state.frame.url = reported;
    assert.equal((await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender())).code, "superseded", reported);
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
  assert.match(state.messages[0].message.notice, /interrupted/);
  state.controller.route({ tabId: 7, frameId: 0, documentId: "doc" });
  assert.equal(state.messages.length, 2, "no route messages without enforcement");
});

test("pages are asked about outside sessions only if a rule can apply", async (t) => {
  for (const [change, asked] of [
    [{}, false], [{ limits: [{ id: "a", pattern: "example.com", usedUp: false }] }, false], [{ strictAlways: true }, true], [{ gate: true }, true]
  ]) {
    const state = setup(t, { active: false });
    Object.assign(state.policy, change);
    await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender());
    assert.equal(state.sent.length > 0, asked, JSON.stringify(change));
  }
  const state = setup(t, { active: false });
  state.limitHeld = true;
  await state.controller.handle({ type: "ECLIPSE_PREFLIGHT", sourceUrl }, sender());
  assert.equal(state.sent.length, 1);
});

test("a page can open Eclipse only while a scheduled session waits", async (t) => {
  const state = setup(t);
  assert.equal((await state.controller.handle({ type: "ECLIPSE_OPEN" }, sender())).ok, false);
  state.policy.gate = true;
  assert.equal((await state.controller.handle({ type: "ECLIPSE_OPEN" }, sender({ frameId: 2 }))).ok, false);
  assert.equal((await state.controller.handle({ type: "ECLIPSE_OPEN" }, sender())).ok, true);
  assert.deepEqual(state.sent.map(({ type }) => type), ["open_app"]);
});
