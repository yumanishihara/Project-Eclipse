import * as backend from "../backend";
import type { CatalogModel, Download } from "../backend";
import { h } from "../dom";
import { aiStatus } from "../status";
import { act, button, card, chip, choice, deleteAll, gib, gigabytes, hint, number, onMac, run, toggle, update, view } from "./controls";

const setModel = (values: object) => update({ model: values });
const setResources = (values: object) => update({ resources: values });
export const FITS = { gpu: "Runs on your GPU", shared: "Runs on your GPU and CPU together", cpu: "Runs on your CPU, slowly", no: "Needs more memory than this computer has" };

const accuracy = ({ correct, decisions, testedInEclipse }: CatalogModel) =>
  `${Math.round((100 * correct) / decisions)} % (${correct} of ${decisions}${testedInEclipse ? "" : ", tested with another program"})`;

function facts(model: CatalogModel, status?: string) {
  const rows: [string, string][] = [["Quantization", model.quantization], ["Download size", gigabytes(model.megabytes * 1e6)], ["RAM", `about ${gib(model.ramMib)} on the CPU`],
    ["VRAM", `about ${gib(model.vramMib)} on the GPU`], ["Eclipse benchmark", accuracy(model)], ["License", model.license]];
  if (status) rows.push(["Status", status]);
  return h("dl", {}, ...rows.flatMap(([name, value]) => [h("dt", {}, name), h("dd", {}, value)]));
}

export function progress({ phase, received, total, message }: Download) {
  const done = total ? `${gigabytes(received)} of ${gigabytes(total)}` : "";
  const text = { preparing: "Preparing", downloading: "Downloading", waiting: "Trying again soon", verifying: "Checking the file", failed: "Not finished" }[phase];
  return h("div", { role: "status" }, chip(phase === "failed" ? "bad" : "wait", [text, done].filter(Boolean).join(": ")),
    total > 0 && h("progress", { max: total, value: received, "aria-label": "Downloaded" }), message && hint(message));
}

let hardwareAsked = false;

export function catalog(open = !view.state.settings.model.modelPath, title = "Change model") {
  const { models, download, locked } = view.state;
  if (!hardwareAsked && models.some((model) => model.fit === null)) {
    hardwareAsked = true;
    void act("checkHardware");
  }
  const running = download !== null && download.phase !== "failed";
  const entry = (model: CatalogModel) => {
    const own = download?.key === model.key ? download : null;
    const label = model.recommended ? "Recommended" : model.alternative ? "Best for this computer" : null;
    const state = model.selected ? "In use" : own ? "Downloading" : model.installed ? "Downloaded" : model.partialBytes ? "Partly downloaded" : "Not downloaded";
    return h("li", {}, h("div", {},
      h("details", { id: `model-${model.key}` }, h("summary", {}, h("span", {}, model.name, " ", label && h("span", { class: "chip", "data-tone": "good" }, label))), facts(model, state), model.caution && hint(model.caution)),
      hint(model.fit ? `${FITS[model.fit]}.` : "Checking your hardware…"), own && progress(own)),
      h("span", { class: "row" },
        own && running ? button(`stop-${model.key}`, "Stop", () => act("stopDownload"))
          : model.selected ? h("span", { class: "chip", "data-tone": "good" }, "In use")
          : model.installed ? button(`use-${model.key}`, "Use", () => act("useModel", { key: model.key }), { primary: true, disabled: locked })
          : button(`download-${model.key}`, model.partialBytes ? "Continue" : model.fit === "no" ? "Download anyway" : "Download", () => act("downloadModel", { key: model.key }), { primary: model.recommended && model.fit !== "no", disabled: running }),
        !(own && running) && !model.selected && (model.installed || model.partialBytes > 0) && button(`delete-${model.key}`, "Delete", () => act("deleteModel", { key: model.key }, "Deleted."))));
  };
  return h("details", { id: "change-model", open }, h("summary", {}, title),
    hint("Eclipse downloads a model from Hugging Face only when you choose it here, and checks that the file is complete. Afterwards everything works offline."),
    h("ul", { class: "list" }, ...[...models].sort((a, b) => Number(b.recommended) - Number(a.recommended)).map(entry)),
    hint("Or use another model in the GGUF format. Eclipse checks the file first."),
    h("div", { class: "row" }, button("choose-model", "Choose GGUF file", () => run(() => backend.chooseFile("model")), { disabled: locked }),
      button("model-page", "Find models online", () => run(() => backend.openPlace("modelPage"))),
      view.state.settings.model.modelPath && button("clear-model", "Use no model", () => act("clearModel"), { disabled: locked })));
}

