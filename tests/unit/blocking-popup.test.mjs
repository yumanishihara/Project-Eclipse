import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setImmediate } from "node:timers/promises";
import test from "node:test";
import { runInNewContext } from "node:vm";

const root = new URL("../../apps/chrome-extension/popup/", import.meta.url);
const [source, html] = await Promise.all([
  readFile(new URL("popup.js", root), "utf8"),
  readFile(new URL("popup.html", root), "utf8")
]);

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

function openPopup() {
  const elements = Object.fromEntries(["blocking", "status", "error", "retry", "move", "legacy-blocking"].map((id) => {
    // Seed the small DOM mock from the shipped HTML, not idealized UI defaults.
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
  runInNewContext(source, {
    document: { getElementById: (id) => elements[id] },
    window,
    chrome: {
      runtime: {
        sendMessage(message) {
          return new Promise((resolve, reject) => {
            requests.push({ message: structuredClone(message), resolve, reject });
          });
        }
      }
    }
  }, { filename: "popup.js" });
  return { ...elements, window, requests };
}

async function confirm(popup, index, enabled) {
  popup.requests[index].resolve({ ok: true, blockingEnabled: enabled });
  await setImmediate();
}

function assertConfirmed(popup, enabled) {
  assert.equal(popup.blocking.checked, enabled);
  assert.equal(popup.blocking.disabled, false);
  assert.equal(popup.status.textContent, enabled ? "Blocking enabled" : "Blocking disabled");
  assert.equal(popup.retry.hidden, true);
  assert.equal(popup.retry.disabled, false);
  assert.equal(popup.move.hidden, !enabled);
  // The older switch disappears once it is off, unless there is an error to read.
  assert.equal(popup["legacy-blocking"].hidden, !enabled && popup.error.hidden);
}

test("nothing of the older switch is visible before its state is known", () => {
  assert.equal(openPopup()["legacy-blocking"].hidden, true);
});

test("moving the older switch to Eclipse waits for the answer and then hides it", async () => {
  const popup = openPopup();
  await confirm(popup, 0, true);
  const failed = popup.move.dispatch("click");
  assert.deepEqual(popup.requests[1].message, { type: "MOVE_BLOCKING" });
  assert.equal(popup.move.disabled, true);
  popup.requests[1].resolve({ ok: false, error: "Eclipse is not available." });
  await setImmediate();
  await confirm(popup, 2, true);
  await failed;
  assertConfirmed(popup, true);
  assert.equal(popup.error.textContent, "Eclipse is not available.");
  const moved = popup.move.dispatch("click");
  await confirm(popup, 3, false);
  await moved;
  assertConfirmed(popup, false);
  assert.equal(popup["legacy-blocking"].hidden, true);
});

test("opening disables the toggle, shows loading, and sends exactly one GET", () => {
  const popup = openPopup();
  assert.equal(popup.blocking.disabled, true);
  assert.equal(popup.blocking.checked, false);
  assert.equal(popup.status.textContent, "Loading...");
  assert.equal(popup.error.hidden, true);
  assert.equal(popup.retry.hidden, true);
  assert.equal(popup.retry.disabled, true);
  assert.deepEqual(popup.requests.map(({ message }) => message), [{ type: "GET_BLOCKING_STATE" }]);
});

for (const enabled of [false, true]) {
  test(`GET renders confirmed ${enabled ? "enabled" : "disabled"} state`, async () => {
    const popup = openPopup();
    await confirm(popup, 0, enabled);
    assertConfirmed(popup, enabled);
    assert.equal(popup.error.hidden, true);
    assert.equal(popup.requests.length, 1);
  });
  test(`SET from ${enabled ? "enabled" : "disabled"} waits for acknowledgement without optimistic state`, async () => {
    const popup = openPopup();
    await confirm(popup, 0, enabled);
    // A native checkbox changes checked before its change listener runs.
    popup.blocking.checked = !enabled;
    const change = popup.blocking.dispatch("change");
    assert.deepEqual(popup.requests[1].message, { type: "SET_BLOCKING_ENABLED", enabled: !enabled });
    assert.equal(popup.blocking.disabled, true);
    assert.equal(popup.blocking.checked, enabled);
    assert.equal(popup.status.textContent, "Updating...");
    assert.equal(popup.retry.disabled, true);
    await confirm(popup, 1, !enabled);
    await change;
    assertConfirmed(popup, !enabled);
    assert.equal(popup.requests.length, 2);
  });
}

test("SET success renders the acknowledged state, not the requested value", async () => {
  const popup = openPopup();
  await confirm(popup, 0, false);
  popup.blocking.checked = true;
  const change = popup.blocking.dispatch("change");
  await confirm(popup, 1, false);
  await change;
  assertConfirmed(popup, false);
});

test("failed SET recovers with one GET and keeps its error visible until a successful user action", async () => {
  const popup = openPopup();
  await confirm(popup, 0, false);
  popup.blocking.checked = true;
  const change = popup.blocking.dispatch("change");
  popup.requests[1].resolve({ ok: false, error: "DNR update failed", actualState: "off" });
  await setImmediate();
  assert.equal(popup.blocking.disabled, true);
  assert.equal(popup.error.hidden, false);
  assert.equal(popup.error.textContent, "DNR update failed Installed rule state: off.");
  assert.equal(popup.requests.length, 3);
  assert.deepEqual(popup.requests[2].message, { type: "GET_BLOCKING_STATE" });
  await confirm(popup, 2, false);
  await change;
  assertConfirmed(popup, false);
  const visibleError = popup.error.textContent;
  assert.equal(popup.error.hidden, false);
  const focus = popup.window.dispatch("focus");
  await confirm(popup, 3, true);
  await focus;
  assertConfirmed(popup, true);
  assert.equal(popup.error.textContent, visibleError);
  assert.equal(popup.error.hidden, false);
  popup.blocking.checked = false;
  const nextChange = popup.blocking.dispatch("change");
  assert.equal(popup.error.hidden, false);
  await confirm(popup, 4, false);
  await nextChange;
  assertConfirmed(popup, false);
  assert.equal(popup.error.hidden, true);
  assert.equal(popup.error.textContent, "");
  assert.equal(popup.requests.length, 5);
});

test("lost SET response can recover the newly committed state without claiming SET success", async () => {
  const popup = openPopup();
  await confirm(popup, 0, false);
  popup.blocking.checked = true;
  const change = popup.blocking.dispatch("change");
  popup.requests[1].reject(new Error("Message channel closed"));
  await setImmediate();
  await confirm(popup, 2, true);
  await change;
  assertConfirmed(popup, true);
  assert.equal(popup.error.hidden, false);
  assert.equal(popup.error.textContent, "Message channel closed");
  assert.equal(popup.requests.length, 3);
});

test("failed SET and failed recovery leave unknown state with an actionable Retry and no retry loop", async () => {
  const popup = openPopup();
  await confirm(popup, 0, true);
  popup.blocking.checked = false;
  const change = popup.blocking.dispatch("change");
  popup.requests[1].resolve({ ok: false, error: "Storage failed", actualState: "unknown" });
  await setImmediate();
  popup.requests[2].reject(new Error("Recovery failed"));
  await change;
  assert.equal(popup.requests.length, 3);
  assert.equal(popup.blocking.disabled, true);
  assert.equal(popup.blocking.checked, false);
  assert.equal(popup.status.textContent, "Blocking state unknown");
  assert.equal(popup.retry.hidden, false);
  assert.equal(popup.retry.disabled, false);
  assert.equal(popup.error.hidden, false);
  assert.equal(popup.error.textContent, "Storage failed Installed rule state: unknown.");
  const retry = popup.retry.dispatch("click");
  assert.deepEqual(popup.requests[3].message, { type: "GET_BLOCKING_STATE" });
  assert.equal(popup.status.textContent, "Loading...");
  assert.equal(popup.retry.disabled, true);
  assert.equal(popup.blocking.disabled, true);
  await confirm(popup, 3, true);
  await retry;
  assertConfirmed(popup, true);
  assert.equal(popup.error.hidden, false);
  assert.equal(popup.error.textContent, "Storage failed Installed rule state: unknown.");
  assert.equal(popup.requests.length, 4);
});

for (const response of [undefined, null, {}, { ok: false }, { ok: true, blockingEnabled: "false" }]) {
  test(`invalid GET response ${JSON.stringify(response)} does not confirm state`, async () => {
    const popup = openPopup();
    popup.requests[0].resolve(response);
    await setImmediate();
    assert.equal(popup.blocking.disabled, true);
    assert.equal(popup.error.hidden, false);
    assert.equal(popup.error.textContent, "Unable to contact the blocking controller. Retry to verify state.");
    assert.equal(popup.requests.length, 2);
    assert.deepEqual(popup.requests[1].message, { type: "GET_BLOCKING_STATE" });
    await confirm(popup, 1, false);
    assertConfirmed(popup, false);
    assert.equal(popup.error.hidden, false);
  });
}

test("focus refresh queries the worker and replaces stale confirmed state", async () => {
  const popup = openPopup();
  await confirm(popup, 0, false);
  const focus = popup.window.dispatch("focus");
  assert.deepEqual(popup.requests[1].message, { type: "GET_BLOCKING_STATE" });
  assert.equal(popup.blocking.disabled, true);
  assert.equal(popup.blocking.checked, false);
  assert.equal(popup.status.textContent, "Loading...");
  await confirm(popup, 1, true);
  await focus;
  assertConfirmed(popup, true);
  assert.equal(popup.requests.length, 2);
});

test("busy guard ignores duplicate events during initial GET, SET, and recovery GET", async () => {
  const popup = openPopup();
  async function dispatchWhileBusy(expectedCount) {
    // Synthetic dispatch deliberately bypasses native disabled-control behavior.
    await Promise.all([
      popup.window.dispatch("focus"), popup.retry.dispatch("click"), popup.blocking.dispatch("change")
    ]);
    assert.equal(popup.requests.length, expectedCount);
    assert.equal(popup.blocking.disabled, true);
  }
  await dispatchWhileBusy(1);
  await confirm(popup, 0, false);
  popup.blocking.checked = true;
  const change = popup.blocking.dispatch("change");
  await dispatchWhileBusy(2);
  popup.requests[1].reject(new Error("SET failed"));
  await setImmediate();
  await dispatchWhileBusy(3);
  await confirm(popup, 2, false);
  await change;
  assertConfirmed(popup, false);
  assert.equal(popup.requests.length, 3);
});
