import assert from "node:assert/strict";
import { access, readFile } from "node:fs/promises";
import test from "node:test";

const root = new URL("../../", import.meta.url);
const documents = ["README.md", "AGENTS.md", "docs/architecture/overview.md", "docs/architecture/chrome-extension.md",
  "docs/requirements.md", "docs/roadmap.md", "tests/manual/blocking.md", "tests/manual/metadata.md",
  "tests/manual/sidepanel.md", "tests/manual/extraction-test-migration.md", "tests/manual/blocking-viewer-test-migration.md",
  "tests/manual/repository-validation.md"];

test("maintained official and manual documentation links resolve within the canonical repository", async () => {
  for (const document of documents) {
    const url = new URL(document, root);
    const source = await readFile(url, "utf8");
    for (const match of source.matchAll(/\[[^\]]*\]\(([^\s)]+)(?:\s+"[^"]*")?\)/g)) {
      const target = match[1];
      if (/^(?:https?:|mailto:|#)/.test(target)) continue;
      const local = new URL(target, url);
      local.hash = "";
      assert.ok(local.href.startsWith(root.href), `Link escapes repository: ${document}: ${target}`);
      await assert.doesNotReject(access(local), `Broken link: ${document}: ${target}`);
    }
  }
});
