// Makes the extension for Firefox from apps/chrome-extension. The source is the same; only the
// manifest differs, because Firefox has no service workers and names extensions itself.
//
//   node scripts/firefox-extension.mjs [folder]
import { cpSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const source = join(root, "../chrome-extension");

export function firefoxManifest(manifest) {
  const { key: _key, minimum_chrome_version: _chrome, background, ...shared } = manifest;
  return {
    ...shared,
    background: { scripts: [background.service_worker], type: background.type },
    browser_specific_settings: {
      gecko: {
        id: readFileSync(join(root, "core/src/registration.rs"), "utf8").match(/FIREFOX_ID: &str = "([^"]+)"/)[1],
        // The first long-term version that grants website access when an extension is installed.
        strict_min_version: "128.0",
        data_collection_permissions: { required: ["none"] }
      }
    }
  };
}

export function buildFirefoxExtension(folder) {
  rmSync(folder, { recursive: true, force: true });
  cpSync(source, folder, { recursive: true });
  const manifest = firefoxManifest(JSON.parse(readFileSync(join(source, "manifest.json"), "utf8")));
  writeFileSync(join(folder, "manifest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  return folder;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  console.log(`Firefox extension: ${buildFirefoxExtension(resolve(process.argv[2] ?? join(root, "build/firefox-extension")))}`);
}
