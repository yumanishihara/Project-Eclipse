import assert from "node:assert/strict";
import test from "node:test";
import { createActivity } from "../../apps/chrome-extension/desktop/activity.js";

const settle = async () => { for (let turn = 0; turn < 10; turn += 1) await Promise.resolve(); };

function setup(t) {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const state = {
    connected: true, sent: [], tab: { id: 1, windowId: 1, incognito: false, url: "https://www.example.com/secret?q=1" },
    window: { focused: true, state: "normal" },
    limits: [{ id: "one", pattern: "example.com", usedUp: false }, { id: "two", pattern: "other.com", usedUp: false }]
  };
  globalThis.chrome = {
    tabs: { async query() { return state.tab ? [state.tab] : []; } },
    windows: { async get() { if (!state.window) throw new Error("closed"); return state.window; } }
  };
  t.after(() => { delete globalThis.chrome; });
  state.activity = createActivity({
    connection: { async request(type, payload) { state.sent.push([type, payload]); } },
    enforcement: { connected: () => state.connected, policy: () => ({ limits: state.limits }) }
  });
  return state;
}

test("only identifiers of limited websites in use are reported", async (t) => {
  const state = setup(t);
  await state.activity.report();
  assert.deepEqual(state.sent, [["activity", { limits: ["one"] }]]);
  state.tab.incognito = true;
  await state.activity.report();
  assert.deepEqual(state.sent[1], ["activity", { limits: ["one"] }], "Incognito windows share the limit, and nothing says that it was one");
  for (const change of [
    () => { state.tab.url = "https://elsewhere.com/"; },
    () => { state.tab.url = "https://example.com/"; state.window.focused = false; },
    () => { state.window = { focused: true, state: "minimized" }; },
    () => { state.window = null; },
    () => { state.tab = null; }
  ]) {
    state.sent.length = 0;
    change();
    await state.activity.report();
    assert.deepEqual(state.sent, [["activity", { limits: [] }]], String(change));
  }
});

test("reports are repeated while limits exist, and stop without them", async (t) => {
  const state = setup(t);
  const tick = async (ms) => { t.mock.timers.tick(ms); await settle(); };
  state.activity.changed();
  state.activity.changed(); // Several events for one change.
  await tick(100);
  assert.equal(state.sent.length, 1);
  await tick(5000);
  await tick(5000);
  assert.equal(state.sent.length, 3);
  const limits = state.limits;
  state.limits = [];
  await tick(5000);
  await tick(60000);
  assert.equal(state.sent.length, 3);
  state.limits = limits;
  state.connected = false;
  state.activity.changed();
  await tick(60000);
  assert.equal(state.sent.length, 3);
});
