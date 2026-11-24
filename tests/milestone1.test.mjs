import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { createBlockingRules, setBlockingEnabled } from "../apps/chrome-extension/blocking/rules.js";

const root = new URL("../apps/chrome-extension/", import.meta.url);
const domains = ["youtube.com", "instagram.com", "x.com", "tiktok.com", "facebook.com"];
const ids = [1, 2, 3, 4, 5];

test("manifest preserves DNR host/resource scope with authorized Phase 3 access", async () => {
  const manifest = JSON.parse(await readFile(new URL("manifest.json", root), "utf8"));
  assert.equal(manifest.manifest_version, 3);
  assert.equal(manifest.minimum_chrome_version, "112");
  assert.deepEqual(manifest.permissions, ["declarativeNetRequestWithHostAccess", "storage", "webNavigation"]);
  const matches = domains.map((domain) => `*://*.${domain}/*`);
  assert.deepEqual(manifest.host_permissions, matches);
  assert.deepEqual(manifest.background, { service_worker: "background.js", type: "module" });
  assert.deepEqual(manifest.content_scripts, [{
    matches: ["http://*/*", "https://*/*"],
    js: ["extraction/page-text.js", "extraction/search-query.js", "content.js"],
    run_at: "document_idle", all_frames: false, world: "ISOLATED"
  }]);
  assert.deepEqual(manifest.action, { default_title: "Project Eclipse", default_popup: "popup/popup.html" });
  assert.equal(manifest.side_panel, undefined);
  assert.deepEqual(manifest.web_accessible_resources, [{
    resources: ["pages/blocked.html", "pages/blocked.css"], matches
  }]);
  for (const path of [manifest.background.service_worker, manifest.action.default_popup,
    "popup/popup.js", "popup/extraction-control.js", "popup/popup.css",
    ...manifest.content_scripts[0].js, ...manifest.web_accessible_resources[0].resources]) {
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
