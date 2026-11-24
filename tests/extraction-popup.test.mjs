import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setImmediate } from "node:timers/promises";
import test from "node:test";
import { createContext, runInContext } from "node:vm";

const root = new URL("../apps/chrome-extension/popup/", import.meta.url);
const [source, blockingSource, html] = await Promise.all([
  readFile(new URL("extraction-control.js", root), "utf8"),
  readFile(new URL("popup.js", root), "utf8"),
  readFile(new URL("popup.html", root), "utf8")
]);
const genericError = "Unable to verify page extraction. Retry to check its state.";

function eventTarget(properties = {}) {
  const listeners = new Map();
  return {
    ...properties,
    addEventListener(type, listener) {
      const callbacks = listeners.get(type) ?? [];
      callbacks.push(listener);
      listeners.set(type, callbacks);
    },
    dispatch(type) {
      return Promise.all((listeners.get(type) ?? []).map((listener) => listener()));
    }
  };
}

function openPopup(withBlocking = false) {
  const ids = ["extraction", "extraction-status", "extraction-error", "extraction-retry",
    "blocking", "status", "error", "retry"];
  const elements = Object.fromEntries(ids.map((id) => {
    const match = html.match(new RegExp(`<([a-z]+)\\b([^>]*\\bid="${id}"[^>]*)>([^<]*)`));
    assert.ok(match, `Popup element #${id} exists`);
    return [id, eventTarget({
      checked: /\bchecked\b/.test(match[2]),
      disabled: /\bdisabled\b/.test(match[2]),
      hidden: /\bhidden\b/.test(match[2]),
      textContent: match[3]
    })];
  }));
  const requests = [];
  const window = eventTarget();
  const context = createContext({
    document: { getElementById: (id) => elements[id] },
    window,
    chrome: { runtime: { sendMessage(message) {
      return new Promise((resolve, reject) => {
        requests.push({ message: structuredClone(message), resolve, reject });
      });
    } } }
  });
  if (withBlocking) runInContext(blockingSource, context, { filename: "popup.js" });
  runInContext(source, context, { filename: "extraction-control.js" });
  return {
    elements, window, requests,
    toggle: elements.extraction,
    status: elements["extraction-status"],
    error: elements["extraction-error"],
    retry: elements["extraction-retry"]
  };
}

async function confirm(popup, index, enabled) {
  popup.requests[index].resolve({ ok: true, extractionEnabled: enabled });
  await setImmediate();
}

function assertConfirmed(popup, enabled) {
  assert.equal(popup.toggle.checked, enabled);
  assert.equal(popup.toggle.disabled, false);
  assert.equal(popup.status.textContent, enabled ? "Extraction enabled" : "Extraction disabled");
  assert.equal(popup.retry.hidden, true);
  assert.equal(popup.retry.disabled, false);
}

test("HTML loads isolated extraction script after blocking and discloses access before opt-in", () => {
  assert.match(html, /<script src="popup\.js" defer><\/script>\s*<script src="extraction-control\.js" defer>/);
  assert.match(html, /<label[^>]*for="extraction">\s*<span>Page extraction<\/span>/);
  assert.match(html, /id="extraction"[^>]*role="switch"[^>]*aria-describedby="extraction-status extraction-disclosure extraction-privacy extraction-reload"[^>]*disabled/);
  assert.match(html, /id="extraction-status" role="status" aria-live="polite"/);
  assert.match(html, /id="extraction-error" role="alert" hidden/);
  assert.ok(html.indexOf('id="extraction-disclosure"') < html.indexOf('id="extraction"'));
  assert.ok(html.indexOf('id="extraction-privacy"') < html.indexOf('id="extraction"'));
  for (const disclosure of [/Off by default/, /visible page content and recognized submitted searches/,
    /all permitted HTTP\(S\) sites/, /potentially sensitive sites such as email and banking/,
    /temporary local snapshots/, /not browsing history/, /Content is not transmitted/,
    /filters[^<]*imperfect/, /OFF stops collection and clears snapshots/,
    /reload existing tabs/, /does not automatically reload tabs or inject scripts/]) {
    assert.match(html, disclosure);
  }
});

test("opening defaults unchecked and disabled until confirmed, issuing only a GET", () => {
  const popup = openPopup();
  assert.equal(popup.toggle.checked, false);
  assert.equal(popup.toggle.disabled, true);
  assert.equal(popup.status.textContent, "Loading...");
  assert.equal(popup.error.hidden, true);
  assert.equal(popup.retry.hidden, true);
  assert.equal(popup.retry.disabled, true);
  assert.deepEqual(popup.requests.map(({ message }) => message), [{ type: "GET_EXTRACTION_STATE" }]);
});

for (const enabled of [false, true]) {
  test(`confirmed ${enabled} state changes only after acknowledged SET`, async () => {
    const popup = openPopup();
    await confirm(popup, 0, enabled);
    assertConfirmed(popup, enabled);
    popup.toggle.checked = !enabled;
    const change = popup.toggle.dispatch("change");
    assert.deepEqual(popup.requests[1].message, { type: "SET_EXTRACTION_ENABLED", enabled: !enabled });
    assert.equal(popup.toggle.checked, enabled);
    assert.equal(popup.toggle.disabled, true);
    assert.equal(popup.retry.disabled, true);
    assert.equal(popup.status.textContent, "Updating...");
    await confirm(popup, 1, !enabled);
    await change;
    assertConfirmed(popup, !enabled);
    assert.equal(popup.requests.length, 2);
  });
}

