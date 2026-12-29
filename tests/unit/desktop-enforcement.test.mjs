import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { matchesPattern } from "../../apps/chrome-extension/desktop/matching.js";
import { createEnforcement, createStrictRules, FIRST_RULE_ID, FIRST_LIMIT_ID, leaseEnd, LEASE_MS, limitLeaseEnd, validatePolicy } from "../../apps/chrome-extension/desktop/enforcement.js";

const policy = (values = {}) => ({
  revision: 1, sessionActive: true, sessionEndsAt: null, strict: ["example.com"], strictAlways: false, gate: false, limits: [], hasTasks: true,
  ai: { phase: "ready", message: null }, display: "indicator", excerptChars: 1000, timeoutMs: 20000, ...values
});

function fakeChrome(t, { rules = [], session = {} } = {}) {
  const state = { rules, session, alarms: new Map(), updates: 0, fail: false, ignore: false, storageFails: false };
  globalThis.chrome = {
    storage: { session: { async get() { return state.session; }, async set(values) { if (state.storageFails) throw new Error("quota"); Object.assign(state.session, structuredClone(values)); } } },
    alarms: { async create(name, options) { state.alarms.set(name, options); }, async clear(name) { state.alarms.delete(name); } },
    declarativeNetRequest: {
      async getDynamicRules() { return state.rules; },
      async updateDynamicRules({ removeRuleIds, addRules }) {
        if (state.fail) throw new Error("synthetic");
        state.updates += 1;
        if (state.ignore) return;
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
    { display: "alert" }, { excerptChars: 100000 }, { timeoutMs: 1e9 }, { ai: null },
    { gate: 1 }, { limits: {} }, { limits: [{ id: "a", pattern: "*", usedUp: true }] }, { limits: [{ id: "a", pattern: "a.com" }] }
  ]) assert.equal(validatePolicy(policy(change)), null, JSON.stringify(change));
  const { gate: _gate, limits: _limits, ...older } = policy();
  assert.deepEqual(validatePolicy(older), policy(), "an earlier desktop application knows no limits");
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

test("website patterns match the same addresses as in the desktop application", async () => {
  const cases = JSON.parse(await readFile(new URL("../fixtures/url-matching.json", import.meta.url), "utf8"));
  for (const { pattern, url, matches } of cases) assert.equal(matchesPattern(pattern, url), matches, `${pattern} ${url}`);
});

const settle = () => new Promise((resolve) => setImmediate(resolve));

test("failed and lost updates are repeated, a few times quickly and then by the alarm", async (t) => {
  t.mock.method(console, "warn", () => {});
  t.mock.timers.enable({ apis: ["setTimeout"] });
  for (const kind of ["fail", "ignore"]) {
    const state = fakeChrome(t);
    let changes = 0;
    const enforcement = createEnforcement({ onChange() { changes += 1; }, reconnect() {} });
    state[kind] = true;
    await enforcement.setPolicy(policy());
    assert.equal(enforcement.healthy(), false, kind);
    assert.equal(state.alarms.size, 1, "an alarm exists although the update failed");
    for (const delay of [1000, 5000, 15000, 100000, 100000]) {
      t.mock.timers.tick(delay);
      await settle();
      await enforcement.settled();
    }
    if (kind === "ignore") assert.equal(state.updates, 4, "the quick retries are limited");
    state[kind] = false;
    await enforcement.onAlarm("eclipse-desktop");
    assert.equal(state.rules.length, 1);
    assert.equal(enforcement.healthy(), true);
    assert.ok(changes >= 3, "the state is reported");
  }
});

test("rules that cannot be removed are removed later, also after the desktop application stopped", async (t) => {
  t.mock.method(console, "warn", () => {});
  const state = fakeChrome(t);
  const enforcement = createEnforcement({ onChange() {}, reconnect() {} });
  await enforcement.setPolicy(policy());
  state.fail = true;
  await enforcement.setPolicy(policy({ revision: 2, sessionActive: false, strict: [] }));
  await enforcement.setConnected(false);
  assert.equal(state.rules.length, 1);
  assert.equal(state.alarms.size, 1);
  state.fail = false;
  await enforcement.onAlarm("eclipse-desktop");
  assert.equal(state.rules.length, 0);
  assert.equal(state.alarms.size, 0);
});

test("a rule with a changed action or condition is repaired without touching others", async (t) => {
  const manual = { id: 3, priority: 1, action: { type: "block" }, condition: { requestDomains: ["x.com"] } };
  const [good] = createStrictRules(["example.com"]);
  for (const broken of [{ ...good, action: { type: "allow" } }, { ...good, condition: { ...good.condition, resourceTypes: ["image"] } }, { ...good, id: 10500 }]) {
    const state = fakeChrome(t, { rules: [manual, broken] });
    await createEnforcement({ onChange() {}, reconnect() {} }).setPolicy(policy());
    assert.deepEqual(state.rules, [manual, good]);
  }
});

test("invalid and outdated policies do not replace the current one", async (t) => {
  const state = fakeChrome(t);
  const enforcement = createEnforcement({ onChange() {}, reconnect() {} });
  await enforcement.setPolicy(policy({ revision: 5 }));
  assert.equal(enforcement.setPolicy({ revision: 6 }), false);
  await enforcement.setPolicy(policy({ revision: 4, strict: ["old.com"] }));
  assert.equal(enforcement.policy().revision, 5);
  assert.deepEqual(state.rules.map(({ condition }) => condition.requestDomains[0]), ["example.com"]);
  // A desktop application that was started again begins a new sequence.
  await enforcement.setConnected(false);
  await enforcement.setPolicy(policy({ revision: 1, strict: ["new.com"] }));
  assert.deepEqual(state.rules.map(({ condition }) => condition.requestDomains[0]), ["new.com"]);
});

test("the copy of the policy is stored later if it could not be stored at first", async (t) => {
  const state = fakeChrome(t);
  const enforcement = createEnforcement({ onChange() {}, reconnect() {} });
  state.storageFails = true;
  await enforcement.setPolicy(policy());
  assert.equal(state.rules.length, 1, "the rules apply anyway");
  state.storageFails = false;
  await enforcement.onAlarm("eclipse-desktop");
  assert.equal(state.session.desktopPolicy.policy.revision, 1);
});

test("used-up limits have rules of their own that end with the day", async (t) => {
  const noon = new Date(2026, 5, 10, 12).getTime();
  const late = new Date(2026, 5, 10, 23, 50).getTime();
  const midnight = new Date(2026, 5, 11).getTime();
  const limits = [{ id: "a", pattern: "a.com", usedUp: true }, { id: "b", pattern: "b.com", usedUp: false }];
  const values = policy({ strict: [], sessionActive: false, limits });
  assert.equal(limitLeaseEnd({ policy: values, contactAt: noon }), noon + LEASE_MS);
  assert.equal(limitLeaseEnd({ policy: values, contactAt: late }), midnight);
  assert.equal(limitLeaseEnd({ policy: policy(), contactAt: noon }), null);

  t.mock.timers.enable({ apis: ["Date"], now: late });
  const manual = { id: 1, condition: { requestDomains: ["youtube.com"] } };
  const state = fakeChrome(t, { rules: [manual] });
  let changes = 0;
  const enforcement = createEnforcement({ onChange() { changes += 1; }, reconnect() {} });
  await enforcement.setPolicy({ ...values, strict: ["x.com"] });
  assert.deepEqual(state.rules.map(({ id, condition }) => [id, condition.requestDomains[0]]), [[1, "youtube.com"], [FIRST_RULE_ID, "x.com"], [FIRST_LIMIT_ID, "a.com"]]);
  assert.deepEqual(["x.com", "a.com", "b.com"].map((host) => enforcement.heldBy((pattern) => pattern === host)), ["strict", "limit", null]);
  await enforcement.setPolicy({ ...values, revision: 2 });
  await enforcement.setConnected(false);
  assert.deepEqual([enforcement.strictHeld(), enforcement.limitHeld()], [false, true]);
  const before = changes;
  t.mock.timers.setTime(midnight + 1);
  await enforcement.onAlarm("eclipse-desktop");
  assert.deepEqual([state.rules, enforcement.limitHeld(), changes - before], [[manual], false, 1]);
});
