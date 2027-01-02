// Writes a digest of all files of a packaged extension into its build.js, so that the running
// extension can tell that an update of Eclipse replaced its files.
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, relative, sep } from "node:path";

export function stampExtension(folder) {
  const target = join(folder, "build.js");
  const source = readFileSync(target, "utf8");
  const line = /^export const BUILD = "[^"]*";$/m;
  if (!line.test(source)) throw new Error("build.js has no line for the build.");
  const hash = createHash("sha256");
  const files = readdirSync(folder, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile())
    .map((entry) => relative(folder, join(entry.parentPath, entry.name)).split(sep).join("/")).filter((name) => name !== "build.js").sort();
  for (const name of files) {
    const content = readFileSync(join(folder, name));
    hash.update(`${name}\0${content.length}\0`).update(content);
  }
  const build = hash.digest("hex");
  writeFileSync(target, source.replace(line, `export const BUILD = "${build}";`));
  return build;
}
