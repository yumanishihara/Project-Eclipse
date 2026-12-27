import assert from "node:assert/strict";
import test from "node:test";
import { createEnforcement, createStrictRules, FIRST_RULE_ID, leaseEnd, LEASE_MS, validatePolicy } from "../../apps/chrome-extension/desktop/enforcement.js";

const policy = (values = {}) => ({
  revision: 1, sessionActive: true, sessionEndsAt: null, strict: ["example.com"], strictAlways: false, hasTasks: true,
  ai: { phase: "ready", message: null }, display: "indicator", excerptChars: 1000, timeoutMs: 20000, ...values
});

function fakeChrome(t, { rules = [], session = {} } = {}) {
  const state = { rules, session, alarms: new Map(), updates: 0, fail: false };
  globalThis.chrome = {
    storage: { session: { async get() { return state.session; }, async set(values) { Object.assign(state.session, structuredClone(values)); } } },
    alarms: { async create(name, options) { state.alarms.set(name, options); }, async clear(name) { state.alarms.delete(name); } },
    declarativeNetRequest: {
      async getDynamicRules() { return state.rules; },
      async updateDynamicRules({ removeRuleIds, addRules }) {
        if (state.fail) throw new Error("synthetic");
        state.updates += 1;
        state.rules = [...state.rules.filter(({ id }) => !removeRuleIds.includes(id)), ...addRules];
      }
    }
  };
  t.after(() => { delete globalThis.chrome; });
  return state;
}

test("a policy is accepted only with the documented types and limits", () => {
  assert.deepEqual(validatePolicy({ ...policy(), extra: "ignored" }), policy());
  for (const change of [
    { revision: -1 }, { revision: "1" }, { sessionActive: 1 }, { sessionEndsAt: "soon" }, { strict: "example.com" },
    { strict: ["example.com|"] }, { strict: ["*"] }, { strict: ["exa mple.com"] }, { strict: Array(1001).fill("a.com") },
    { display: "alert" }, { excerptChars: 100000 }, { timeoutMs: 1e9 }, { ai: null }
  ]) assert.equal(validatePolicy(policy(change)), null, JSON.stringify(change));
  for (const value of [null, "x", [], 1]) assert.equal(validatePolicy(value), null);
});

test("strict rules cover domains with subdomains and paths up to a separator", () => {
  const rules = createStrictRules(["example.com", "video.com/shorts"]);
  assert.deepEqual(rules.map(({ id, condition }) => ({ id, condition })), [
    { id: FIRST_RULE_ID, condition: { resourceTypes: ["main_frame"], requestDomains: ["example.com"] } },
    { id: FIRST_RULE_ID + 1, condition: { resourceTypes: ["main_frame"], urlFilter: "||video.com/shorts^", isUrlFilterCaseSensitive: false } }
  ]);
  assert.ok(rules.every(({ action }) => action.redirect.extensionPath === "/pages/blocked.html"));
});

test("held rules end with the session or the lease, whichever comes first", () => {
  assert.equal(leaseEnd({ policy: policy({ strict: [] }), contactAt: 0 }), null);
  assert.equal(leaseEnd({ policy: policy(), contactAt: 5 }), 5 + LEASE_MS);
  assert.equal(leaseEnd({ policy: policy({ sessionEndsAt: 1000 }), contactAt: 5 }), 1000);
  assert.equal(leaseEnd({ policy: policy({ sessionEndsAt: 1000, strictAlways: true }), contactAt: 5 }), 5 + LEASE_MS);
});

test("rules follow the policy and never touch the manual switch", async (t) => {
  const manual = { id: 1, condition: { requestDomains: ["youtube.com"] } };
  const state = fakeChrome(t, { rules: [manual] });
  const enforcement = createEnforcement({ onChange() {}, reconnect() {} });
  await enforcement.setPolicy(policy({ strict: ["a.com", "b.com"] }));
  assert.deepEqual(state.rules.map(({ id }) => id), [1, 10000, 10001]);
  await enforcement.setPolicy(policy({ revision: 2, strict: ["a.com", "b.com"] }));
  assert.equal(state.updates, 1, "nothing changed");
  await enforcement.setPolicy(policy({ revision: 3, strict: ["b.com"] }));
  assert.deepEqual(state.rules.slice(1).map(({ condition }) => condition.requestDomains[0]), ["b.com"]);
  await enforcement.setPolicy(policy({ revision: 4, strict: [], sessionActive: false }));
  assert.deepEqual(state.rules, [manual]);
});

test("a lost connection keeps the rules until the lease ends", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  const state = fakeChrome(t);
  let reconnects = 0;
  const enforcement = createEnforcement({ onChange() {}, reconnect() { reconnects += 1; } });
  await enforcement.setPolicy(policy());
  await enforcement.setConnected(false);
  assert.equal(state.rules.length, 1);
  assert.equal(state.alarms.size, 1);
  assert.equal(enforcement.strictHeld(), true);
  t.mock.timers.setTime(1_000_000 + LEASE_MS + 1);
  await enforcement.onAlarm("eclipse-desktop");
  assert.equal(reconnects, 1);
  assert.equal(state.rules.length, 0);
  assert.equal(state.alarms.size, 0);
});

test("a restarted worker restores the held rules from the stored policy, and releases them if there is none", async (t) => {
  const state = fakeChrome(t, { session: { desktopPolicy: { policy: policy(), contactAt: Date.now() } } });
  await createEnforcement({ onChange() {}, reconnect() {} }).start();
  assert.equal(state.rules.length, 1);
  state.session = {}; // Chrome was restarted: session storage is empty, dynamic rules are not.
  await createEnforcement({ onChange() {}, reconnect() {} }).start();
  assert.equal(state.rules.length, 0);
});

test("a failed update does not stop later ones", async (t) => {
  t.mock.method(console, "warn", () => {});
  const state = fakeChrome(t);
  const enforcement = createEnforcement({ onChange() {}, reconnect() {} });
  state.fail = true;
  await enforcement.setPolicy(policy());
  state.fail = false;
  await enforcement.setPolicy(policy({ revision: 2 }));
  assert.equal(state.rules.length, 1);
});
