import assert from "node:assert/strict";
import { access, readFile, readdir, realpath, stat, mkdir, mkdtemp, writeFile, rm } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const root = fileURLToPath(new URL("../../", import.meta.url));
const extensionDirectory = "chrome-extension";
const excluded = new Set([".git", ".kilo", ".tmp", "node_modules", "dist", "build", "coverage", "test-results"]);
const requiredDirectories = ["blocking", "extraction", "pages", "popup", "sidepanel"];
const requiredDocuments = ["docs/architecture/overview.md", "docs/architecture/chrome-extension.md",
  "docs/requirements.md", "docs/roadmap.md", "AGENTS.md", "README.md", "LICENSE"];
const requiredScripts = ["test", "test:unit", "test:integration", "test:server", "test:architecture"];
const obsoleteApplication = ["apps", extensionDirectory, extensionDirectory].join("/");
const managedCheckouts = [".kilo", "worktrees"].join("/");

function contained(base, target) {
  const relative = path.relative(base, target);
  assert.ok(relative !== ".." && !relative.startsWith(`..${path.sep}`) && !path.isAbsolute(relative),
    "Structural scan/reference must remain within its declared root");
}

async function objectJSON(file) {
  let value;
  try { value = JSON.parse(await readFile(file, "utf8")); }
  catch { throw new Error(`Invalid JSON configuration: ${file}`); }
  assert.ok(value && typeof value === "object" && !Array.isArray(value), `Configuration must be an object: ${file}`);
  return value;
}

async function files(directory, base, seen = new Set()) {
  const resolved = await realpath(directory);
  contained(base, resolved);
  if (path.relative(base, resolved).split(path.sep).some((part) => excluded.has(part))) return [];
  assert.ok(!seen.has(resolved), "Cyclic source directories are not supported");
  seen.add(resolved);
  const result = [];
  for (const name of await readdir(directory)) {
    if (excluded.has(name)) continue;
    const full = path.join(directory, name);
    const target = await realpath(full);
    contained(base, target);
    if (path.relative(base, target).split(path.sep).some((part) => excluded.has(part))) continue;
    const info = await stat(full);
    if (info.isDirectory()) result.push(...await files(full, base, seen));
    else if (info.isFile()) result.push(full);
    else assert.fail(`Non-regular source entry: ${full}`);
  }
  return result;
}

