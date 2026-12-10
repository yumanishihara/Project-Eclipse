import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setImmediate } from "node:timers/promises";
import test from "node:test";
import { createContext, runInContext } from "node:vm";

const root = new URL("../../apps/chrome-extension/popup/", import.meta.url);
const [source, blockingSource, html] = await Promise.all(["extraction-control.js", "popup.js", "popup.html"].map((p) => readFile(new URL(p, root), "utf8")));
const genericError = "Unable to verify page extraction. Retry to check its state.";
function eventTarget(properties = {}) { const listeners = new Map(); return { ...properties,
  addEventListener(type, listener) { const callbacks = listeners.get(type) ?? []; callbacks.push(listener); listeners.set(type, callbacks); },
  dispatch(type) { return Promise.all((listeners.get(type) ?? []).map((listener) => listener())); } }; }
function openPopup(withBlocking = false) {
  const ids = ["extraction", "extraction-status", "extraction-error", "extraction-retry", "blocking", "status", "error", "retry"];
  const elements = Object.fromEntries(ids.map((id) => { const match = html.match(new RegExp(`<([a-z]+)\\b([^>]*\\bid="${id}"[^>]*)>([^<]*)`)); assert.ok(match, `Popup element #${id} exists`);
    return [id, eventTarget({ checked: /\bchecked\b/.test(match[2]), disabled: /\bdisabled\b/.test(match[2]), hidden: /\bhidden\b/.test(match[2]), textContent: match[3] })]; }));
  const requests = [], window = eventTarget();
  const context = createContext({ document: { getElementById: (id) => elements[id] }, window,
    chrome: { runtime: { sendMessage(message) { return new Promise((resolve, reject) => requests.push({ message: structuredClone(message), resolve, reject })); } } } });
  if (withBlocking) runInContext(blockingSource, context); runInContext(source, context);
  return { elements, window, requests, toggle: elements.extraction, status: elements["extraction-status"], error: elements["extraction-error"], retry: elements["extraction-retry"] };
}
async function confirm(p, index, enabled) { p.requests[index].resolve({ ok: true, extractionEnabled: enabled }); await setImmediate(); }
function assertConfirmed(p, enabled) { assert.equal(p.toggle.checked, enabled); assert.equal(p.toggle.disabled, false); assert.equal(p.status.textContent, enabled ? "Extraction enabled" : "Extraction disabled"); assert.equal(p.retry.hidden, true); assert.equal(p.retry.disabled, false); }

