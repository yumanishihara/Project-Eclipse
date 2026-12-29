import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { buildFirefoxExtension } from "../../apps/desktop/scripts/firefox-extension.mjs";

const source = new URL("../../apps/chrome-extension/", import.meta.url);

test("the extension for Firefox differs only in its manifest", (t) => {
  const folder = join(mkdtempSync(join(tmpdir(), "eclipse-firefox-")), "extension");
  t.after(() => rmSync(join(folder, ".."), { recursive: true }));
  buildFirefoxExtension(folder);
  const chromium = JSON.parse(readFileSync(new URL("manifest.json", source), "utf8"));
  const firefox = JSON.parse(readFileSync(join(folder, "manifest.json"), "utf8"));
  for (const name of ["permissions", "host_permissions", "content_scripts", "web_accessible_resources", "incognito", "action", "version"]) {
    assert.deepEqual(firefox[name], chromium[name], name);
  }
  assert.deepEqual(firefox.background, { scripts: ["background.js"], type: "module" });
  assert.equal(firefox.browser_specific_settings.gecko.id, "eclipse@project-eclipse.app");
  assert.equal(firefox.key ?? firefox.minimum_chrome_version, undefined);
  for (const file of ["background.js", "browser.js", "assessment/worker.js"]) {
    assert.ok(existsSync(join(folder, file)));
    assert.equal(readFileSync(join(folder, file), "utf8"), readFileSync(new URL(file, source), "utf8"));
  }
});

async function load(t, scheme) {
  globalThis.chrome = { runtime: { getURL: () => `${scheme}://eclipse/` } };
  t.after(() => { delete globalThis.chrome; });
  return import(new URL("browser.js", source));
}

test("Chromium has to identify the document itself", async (t) => {
  const { documentOf, sameDocument, toDocument } = await load(t, "chrome-extension");
  const claimed = { document: "a".repeat(32) };
  const sender = { documentId: "D1", documentLifecycle: "active" };
  assert.equal(documentOf(sender, claimed), "D1");
  assert.equal(documentOf({}, claimed), null);
  assert.equal(documentOf({ documentId: "D1", documentLifecycle: "prerender" }, claimed), null);
  assert.equal(documentOf({ documentId: "D1" }, claimed), null);
  assert.equal(sameDocument({ documentId: "D1", url: "u" }, sender, "u"), true);
  assert.equal(sameDocument({ documentId: "D2", url: "u" }, sender, "u"), false);
  assert.equal(sameDocument({ url: "u" }, {}, "u"), false);
  assert.deepEqual(toDocument("D1"), { documentId: "D1", frameId: 0 });
});

test("Firefox may leave the name to the content script, but never the address", async (t) => {
  const { documentOf, sameDocument, toDocument } = await load(t, "moz-extension");
  assert.equal(documentOf({}, { document: "a".repeat(32) }), "a".repeat(32));
  for (const document of [undefined, "", "1:2", "A".repeat(32), "a".repeat(33), {}]) assert.equal(documentOf({}, { document }), null);
  assert.equal(documentOf({ documentId: "D1" }, {}), "D1");
  assert.equal(sameDocument({ url: "u" }, {}, "u"), true);
  assert.equal(sameDocument({ url: "other" }, {}, "u"), false);
  assert.equal(sameDocument(null, {}, "u"), false);
  assert.deepEqual(toDocument(undefined), { frameId: 0 });
});
