import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { notices, shipped } from "../../apps/desktop/scripts/third-party-notices.mjs";

const root = fileURLToPath(new URL("../../", import.meta.url));
const read = (file) => readFileSync(join(root, file), "utf8");
const library = { targets: [{ kind: ["lib"] }], source: "registry" };
const crate = (folder, name, license, files) => {
  const place = join(folder, name);
  mkdirSync(place);
  for (const [file, text] of Object.entries(files)) writeFileSync(join(place, file), text);
  return { ...library, id: name, name, version: "1.0.0", license, repository: `https://example.test/${name}`, manifest_path: join(place, "Cargo.toml") };
};

test("every library is listed with its text, and one without a text stops the build", (t) => {
  const folder = mkdtempSync(join(tmpdir(), "notices-"));
  t.after(() => rmSync(folder, { recursive: true }));
  const one = crate(folder, "one", "MIT", { "LICENSE-MIT": "Copyright One\r\nsynthetic terms" });
  const two = crate(folder, "two", "MIT", { LICENSE: "Copyright One\nsynthetic   terms", "NOTICE.txt": "Synthetic notice" });
  const three = crate(folder, "three", "MPL-2.0", {});
  const text = notices("Title", [one, two, three]);
  assert.equal(text.match(/Copyright One/g).length, 1, "the same text is shared");
  assert.match(text, /one 1\.0\.0 {2}\[MIT\] {2}https:\/\/example\.test\/one\ntwo 1\.0\.0/);
  assert.match(text, /Synthetic notice/);
  assert.match(text, /source: https:\/\/crates\.io\/crates\/three\/1\.0\.0/);
  assert.match(text, /Mozilla Public License Version 2\.0/);
  assert.throws(() => notices("Title", [crate(folder, "none", "MIT", {})]), /none 1\.0\.0 \(MIT\) contains no license text/);
});

test("only what is compiled into the programs counts", () => {
  const entry = (id, more) => ({ ...library, id, name: id, version: "1.0.0", ...more });
  const dep = (pkg, kind = null) => ({ pkg, dep_kinds: [{ kind }] });
  const packages = [entry("app", { source: null }), entry("used"), entry("deeper"), entry("builder"), entry("tester"), entry("macros", { targets: [{ kind: ["proc-macro"] }] }), entry("parser")];
  const deps = { app: [dep("used"), dep("builder", "build"), dep("tester", "dev"), dep("macros")], used: [dep("deeper")], macros: [dep("parser")] };
  const resolve = { nodes: packages.map(({ id }) => ({ id, deps: deps[id] ?? [] })) };
  assert.deepEqual(shipped({ packages, resolve }, ["app"]).map(({ name }) => name), ["deeper", "used"]);
});

test("the texts belong to the runtime and every offered model is named", () => {
  const { release, cuda } = JSON.parse(read("apps/desktop/runtime.json"));
  const overview = read("apps/desktop/THIRD-PARTY.md");
  assert.ok(read("apps/desktop/licenses/llama.cpp.txt").includes(`llama.cpp and ggml ${release} `));
  assert.ok(read("apps/desktop/licenses/windows.txt").includes(cuda.cccl));
  assert.ok(overview.includes(` ${release}`) && overview.includes(` ${cuda.toolkit}:`));
  assert.match(overview, /do not constitute legal advice/);
  const repositories = [...read("apps/desktop/core/src/library.rs").matchAll(/^ {8}repository: "([^"]+)"/gm)].map(([, name]) => name);
  assert.equal(repositories.length, 7);
  for (const name of repositories) assert.ok(overview.includes(`https://huggingface.co/${name})`), name);
  assert.match(read("README.md"), /\(ACKNOWLEDGEMENTS\.md\)/);
});