test("HTML loads isolated extraction script after blocking and discloses metadata access before opt-in", () => {
  assert.match(html, /<script src="popup\.js" defer><\/script>\s*<script src="extraction-control\.js" defer>/);
  assert.match(html, /<label[^>]*for="extraction">\s*<span>Page extraction<\/span>/);
  assert.match(html, /id="extraction"[^>]*role="switch"[^>]*aria-describedby="extraction-status extraction-disclosure extraction-privacy extraction-reload"[^>]*disabled/);
  assert.match(html, /id="extraction-status" role="status" aria-live="polite"/); assert.match(html, /id="extraction-error" role="alert" hidden/);
  assert.ok(html.indexOf('id="extraction-disclosure"') < html.indexOf('id="extraction"')); assert.ok(html.indexOf('id="extraction-privacy"') < html.indexOf('id="extraction"'));
  for (const disclosure of [/Off by default/, /page titles, head meta descriptions, visible H1-H3 headings, sanitized URLs and recognized submitted searches/, /all permitted HTTP\(S\) sites/, /potentially sensitive sites such as email and banking/,
    /temporary local snapshots/, /not browsing history/, /not transmitted/, /filters[^<]*not exhaustive/, /No body excerpts, form values, passwords, editable fields or hidden body text/, /OFF stops collection and clears snapshots/, /reload existing tabs/, /does not automatically reload tabs or inject scripts/]) assert.match(html, disclosure);
});
test("opening defaults unchecked and disabled until confirmed issuing only GET", () => {
  const p = openPopup(); assert.equal(p.toggle.checked, false); assert.equal(p.toggle.disabled, true); assert.equal(p.status.textContent, "Loading..."); assert.equal(p.error.hidden, true); assert.equal(p.retry.hidden, true); assert.equal(p.retry.disabled, true);
  assert.deepEqual(p.requests.map(({ message }) => message), [{ type: "GET_EXTRACTION_STATE" }]);
});
for (const enabled of [false, true]) test(`confirmed ${enabled} state changes only after acknowledged SET`, async () => {
  const p = openPopup(); await confirm(p, 0, enabled); assertConfirmed(p, enabled); p.toggle.checked = !enabled; const change = p.toggle.dispatch("change");
  assert.deepEqual(p.requests[1].message, { type: "SET_EXTRACTION_ENABLED", enabled: !enabled }); assert.equal(p.toggle.checked, enabled); assert.equal(p.toggle.disabled, true); assert.equal(p.retry.disabled, true); assert.equal(p.status.textContent, "Updating...");
  await confirm(p, 1, !enabled); await change; assertConfirmed(p, !enabled); assert.equal(p.requests.length, 2);
});
test("SET renders authoritative acknowledgement rather than requested state", async () => {
  const p = openPopup(); await confirm(p, 0, false); p.toggle.checked = true; const change = p.toggle.dispatch("change"); await confirm(p, 1, false); await change; assertConfirmed(p, false);
});
test("failed SET queries once keeps generic error through focus retry clears on successful SET", async () => {
  const p = openPopup(); await confirm(p, 0, false); p.toggle.checked = true; const change = p.toggle.dispatch("change"); p.requests[1].reject(new Error("synthetic private transport detail")); await setImmediate();
  assert.equal(p.error.textContent, genericError); assert.equal(p.error.hidden, false); assert.equal(p.toggle.disabled, true); assert.deepEqual(p.requests[2].message, { type: "GET_EXTRACTION_STATE" });
  await confirm(p, 2, true); await change; assertConfirmed(p, true); const focus = p.window.dispatch("focus"); assert.equal(p.status.textContent, "Loading..."); assert.equal(p.toggle.disabled, true);
  await confirm(p, 3, false); await focus; assertConfirmed(p, false); assert.equal(p.error.hidden, false); assert.equal(p.error.textContent, genericError);
  p.toggle.checked = true; const nextChange = p.toggle.dispatch("change"); await confirm(p, 4, true); await nextChange; assertConfirmed(p, true); assert.equal(p.error.hidden, true); assert.equal(p.error.textContent, ""); assert.equal(p.requests.length, 5);
});
for (const response of [undefined, null, {}, { ok: false, error: "synthetic private worker detail" }, { ok: true, extractionEnabled: "false" }, { ok: 1, extractionEnabled: true }, { ok: true, blockingEnabled: true }]) {
  test(`invalid response ${JSON.stringify(response)} stays unknown after one failed recovery`, async () => {
    const p = openPopup(); p.requests[0].resolve(response); await setImmediate(); assert.equal(p.requests.length, 2); assert.deepEqual(p.requests[1].message, { type: "GET_EXTRACTION_STATE" }); p.requests[1].reject(new Error("Recovery unavailable")); await setImmediate();
    assert.equal(p.toggle.checked, false); assert.equal(p.toggle.disabled, true); assert.equal(p.status.textContent, "Extraction state unknown"); assert.equal(p.retry.hidden, false); assert.equal(p.retry.disabled, false); assert.equal(p.error.hidden, false); assert.equal(p.error.textContent, genericError); assert.equal(p.requests.length, 2);
    p.toggle.checked = true; await p.toggle.dispatch("change"); assert.equal(p.requests.length, 2); assert.equal(p.toggle.checked, false);
    const retry = p.retry.dispatch("click"); assert.equal(p.retry.disabled, true); assert.equal(p.status.textContent, "Loading..."); await confirm(p, 2, false); await retry; assertConfirmed(p, false); assert.equal(p.error.hidden, false); assert.equal(p.error.textContent, genericError);
  });
}
test("busy guard prevents duplicate requests during GET SET and recovery", async () => {
  const p = openPopup(); async function duplicateEvents(expected) { await Promise.all([p.window.dispatch("focus"), p.retry.dispatch("click"), p.toggle.dispatch("change")]); assert.equal(p.requests.length, expected); assert.equal(p.toggle.disabled, true); }
  await duplicateEvents(1); await confirm(p, 0, false); p.toggle.checked = true; const change = p.toggle.dispatch("change"); await duplicateEvents(2); p.requests[1].resolve({ ok: false }); await setImmediate(); await duplicateEvents(3); await confirm(p, 2, false); await change; assertConfirmed(p, false); assert.equal(p.requests.length, 3);
});
test("both classic scripts coexist extraction independent while blocking busy", async () => {
  const p = openPopup(true); assert.deepEqual(p.requests.map(({ message }) => message), [{ type: "GET_BLOCKING_STATE" }, { type: "GET_EXTRACTION_STATE" }]);
  await confirm(p, 1, false); p.toggle.checked = true; const change = p.toggle.dispatch("change"); assert.deepEqual(p.requests[2].message, { type: "SET_EXTRACTION_ENABLED", enabled: true }); await confirm(p, 2, true); await change; assertConfirmed(p, true);
  assert.equal(p.elements.blocking.disabled, true); assert.equal(p.elements.status.textContent, "Loading..."); p.requests[0].resolve({ ok: true, blockingEnabled: true }); await setImmediate(); p.elements.blocking.checked = false;
  const blockingChange = p.elements.blocking.dispatch("change"); assert.deepEqual(p.requests[3].message, { type: "SET_BLOCKING_ENABLED", enabled: false }); assertConfirmed(p, true); p.requests[3].resolve({ ok: true, blockingEnabled: false }); await blockingChange; assertConfirmed(p, true); assert.equal(p.elements.status.textContent, "Blocking disabled");
});
