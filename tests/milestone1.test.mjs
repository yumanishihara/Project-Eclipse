import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { createBlockingRules, setBlockingEnabled } from "../apps/chrome-extension/blocking/rules.js";

const root = new URL("../apps/chrome-extension/", import.meta.url);
const domains = ["youtube.com", "instagram.com", "x.com", "tiktok.com", "facebook.com"];
const ids = [1, 2, 3, 4, 5];

test("manifest has only Milestone 1 permissions and existing local resources", async () => {
  const manifest = JSON.parse(await readFile(new URL("manifest.json", root), "utf8"));
  assert.equal(manifest.manifest_version, 3);
  assert.equal(manifest.minimum_chrome_version, "101");
  assert.deepEqual(manifest.permissions, ["declarativeNetRequestWithHostAccess"]);
  const matches = domains.map((domain) => `*://*.${domain}/*`);
  assert.deepEqual(manifest.host_permissions, matches);
  assert.deepEqual(manifest.background, { service_worker: "background.js", type: "module" });
  assert.equal(manifest.content_scripts, undefined);
  assert.equal(manifest.action, undefined);
  assert.equal(manifest.side_panel, undefined);
  assert.deepEqual(manifest.web_accessible_resources, [{
    resources: ["pages/blocked.html", "pages/blocked.css"], matches
  }]);
  for (const path of [manifest.background.service_worker, ...manifest.web_accessible_resources[0].resources]) {
    assert.ok((await readFile(new URL(path, root))).length > 0);
  }
});

test("rules use stable IDs, exact request domains, and main-frame redirects only", () => {
  const rules = createBlockingRules();
  assert.deepEqual(rules, domains.map((domain, index) => ({
    id: ids[index],
    priority: 1,
    action: { type: "redirect", redirect: { extensionPath: "/pages/blocked.html" } },
    condition: { requestDomains: [domain], resourceTypes: ["main_frame"] }
  })));
  rules[0].condition.requestDomains[0] = "changed.example";
  assert.equal(createBlockingRules()[0].condition.requestDomains[0], "youtube.com");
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
  globalThis.chrome = {
    declarativeNetRequest: {
      async updateDynamicRules() {
        calls += 1;
        throw failure;
      }
    }
  };
  t.after(() => { delete globalThis.chrome; });

  for (const value of [undefined, null, "true", 1, {}, []]) {
    await assert.rejects(setBlockingEnabled(value), TypeError);
  }
  assert.equal(calls, 0);
  await assert.rejects(setBlockingEnabled(true), (error) => error === failure);
  await assert.rejects(setBlockingEnabled(false), (error) => error === failure);
  assert.equal(calls, 2);
});

test("worker registers install listener, defaults off, and does not reset on restart/update", async (t) => {
  const updates = [];
  let listener;
  globalThis.chrome = {
    runtime: { onInstalled: { addListener(callback) { listener = callback; } } },
    declarativeNetRequest: {
      async updateDynamicRules(update) { updates.push(update); }
    }
  };
  t.after(() => {
    delete globalThis.chrome;
    delete globalThis.eclipseBlocking;
  });

  await import(new URL("background.js?test=first", root));
  assert.equal(typeof listener, "function");
  assert.deepEqual(updates, []);
  listener({ reason: "install" });
  assert.deepEqual(updates, [{ removeRuleIds: ids, addRules: [] }]);
  await globalThis.eclipseBlocking.setEnabled(true);
  assert.deepEqual(updates[1].addRules, createBlockingRules());
  await import(new URL("background.js?test=restart", root));
  listener({ reason: "update" });
  assert.equal(updates.length, 2);
});
