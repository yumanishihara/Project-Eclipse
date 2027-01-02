import assert from "node:assert/strict";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { renew } from "../../apps/chrome-extension/desktop/renewal.js";
import { stampExtension } from "../../apps/desktop/scripts/stamp-extension.mjs";

const source = fileURLToPath(new URL("../../apps/chrome-extension", import.meta.url));
const [old, next] = ["a".repeat(64), "b".repeat(64)];

function setup(t, file) {
  const local = {};
  const state = { reloads: 0, local };
  globalThis.chrome = {
    runtime: { getURL: (path) => `chrome-extension://eclipse/${path}`, reload: () => { state.reloads += 1; } },
    storage: { local: { async get(key) { return { [key]: local[key] }; }, async set(values) { Object.assign(local, values); } } }
  };
  t.mock.method(globalThis, "fetch", async (address) => {
    assert.equal(address, "chrome-extension://eclipse/build.js");
    if (file === null) throw new TypeError("Failed to fetch");
    return { text: async () => file };
  });
  t.after(() => { delete globalThis.chrome; });
  return state;
}
const stamped = (build) => `// Comment.\nexport const BUILD = "${build}";\n`;

test("new files reload the extension once", async (t) => {
  const state = setup(t, stamped(next));
  assert.equal(await renew(old), true);
  assert.equal(await renew(old), false, "a browser that keeps the old files is not reloaded forever");
  assert.equal(state.reloads, 1);
});

test("the same, missing, incomplete or unstamped files change nothing", async (t) => {
  for (const file of [stamped(old), null, "", "export const BUILD = \"bb", stamped("development")]) {
    const state = setup(t, file);
    assert.equal(await renew(old), false);
    assert.equal(state.reloads, 0);
    t.mock.restoreAll();
  }
});

test("the stamp depends on the content only", (t) => {
  const folder = mkdtempSync(join(tmpdir(), "eclipse-stamp-"));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  cpSync(source, folder, { recursive: true });
  const first = stampExtension(folder);
  assert.match(first, /^[0-9a-f]{64}$/);
  assert.ok(readFileSync(join(folder, "build.js"), "utf8").includes(`export const BUILD = "${first}";`));
  assert.equal(stampExtension(folder), first);
  writeFileSync(join(folder, "assessment/overlay.js"), "// Changed.\n");
  assert.notEqual(stampExtension(folder), first);
});