test("SET renders authoritative acknowledgement rather than requested state", async () => {
  const popup = openPopup();
  await confirm(popup, 0, false);
  popup.toggle.checked = true;
  const change = popup.toggle.dispatch("change");
  await confirm(popup, 1, false);
  await change;
  assertConfirmed(popup, false);
});

test("failed SET queries once, keeps generic error through focus/retry, clears on successful SET", async () => {
  const popup = openPopup();
  await confirm(popup, 0, false);
  popup.toggle.checked = true;
  const change = popup.toggle.dispatch("change");
  popup.requests[1].reject(new Error("synthetic private transport detail"));
  await setImmediate();
  assert.equal(popup.error.textContent, genericError);
  assert.equal(popup.error.hidden, false);
  assert.equal(popup.toggle.disabled, true);
  assert.deepEqual(popup.requests[2].message, { type: "GET_EXTRACTION_STATE" });
  // The original change may have committed even though its response was lost.
  await confirm(popup, 2, true);
  await change;
  assertConfirmed(popup, true);
  const focus = popup.window.dispatch("focus");
  assert.equal(popup.status.textContent, "Loading...");
  assert.equal(popup.toggle.disabled, true);
  await confirm(popup, 3, false);
  await focus;
  assertConfirmed(popup, false);
  assert.equal(popup.error.hidden, false);
  assert.equal(popup.error.textContent, genericError);
  popup.toggle.checked = true;
  const nextChange = popup.toggle.dispatch("change");
  await confirm(popup, 4, true);
  await nextChange;
  assertConfirmed(popup, true);
  assert.equal(popup.error.hidden, true);
  assert.equal(popup.error.textContent, "");
  assert.equal(popup.requests.length, 5);
});

for (const response of [undefined, null, {}, { ok: false, error: "synthetic private worker detail" },
  { ok: true, extractionEnabled: "false" }, { ok: 1, extractionEnabled: true },
  { ok: true, blockingEnabled: true }]) {
  test(`invalid response ${JSON.stringify(response)} stays unknown after one failed recovery`, async () => {
    const popup = openPopup();
    popup.requests[0].resolve(response);
    await setImmediate();
    assert.equal(popup.requests.length, 2);
    assert.deepEqual(popup.requests[1].message, { type: "GET_EXTRACTION_STATE" });
    popup.requests[1].reject(new Error("Recovery unavailable"));
    await setImmediate();
    assert.equal(popup.toggle.checked, false);
    assert.equal(popup.toggle.disabled, true);
    assert.equal(popup.status.textContent, "Extraction state unknown");
    assert.equal(popup.retry.hidden, false);
    assert.equal(popup.retry.disabled, false);
    assert.equal(popup.error.hidden, false);
    assert.equal(popup.error.textContent, genericError);
    assert.equal(popup.requests.length, 2);
    popup.toggle.checked = true;
    await popup.toggle.dispatch("change");
    assert.equal(popup.requests.length, 2);
    assert.equal(popup.toggle.checked, false);
    const retry = popup.retry.dispatch("click");
    assert.equal(popup.retry.disabled, true);
    assert.equal(popup.status.textContent, "Loading...");
    await confirm(popup, 2, false);
    await retry;
    assertConfirmed(popup, false);
    assert.equal(popup.error.hidden, false);
    assert.equal(popup.error.textContent, genericError);
  });
}

test("busy guard prevents duplicate requests during GET, SET and recovery", async () => {
  const popup = openPopup();
  async function duplicateEvents(expectedCount) {
    await Promise.all([popup.window.dispatch("focus"), popup.retry.dispatch("click"), popup.toggle.dispatch("change")]);
    assert.equal(popup.requests.length, expectedCount);
    assert.equal(popup.toggle.disabled, true);
  }
  await duplicateEvents(1);
  await confirm(popup, 0, false);
  popup.toggle.checked = true;
  const change = popup.toggle.dispatch("change");
  await duplicateEvents(2);
  popup.requests[1].resolve({ ok: false });
  await setImmediate();
  await duplicateEvents(3);
  await confirm(popup, 2, false);
  await change;
  assertConfirmed(popup, false);
  assert.equal(popup.requests.length, 3);
});

test("both classic scripts coexist and extraction stays independent while blocking is busy", async () => {
  const popup = openPopup(true);
  assert.deepEqual(popup.requests.map(({ message }) => message), [
    { type: "GET_BLOCKING_STATE" }, { type: "GET_EXTRACTION_STATE" }
  ]);
  await confirm(popup, 1, false);
  popup.toggle.checked = true;
  const change = popup.toggle.dispatch("change");
  assert.deepEqual(popup.requests[2].message, { type: "SET_EXTRACTION_ENABLED", enabled: true });
  await confirm(popup, 2, true);
  await change;
  assertConfirmed(popup, true);
  assert.equal(popup.elements.blocking.disabled, true);
  assert.equal(popup.elements.status.textContent, "Loading...");
  popup.requests[0].resolve({ ok: true, blockingEnabled: true });
  await setImmediate();
  popup.elements.blocking.checked = false;
  const blockingChange = popup.elements.blocking.dispatch("change");
  assert.deepEqual(popup.requests[3].message, { type: "SET_BLOCKING_ENABLED", enabled: false });
  assertConfirmed(popup, true);
  popup.requests[3].resolve({ ok: true, blockingEnabled: false });
  await blockingChange;
  assertConfirmed(popup, true);
  assert.equal(popup.elements.status.textContent, "Blocking disabled");
});
