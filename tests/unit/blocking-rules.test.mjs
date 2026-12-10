import assert from "node:assert/strict";
import test from "node:test";
import { classifyBlockingRules, createBlockingRules, setBlockingEnabled } from "../../apps/chrome-extension/blocking/rules.js";

const domains = ["youtube.com", "instagram.com", "x.com", "tiktok.com", "facebook.com"];
const ids = [1, 2, 3, 4, 5];

test("rules use stable IDs, exact request domains, and main-frame redirects only", () => {
  const rules = createBlockingRules();
  assert.deepEqual(rules, domains.map((domain, index) => ({
    id: ids[index], priority: 1,
    action: { type: "redirect", redirect: { extensionPath: "/pages/blocked.html" } },
    condition: { requestDomains: [domain], resourceTypes: ["main_frame"] }
  })));
  assert.equal(classifyBlockingRules(rules), "on");
  assert.equal(classifyBlockingRules([]), "off");
  assert.equal(classifyBlockingRules(rules.slice(1)), "inconsistent");
  rules[0].condition.requestDomains[0] = "changed.example";
  assert.equal(createBlockingRules()[0].condition.requestDomains[0], "youtube.com");
});

test("rule inspection ignores ordering/default priority but detects partial, stale and restricted rules", () => {
  const unrelated = { id: 999, priority: 1, action: { type: "block" }, condition: { requestDomains: ["example.test"] } };
  const rules = createBlockingRules().reverse();
  delete rules[0].priority;
  assert.equal(classifyBlockingRules([unrelated, ...rules]), "on");
  assert.equal(classifyBlockingRules([unrelated]), "off");
  assert.equal(classifyBlockingRules(rules.slice(1)), "inconsistent");
  rules[0].action.redirect.extensionPath = "/wrong.html";
  assert.equal(classifyBlockingRules(rules), "inconsistent");
  const restricted = createBlockingRules();
  restricted[0].condition.urlFilter = "narrow";
  assert.equal(classifyBlockingRules(restricted), "inconsistent");
});

test("enable/disable are repeatable and preserve rules outside owned IDs", async (t) => {
  let installed = [{ id: 999, action: { type: "block" } }];
  const calls = [];
  globalThis.chrome = {
    declarativeNetRequest: {
      async updateDynamicRules(update) {
        calls.push(update);
        installed = installed.filter((rule) => !update.removeRuleIds.includes(rule.id));
        installed.push(...update.addRules);
      }
    }
  };
  t.after(() => { delete globalThis.chrome; });
  assert.deepEqual(await setBlockingEnabled(true), { ok: true, blockingEnabled: true });
  assert.deepEqual(installed.map((rule) => rule.id), [999, ...ids]);
  await setBlockingEnabled(true);
  assert.deepEqual(installed.map((rule) => rule.id), [999, ...ids]);
  assert.deepEqual(await setBlockingEnabled(false), { ok: true, blockingEnabled: false });
  await setBlockingEnabled(false);
  assert.deepEqual(installed, [{ id: 999, action: { type: "block" } }]);
  assert.equal(calls.length, 4);
  for (const call of calls) assert.deepEqual(call.removeRuleIds, ids);
});

test("invalid settings never update rules and DNR failures reject", async (t) => {
  let calls = 0;
  const failure = new Error("Host access unavailable");
  globalThis.chrome = { declarativeNetRequest: {
    async updateDynamicRules() { calls += 1; throw failure; }
  } };
  t.after(() => { delete globalThis.chrome; });
  for (const value of [undefined, null, "true", 1, {}, []]) {
    await assert.rejects(setBlockingEnabled(value), TypeError);
  }
  assert.equal(calls, 0);
  await assert.rejects(setBlockingEnabled(true), (error) => error === failure);
  await assert.rejects(setBlockingEnabled(false), (error) => error === failure);
  assert.equal(calls, 2);
});