async function referencedFile(application, reference) {
  assert.ok(typeof reference === "string" && reference.trim(), "Manifest entry point must be a nonempty local path");
  assert.doesNotMatch(reference, /^(?:[a-z][a-z\d+.-]*:|\/\/)/i, "Remote/absolute entry points are not packaged resources");
  const local = decodeURIComponent(reference.split(/[?#]/)[0]).replace(/^\//, "");
  assert.ok(!path.win32.isAbsolute(local) && !path.isAbsolute(local), "Entry point must be extension-relative");
  const file = path.resolve(application, local);
  contained(application, file);
  contained(application, await realpath(file));
  assert.equal((await stat(file)).isFile(), true, `Missing packaged entry point: ${reference}`);
}

async function checkComponents(base) {
  const application = path.join(base, "apps", extensionDirectory);
  for (const directory of requiredDirectories) {
    assert.equal((await stat(path.join(application, directory))).isDirectory(), true);
  }
  // The fixed local blocking destination remains an essential application entry point.
  for (const file of ["manifest.json", "background.js", "content.js", "pages/blocked.html"]) {
    assert.equal((await stat(path.join(application, file))).isFile(), true, file);
  }
  const manifest = await objectJSON(path.join(application, "manifest.json"));
  await referencedFile(application, manifest.background?.service_worker);
  await referencedFile(application, manifest.action?.default_popup);
  await referencedFile(application, manifest.side_panel?.default_path);
  assert.ok(Array.isArray(manifest.content_scripts) && manifest.content_scripts.length > 0, "Content entry points must be declared");
  for (const script of manifest.content_scripts) {
    assert.ok(Array.isArray(script.js) && script.js.length > 0, "Content script files must be declared");
    for (const file of [...script.js, ...(script.css ?? [])]) await referencedFile(application, file);
  }
}

async function checkImplementations(base) {
  const application = path.join(base, "apps", extensionDirectory);
  const manifests = [];
  for (const file of await files(path.join(base, "apps"), base)) {
    if (path.basename(file) !== "manifest.json") continue;
    const value = await objectJSON(file);
    if (Object.hasOwn(value, "manifest_version")) manifests.push(file);
  }
  assert.deepEqual(manifests, [path.join(application, "manifest.json")]);
  await assert.rejects(access(path.join(application, "chrome-extension")), { code: "ENOENT" });
}

async function checkActiveReferences(base) {
  const top = await readdir(path.join(base, "tests"));
  assert.equal(top.some((name) => /\.test\.[cm]?js$/.test(name)), false);
  const active = await files(path.join(base, "apps"), base);
  for (const directory of ["unit", "integration"]) {
    const tests = (await files(path.join(base, "tests", directory), base)).filter((name) => /\.test\.[cm]?js$/.test(name));
    assert.ok(tests.length > 0, `${directory} must not silently run zero tests`);
    active.push(...tests);
  }
  for (const file of active.filter((name) => /\.(?:[cm]?js|jsx|tsx?|html|css|json)$/.test(name))) {
    const source = (await readFile(file, "utf8")).replace(/\\+/g, "/").replace(/\/+/g, "/");
    assert.ok(!source.includes(obsoleteApplication), `Obsolete application dependency: ${file}`);
    assert.ok(!source.includes(managedCheckouts), `Active code may not rely on managed checkouts: ${file}`);
  }
}

async function checkDocuments(base) {
  for (const file of requiredDocuments) {
    assert.equal((await stat(path.join(base, file))).isFile(), true, file);
  }
}

async function checkConfiguration(base) {
  const project = await objectJSON(path.join(base, "package.json"));
  const manifest = await objectJSON(path.join(base, "apps", extensionDirectory, "manifest.json"));
  assert.equal(project.private, true);
  assert.ok(typeof project.name === "string" && project.name.trim(), "Package name must be configured");
  assert.match(project.version, /^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/, "Use synchronized release-form SemVer");
  assert.equal(project.version, manifest.version);
  assert.ok(manifest.version.split(".").every((part) => Number(part) <= 65535), "Version must also be valid for Chrome");
  assert.equal(manifest.manifest_version, 3);
  for (const script of requiredScripts) {
    assert.ok(typeof project.scripts?.[script] === "string" && project.scripts[script].trim(), `Missing development command: ${script}`);
  }
  if (project.type !== undefined) assert.ok(["module", "commonjs"].includes(project.type), "Invalid package module type");
  for (const field of ["dependencies", "devDependencies", "optionalDependencies", "peerDependencies"]) {
    if (project[field] === undefined) continue;
    assert.ok(project[field] && typeof project[field] === "object" && !Array.isArray(project[field]), `${field} must be a declaration map`);
    for (const [name, declaration] of Object.entries(project[field])) {
      assert.ok(name.trim() && name.trim() === name && typeof declaration === "string" && declaration.trim(), `Invalid ${field} declaration`);
    }
  }
}

async function checkIgnoreRules(base) {
  const ignore = await readFile(path.join(base, ".gitignore"), "utf8");
  const rules = ignore.split(/\r?\n/).map((line) => line.trim()).filter((line) => line && !line.startsWith("#"));
  const normalized = rules.map((line) => line.replace(/^\//, "").replace(/\/\*\*$/, "/"));
  const manager = [".kilo", "agent-manager.json"].join("/");
  assert.ok(normalized.includes(`${managedCheckouts}/`), "Generated checkout exclusion must be shared");
  assert.ok(normalized.includes(manager), "Local manager-state exclusion must be shared");
  assert.equal(normalized.some((line) => [".kilo", ".kilo/"].includes(line)), false, "Do not hide all shared agent configuration");
}

const checks = [checkComponents, checkImplementations, checkActiveReferences, checkDocuments, checkConfiguration, checkIgnoreRules];
async function checkRepository(base) { for (const check of checks) await check(base); }

test("canonical application retains essential components and valid packaged entry points", () => checkComponents(root));
test("one active Chrome extension implementation remains canonical alongside other applications", () => checkImplementations(root));
test("active tests and application source do not reference obsolete or managed implementations", () => checkActiveReferences(root));
test("required official documentation exists without fixing the documentation inventory", () => checkDocuments(root));
test("valid private package configuration synchronizes the Chrome application version", () => checkConfiguration(root));
test("shared ignore rules exclude generated checkouts and state without hiding agent configuration", () => checkIgnoreRules(root));

// Synthetic repositories are test data only. Never copy or mutate the real application.
async function fixture(t) {
  const parent = fileURLToPath(new URL("../fixtures/", import.meta.url));
  const base = await mkdtemp(path.join(parent, ".architecture-"));
  t.after(() => rm(base, { recursive: true, force: true }));
  async function put(relative, value = "// Synthetic structural fixture only.\n") {
    const file = path.join(base, relative);
    contained(base, file);
    await mkdir(path.dirname(file), { recursive: true });
    await writeFile(file, typeof value === "object" ? JSON.stringify(value) : value);
  }
  const application = ["apps", extensionDirectory].join("/");
  const manifest = { manifest_version: 3, name: "Synthetic extension", version: "0.4.0",
    background: { service_worker: "background.js", type: "module" },
    action: { default_popup: "popup/popup.html" }, side_panel: { default_path: "sidepanel/sidepanel.html" },
    content_scripts: [{ matches: ["https://example.test/*"], js: ["content.js"] }] };
  const project = { name: "architecture-fixture", version: manifest.version, private: true, type: "module",
    scripts: Object.fromEntries(requiredScripts.map((name) => [name, "node --test"])) };
  for (const name of requiredDirectories) await mkdir(path.join(base, application, name), { recursive: true });
  for (const file of ["background.js", "content.js", "pages/blocked.html", "popup/popup.html", "sidepanel/sidepanel.html"]) await put(`${application}/${file}`);
  await put(`${application}/manifest.json`, manifest);
  await put("package.json", project);
  for (const document of requiredDocuments) await put(document, "# Synthetic fixture\n");
  await put("tests/unit/example.test.mjs");
  await put("tests/integration/example.test.mjs");
  await put(".gitignore", `/${managedCheckouts}/\n/${[".kilo", "agent-manager.json"].join("/")}\n`);
  return { base, application, project, manifest, put,
    remove: (relative) => rm(path.join(base, relative), { recursive: true, force: true }) };
}

test("isolated fixture accepts supplementary architecture documents and supporting decision records", async (t) => {
  const f = await fixture(t);
  await f.put("docs/architecture/lifecycle-notes.md", "# Supplementary lifecycle notes\n");
  await f.put("docs/decisions/synthetic-decision.md", "# Supplementary synthetic decision\n");
  await checkRepository(f.base);
});

test("isolated fixture accepts additional components, source files, tests and supporting resources", async (t) => {
  const f = await fixture(t);
  await f.put(`${f.application}/additional-component/helper.js`);
  await f.put(`${f.application}/assets/example.svg`, "<svg></svg>");
  await f.put("tests/unit/additional-format-v2.test.mjs");
  await f.put("tests/fixtures/sample.json", { synthetic: true });
  await checkRepository(f.base);
});

test("isolated fixture accepts valid runtime, development, optional and peer dependencies without installation", async (t) => {
  const f = await fixture(t);
  Object.assign(f.project, { dependencies: { "synthetic-runtime": "^1.2.0" },
    devDependencies: { "@example/tool": "~2.0.0" }, optionalDependencies: { "synthetic-optional": "file:../optional" },
    peerDependencies: { "synthetic-peer": ">=3" } });
  await f.put("package.json", f.project);
  await checkRepository(f.base);
});

test("isolated fixture accepts a separate web application with its own manifest and independent version", async (t) => {
  const f = await fixture(t);
  await f.put("apps/web-dashboard/package.json", { name: "synthetic-dashboard", version: "2.0.0" });
  await f.put("apps/web-dashboard/manifest.json", { name: "Synthetic web app", start_url: "/", display: "standalone" });
  await f.put("apps/web-dashboard/index.js");
  await checkRepository(f.base);
});

test("isolated fixture accepts a future synchronized stable version without assuming permanent zero-major development", async (t) => {
  const f = await fixture(t);
  f.project.version = f.manifest.version = "1.2.3";
  await f.put("package.json", f.project);
  await f.put(`${f.application}/manifest.json`, f.manifest);
  await checkRepository(f.base);
});

test("isolated fixtures and generated artifacts are not counted as active Chrome implementations", async (t) => {
  const f = await fixture(t);
  for (const location of ["tests/fixtures/old", `${managedCheckouts}/synthetic`, "apps/web-dashboard/node_modules/sample", "apps/web-dashboard/dist"]) {
    await f.put(`${location}/manifest.json`, f.manifest);
  }
  await f.put(".gitignore", `${managedCheckouts}/**\n${[".kilo", "agent-manager.json"].join("/")}\n`);
  await checkRepository(f.base);
});

for (const location of [`apps/${extensionDirectory}/${extensionDirectory}`, "apps/extension-copy", `apps/${extensionDirectory}/backup`]) {
  test(`isolated fixture rejects a duplicate active Chrome manifest under ${location}`, async (t) => {
    const f = await fixture(t);
    await f.put(`${location}/manifest.json`, { ...f.manifest, name: "Renamed duplicate" });
    await assert.rejects(checkRepository(f.base), /deep-equal/);
  });
}

test("isolated fixture rejects a nested extension directory even before it has a manifest", async (t) => {
  const f = await fixture(t);
  await mkdir(path.join(f.base, f.application, extensionDirectory));
  await assert.rejects(checkRepository(f.base));
});

for (const missing of ["apps/chrome-extension", "apps/chrome-extension/manifest.json", "apps/chrome-extension/background.js",
  "apps/chrome-extension/pages/blocked.html", "apps/chrome-extension/popup/popup.html", "apps/chrome-extension/extraction", "docs/architecture/overview.md"]) {
  test(`isolated fixture rejects missing required component or document: ${missing}`, async (t) => {
    const f = await fixture(t);
    await f.remove(missing);
    await assert.rejects(checkRepository(f.base));
  });
}

for (const target of ["apps/chrome-extension/content.js", "tests/unit/additional.test.mjs", "apps/web-dashboard/index.js"]) {
  test(`isolated fixture rejects obsolete active application references in ${target}`, async (t) => {
    const f = await fixture(t);
    await f.put(target, `// Synthetic obsolete reference: ${obsoleteApplication}/content.js\n`);
    await assert.rejects(checkRepository(f.base), /Obsolete application dependency/);
  });
}

test("isolated fixture rejects managed-worktree dependencies and Windows-style obsolete references", async (t) => {
  const f = await fixture(t);
  await f.put("tests/unit/additional.test.mjs", `// ${managedCheckouts}/synthetic/source.js\n`);
  await assert.rejects(checkRepository(f.base), /managed checkouts/);
  await f.put("tests/unit/additional.test.mjs", `// ${obsoleteApplication.replace(/\//g, "\\\\")}\\\\content.js\n`);
  await assert.rejects(checkRepository(f.base), /Obsolete application dependency/);
});

for (const invalid of [{ dependencies: [] }, { devDependencies: { synthetic: "" } }, { version: "1.2.3" }, { scripts: { test: "" } }]) {
  test(`isolated fixture rejects invalid or inconsistent package configuration: ${JSON.stringify(invalid)}`, async (t) => {
    const f = await fixture(t);
    await f.put("package.json", { ...f.project, ...invalid });
    await assert.rejects(checkRepository(f.base));
  });
}

test("isolated fixture rejects malformed configuration JSON and escaping manifest entry points", async (t) => {
  const f = await fixture(t);
  await f.put("package.json", "{invalid JSON");
  await assert.rejects(checkRepository(f.base), /Invalid JSON/);
  await f.put("package.json", f.project);
  f.manifest.background.service_worker = "../../outside.js";
  await f.put(`${f.application}/manifest.json`, f.manifest);
  await assert.rejects(checkRepository(f.base), /declared root/);
});

test("isolated fixture rejects hiding shared agent configuration or omitting required local-state exclusions", async (t) => {
  const f = await fixture(t);
  await f.put(".gitignore", `/${managedCheckouts}/\n/${[".kilo", "agent-manager.json"].join("/")}\n/.kilo/\n`);
  await assert.rejects(checkRepository(f.base), /shared agent configuration/);
  await f.put(".gitignore", "node_modules/\n");
  await assert.rejects(checkRepository(f.base), /exclusion must be shared/);
});
