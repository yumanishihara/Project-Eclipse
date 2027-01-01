// The complete chain with a real llama-server and a real GGUF file. Skipped unless
// ECLIPSE_LLAMA_SERVER and ECLIPSE_MODEL are set. It checks that inference works, not
// that the answers are good, so tests/fixtures/make-tiny-model.py is sufficient.
import assert from "node:assert/strict";
import { test } from "node:test";
import { build, open, realModel, start, startBackend, until } from "./harness.mjs";

test("pages are classified by llama.cpp", { skip: !realModel && "no model configured" }, async (t) => {
  build();
  const browser = await start();
  t.after(() => browser.stop());
  const backend = await startBackend(browser.dataDir);
  t.after(() => backend.close());
  await backend.action("finishOnboarding", { consent: true });
  await backend.action("addTask", { title: "Write the synthetic report" });
  await backend.action("startSession", { minutes: 30 });
  // The runtime also checks the task. A model with random weights may not accept it.
  const checked = await until(async () => { const { session, gate, tasks } = await backend.snapshot(); return (session || gate?.state === "unclear") && tasks[0]; }, "the task is checked", 90000);
  t.diagnostic(`task check: ${checked.check}`);
  assert.ok(["accepted", "unclear"].includes(checked.check), "the runtime answered");
  if (checked.check === "unclear") await backend.action("confirmTask", { id: checked.id });
  await until(async () => (await backend.snapshot()).ai.phase === "ready", "model is loaded", 180000);
  const page = await browser.context.newPage();
  for (let index = 1; index <= 3; index += 1) {
    await page.goto(`http://real.com/${index}?title=Synthetic+page+${index}`);
    await until(async () => (await backend.snapshot()).cachedDecisions === index, `page ${index} is classified`, 60000);
  }
  await backend.action("stopSession");
  await open(page);
  await until(async () => (await backend.snapshot()).ai.phase !== "failed", "no error");
  assert.equal((await backend.snapshot()).ai.model.architecture.startsWith("qwen"), true);
});