export function localAi() {
  const { settings, ai: status, models, memory, locked } = view.state;
  const { tone, text, help } = aiStatus(view.state);
  const known = models.find(({ selected }) => selected);
  const own: [string, string][] = status.model ? [["Architecture", status.model.architecture], ["File size", gib(status.model.sizeMib)], ["File", settings.model.modelPath ?? ""], ["Eclipse benchmark", "Not tested"]] : [];
  return [
    card("AI model",
      h("p", {}, h("strong", {}, known?.name ?? status.model?.name ?? "No model")), chip(tone, text), help && hint(help), status.backend && hint(`Runs on: ${status.backend}`),
      (["failed", "suspended"].includes(status.phase) || (status.phase === "ready" && status.message)) && h("div", { class: "row" }, button("retry", "Try again", () => act("retryAi"))),
      (known || own.length > 0) && h("details", { id: "model-details" }, h("summary", {}, "Details"),
        known ? facts(known) : h("dl", {}, ...own.flatMap(([name, value]) => [h("dt", {}, name), h("dd", {}, value)])),
        status.runtime && hint(`Expected: ${status.runtime.estimate}.${view.state.runtimeMemory ? ` Measured: ${gib(view.state.runtimeMemory.currentMib)} of RAM.` : ""}`)),
      catalog()),
    !settings.aiEnabled && card("", toggle("ai-enabled", "Use AI", false, (value) => update({ aiEnabled: value }), { note: "It was turned off in an earlier version. Without it only your blocklist works." })),
    card("",
      choice("backend", "Run the model on", settings.model.backend, [["auto", "Automatic"], ["gpu", "GPU"], ["cpu", "CPU"]], (value) => setModel({ backend: value }), { note: "Automatic prefers the GPU.", disabled: locked }),
      toggle("keep-loaded", "Always keep the AI model loaded", settings.keepModelLoaded, (value) => update({ keepModelLoaded: value }), { note: "Answers come faster at the beginning of a session, but the memory stays in use." })),
    card("This computer", hint(`RAM: ${gib(memory.ramAvailableMib)} of ${gib(memory.ramTotalMib)} available.${memory.vramFreeMib === null ? "" : ` GPU memory: ${gib(memory.vramFreeMib)} of ${gib(memory.vramTotalMib ?? 0)} free.`}${memory.pressure ? ` Memory pressure: ${memory.pressure}.` : ""}`),
      ...view.state.gpus.map((gpu) => hint(gpu)))
  ];
}

export function advanced() {
  const { settings: { model, resources, evaluateOutsideSessions }, runtimeRelease, ai, locked } = view.state;
  const disabled = locked;
  return [
    card("",
      number("gpu-layers", "GPU layers", model.gpuLayers, 0, 999, (value) => setModel({ gpuLayers: value }), { optional: true, disabled }),
      number("threads", "CPU threads", model.threads, 1, 128, (value) => setModel({ threads: value }), { optional: true, disabled }),
      number("context", "Context size in tokens", model.contextTokens, 1024, 32768, (value) => setModel({ contextTokens: value }), { disabled })),
    card("",
      number("load-timeout", "Maximum model startup time in seconds", model.loadTimeoutSeconds, 30, 900, (value) => setModel({ loadTimeoutSeconds: value }), { disabled }),
      number("cooldown", "Wait before reloading the model in seconds", resources.cooldownSeconds, 30, 120, (value) => setResources({ cooldownSeconds: value }), { disabled, note: onMac() ? "Counts from when the memory pressure is not red any more. Doubles each time it turns red again in the same session." : "After Eclipse had to unload it because memory was short." }),
      number("unload", "Model unload delay after a focus session in seconds", resources.releaseDelaySeconds, 10, 3600, (value) => setResources({ releaseDelaySeconds: value }),
        { disabled: evaluateOutsideSessions, note: evaluateOutsideSessions ? "Not used while AI evaluation stays active outside focus sessions." : "" })),
    card("llama-server", hint(model.runtimePath ?? `Bundled runtime, llama.cpp ${runtimeRelease}`), ai.runtime && hint(`It reports: ${ai.runtime.reported}`),
      hint(`Another one is checked before Eclipse uses it.${onMac() ? "" : " It has to fit your GPU."}`),
      h("div", { class: "row" }, button("choose-runtime", "Change llama-server", () => run(() => backend.chooseFile("runtime")), { disabled }),
        model.runtimePath && button("clear-runtime", "Restore bundled runtime", () => act("clearRuntime"), { disabled }))),
    card("", h("div", { class: "row" }, deleteAll("reset-advanced", "Reset to default Advanced settings", () => act("resetAdvanced", {}, "Reset."), disabled)))
  ];
}
