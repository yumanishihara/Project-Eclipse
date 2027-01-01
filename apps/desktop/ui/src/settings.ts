// The full window: sessions, schedules, website lists, AI, privacy and the browser connection.
import * as backend from "./backend";
import type { Schedule, SiteList, Snapshot } from "./backend";
import { clearDrafts, clock, duration, errorText, h, rerender } from "./dom";
import { aiStatus, browserStatus } from "./status";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const app = document.getElementById("app")!;
const nav = h("nav", { "aria-label": "Settings" });
const main = h("main", { class: "settings", tabindex: "-1" });
const message = h("p", { class: "toast", role: "status", hidden: true });
let state: Snapshot;
let editing: Schedule | null = null;
let startsAtSignIn: boolean | null = null;
let shown = "";
let timer = 0;

function say(text: string, bad = false) {
  message.textContent = text;
  message.classList.toggle("bad", bad);
  message.hidden = false;
  clearTimeout(timer);
  timer = window.setTimeout(() => { message.hidden = true; }, bad ? 9000 : 3000);
}

async function run(action: () => Promise<unknown>, done?: string): Promise<boolean> {
  try {
    await action();
    await refresh();
    if (done) say(done);
    return true;
  } catch (problem) {
    say(errorText(problem), true);
    await refresh(true); // Shows the real values again.
    return false;
  }
}

const act = (type: string, values = {}, done?: string) => run(() => backend.dispatch(type, values), done);
const update = (patch: object) => act("updateSettings", { patch }, "Saved.");

// ----- Building blocks -----

const card = (title: string, ...content: Parameters<typeof h>[2][]) => h("section", { class: "card" }, h("h2", {}, title), ...content);
const hint = (text: string) => h("p", { class: "hint" }, text);
const button = (id: string, text: string, onclick: () => unknown, primary = false, disabled = false) => h("button", { type: "button", id, class: primary && "primary", disabled, onclick }, text);

function toggle(id: string, label: string, checked: boolean, change: (value: boolean) => unknown, note?: string) {
  return h("div", { class: "field" },
    h("label", { class: "check" }, h("input", { type: "checkbox", role: "switch", id, checked, onchange: (event: Event) => change((event.target as HTMLInputElement).checked) }), label),
    note && hint(note));
}

function number(id: string, label: string, value: number | null, min: number, max: number, change: (value: number | null) => unknown, note?: string) {
  const optional = value === null || id.endsWith("-optional");
  return h("div", { class: "field" }, h("label", { for: id }, label),
    h("input", { type: "number", id, min, max, value: value ?? "", placeholder: optional && "Automatic", onchange: (event: Event) => {
      const field = event.target as HTMLInputElement;
      if (field.value === "" && optional) return change(null);
      if (field.value === "" || !field.checkValidity()) {
        say(`Enter a whole number from ${min} to ${max}.`, true);
        field.value = String(value ?? "");
        return;
      }
      change(field.valueAsNumber);
    } }), note && hint(note));
}

function choice(id: string, label: string, value: string, options: [string, string][], change: (value: string) => unknown, note?: string) {
  return h("div", { class: "field" }, h("label", { for: id }, label),
    h("select", { id, value, onchange: (event: Event) => change((event.target as HTMLSelectElement).value) }, ...options.map(([key, text]) => h("option", { value: key }, text))),
    note && hint(note));
}

// ----- Sections -----

function overview() {
  const { session, settings, gate } = state;
  const current = state.tasks.filter(({ active, done }) => active && !done);
  const length = h("input", { type: "number", id: "length", min: 1, max: 1440, value: settings.defaultSessionMinutes, "data-draft": true, "aria-label": "Minutes" }) as HTMLInputElement;
  return [
    session
      ? card("Focus session",
        h("p", { class: "big" }, `${duration((session.endsAt ?? 0) - Date.now())} left`),
        hint(`Started at ${clock(session.startedAt)}, ends at ${clock(session.endsAt ?? 0)}.${session.scheduleId ? " Started by a schedule." : ""}`),
        h("div", { class: "row" },
          !session.scheduleId && button("extend", "Extend by 15 minutes", () => act("extendSession", { minutes: 15 })),
          button("stop", "End session", () => act("stopSession"))))
      : gate ? card("Focus session",
        h("p", { class: "big" }, gate.state === "checking" ? "Checking your task" : gate.state === "needsTask" ? "Waiting for your task" : "Waiting for a clearer task"),
        hint("Enter or change the task in the main window."),
        h("div", { class: "row" }, button("stop", gate.scheduleId ? "Skip this session" : "Cancel", () => act("stopSession"))))
      : card("Focus session", hint("A session needs a task. Strict blocking and checks work while it runs."),
        h("div", { class: "row" }, length, h("span", {}, "minutes"),
          button("start", "Start", () => { if (length.checkValidity()) act("startSession", { minutes: length.valueAsNumber }); else say("Enter 1 to 1440 minutes.", true); }, true))),
    card("Status",
      h("p", { class: "chip", "data-tone": aiStatus(state).tone }, aiStatus(state).text),
      state.ai.message && hint(state.ai.message),
      h("p", { class: "chip", "data-tone": browserStatus(state).tone }, browserStatus(state).text),
      state.session && !state.browserConnections && hint("Websites are not covered while no browser is connected. This is normal while it is closed."),
      hint(`${state.tasks.filter(({ active, done }) => active && !done).length} active tasks. Add tasks in the main window.`)),
    card("Temporarily allowed",
      state.overrides.length === 0 && hint("Pages and applications appear here when you explained why they are relevant."),
      h("ul", { class: "list" }, ...state.overrides.map(({ id, host, createdAt, expiresAt, provisional }) => h("li", {},
        h("span", {}, `${host}, until ${clock(expiresAt)}${provisional ? " (not checked by AI)" : ""}`),
        h("span", { class: "row" },
          ...(provisional ? [] : current.filter((task) => !task.exceptions.some((kept) => kept.host === host && kept.createdAt >= createdAt))
            .map((task) => button(`keep-${id}-${task.id}`, current.length > 1 ? `Keep for “${task.title}”` : "Keep for this task", () => act("keepOverride", { id, task: task.id }, "Kept for this task.")))),
          button(`override-${id}`, "Remove", () => act("removeOverride", { id }))))))),
    card("Defaults",
      number("default-minutes", "Session length in minutes", settings.defaultSessionMinutes, 1, 720, (value) => update({ defaultSessionMinutes: value })),
      startsAtSignIn !== null && toggle("autostart", "Start Eclipse when you sign in", startsAtSignIn, (value) => run(async () => { startsAtSignIn = await backend.autostart(value); }, "Saved."),
        `Needed for schedules. Eclipse starts in the ${onMac() ? "menu bar" : "notification area"}.`))
  ];
}

const time = (minute: number) => `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;
const minuteOf = (text: string) => { const [hours, minutes] = text.split(":").map(Number); return hours! * 60 + minutes!; };

function schedules() {
  const source = editing ?? { id: "", name: "", days: [0, 1, 2, 3, 4], startMinute: 540, endMinute: 720, enabled: true };
  const draft = { "data-draft": source.id };
  const name = h("input", { id: "schedule-name", maxlength: 60, required: true, value: source.name, ...draft }) as HTMLInputElement;
  const start = h("input", { type: "time", id: "schedule-start", required: true, value: time(source.startMinute), ...draft }) as HTMLInputElement;
  const end = h("input", { type: "time", id: "schedule-end", required: true, value: time(source.endMinute), ...draft }) as HTMLInputElement;
  for (const field of [start, end]) field.defaultValue = field.value;
  const days = DAYS.map((_, day) => h("input", { type: "checkbox", id: `day-${day}`, checked: source.days.includes(day), ...draft }) as HTMLInputElement);
  const form = h("form", { id: "schedule-form", onsubmit: async (event: Event) => {
    event.preventDefault();
    const schedule = { id: source.id, name: name.value, days: days.flatMap((box, day) => (box.checked ? [day] : [])), startMinute: minuteOf(start.value), endMinute: minuteOf(end.value), enabled: source.enabled };
    const previous = editing;
    editing = null;
    if (await act("saveSchedule", { schedule }, "Schedule saved.")) clearDrafts(document.getElementById("schedule-form")!); else editing = previous;
  } },
    h("div", { class: "field" }, h("label", { for: "schedule-name" }, "Name"), name),
    h("fieldset", {}, h("legend", {}, "Days"), h("div", { class: "row" }, ...days.map((box, day) => h("label", { class: "check" }, box, DAYS[day]!)))),
    h("div", { class: "row" }, h("label", { for: "schedule-start" }, "From"), start, h("label", { for: "schedule-end" }, "to"), end),
    hint("An end before the start means the next day."),
    h("div", { class: "row" }, h("button", { type: "submit", class: "primary", id: "schedule-save" }, editing ? "Save changes" : "Add schedule"),
      editing && button("schedule-cancel", "Cancel", () => { editing = null; void refresh(true); })));
  return [
    card("Schedules", state.schedules.length === 0 && hint("Start sessions at fixed times. If no task is declared then, Eclipse asks for one, and ordinary websites and applications wait. You can always skip a session."),
      h("ul", { class: "list" }, ...state.schedules.map((schedule) => h("li", {},
        h("label", { class: "check" }, h("input", { type: "checkbox", id: `enabled-${schedule.id}`, checked: schedule.enabled, onchange: () => act("saveSchedule", { schedule: { ...schedule, enabled: !schedule.enabled } }) }),
          h("span", {}, h("strong", {}, schedule.name), ` ${schedule.days.map((day) => DAYS[day]).join(", ")}, ${time(schedule.startMinute)} to ${time(schedule.endMinute)}`)),
        h("span", { class: "row" },
          button(`edit-${schedule.id}`, "Edit", async () => { editing = schedule; await refresh(true); document.getElementById("schedule-name")?.focus(); }),
          button(`delete-${schedule.id}`, "Delete", () => { if (editing?.id === schedule.id) editing = null; return act("removeSchedule", { id: schedule.id }); })))))),
    card(editing ? "Edit schedule" : "New schedule", form)
  ];
}

function siteList(list: SiteList, title: string, text: string, entries: string[], extra?: Node, placeholder = "example.com or example.com/section") {
  const input = h("input", { id: `add-${list}`, placeholder, "aria-label": `Add to ${title}`, spellcheck: "false", autocomplete: "off", "data-draft": true }) as HTMLInputElement;
  return card(title, hint(text), extra,
    h("form", { class: "row", onsubmit: async (event: Event) => {
      event.preventDefault();
      const pattern = input.value;
      if (!pattern.trim()) return;
      if (await act("addSite", { list, pattern }, "Added.")) { (document.getElementById(input.id) as HTMLInputElement).value = ""; }
    } }, input, h("button", { type: "submit", id: `submit-${list}` }, "Add")),
    h("ul", { class: "list" }, ...entries.map((pattern) => h("li", {}, h("span", {}, pattern),
      h("button", { type: "button", id: `remove-${list}-${pattern}`, "aria-label": `Remove ${pattern}`, onclick: () => act("removeSite", { list, pattern }) }, "Remove")))));
}

function websites() {
  const { settings } = state;
  return [
    siteList("strict", "Blocklist", "Always blocked during sessions, without AI and without exceptions. Includes subdomains.", settings.strictList,
      toggle("strict-always", "Also block outside sessions", settings.strictOutsideSessions, (value) => update({ strictOutsideSessions: value }), "Works while Eclipse is running.")),
    siteList("whitelist", "Whitelist", "Never checked and never blocked by AI. The blocklist is stronger.", settings.whitelist)
  ];
}

const onMac = () => state.platform === "macos";
const appExample = () => (onMac() ? "Chess" : "game.exe");

function applications() {
  const { settings } = state;
  if (!state.desktopSupported) return [card("Applications", hint("Eclipse can see applications on Windows and macOS only."))];
  return [
    card("Permission",
      toggle("applications", "Eclipse may see which application you use", settings.applicationMonitoring, (value) => update({ applicationMonitoring: value }), "Used during sessions and for daily limits. Eclipse sees the name of the program in front. It never reads its content, your keys or your screen. This is separate from page checks."),
      toggle("titles", "Also read window titles during sessions", settings.windowTitles, (value) => update({ windowTitles: value }), "Titles show what you do in a program, so AI can judge better. They can contain names of files or people. They are used on this computer only and are not saved. Without titles, AI sees only the name."),
      settings.windowTitles && !state.titleAccess && h("div", {}, h("p", { class: "chip", "data-tone": "wait" }, "macOS does not allow this yet"),
        hint("Allow Project Eclipse in System Settings under Privacy & Security, Accessibility. Eclipse uses it only for the title of the window in front and to minimize that window. Without it, titles are not read and the whole application is hidden instead."),
        hint("If Eclipse is already allowed there, for example after an update, remove it from the list with “−” and allow it again."),
        h("div", { class: "row" }, button("title-access", "Ask for permission", () => run(() => backend.askForTitleAccess())),
          button("permission-page", "Open System Settings", () => run(() => backend.openPlace("permissionPage")))))),
    siteList("blockedApps", "Blocked applications", `Always minimized during sessions${settings.strictOutsideSessions ? " and, like your website blocklist, outside of them" : ""}, without AI. Eclipse never closes a program.`, settings.strictApps, undefined, appExample()),
    siteList("allowedApps", "Allowed applications", "Never checked and never minimized by AI.", settings.allowedApps, undefined, appExample())
  ];
}

const used = (seconds: number) => `${Math.floor(seconds / 60)} min`;

function limits() {
  const kind = h("select", { id: "limit-kind", "aria-label": "Kind", "data-draft": true }, h("option", { value: "website" }, "Website"), h("option", { value: "application" }, "Application")) as HTMLSelectElement;
  const target = h("input", { id: "limit-target", required: true, placeholder: `example.com or ${appExample()}`, "aria-label": "Website or application", spellcheck: "false", autocomplete: "off", "data-draft": true }) as HTMLInputElement;
  const minutes = h("input", { type: "number", id: "limit-minutes", required: true, min: 1, max: 1440, value: 30, "aria-label": "Minutes a day", "data-draft": true }) as HTMLInputElement;
  minutes.defaultValue = "30";
  const save = (limit: backend.UsageLimit, values: Partial<backend.UsageLimit>) => {
    const { id, kind, target, minutesPerDay, enabled } = { ...limit, ...values };
    return act("saveLimit", { limit: { id, kind, target, minutesPerDay, enabled } }, "Saved.");
  };
  return [
    card("Daily limits",
      hint("Limits work all day, with or without a session, and never use AI. Only time in the foreground counts. The count starts again at midnight. During a session a used-up limit is stronger than the whitelist."),
      h("ul", { class: "list" }, ...state.limits.map((limit) => h("li", {},
        h("div", {},
          h("label", { class: "check" }, h("input", { type: "checkbox", id: `limit-on-${limit.id}`, checked: limit.enabled, onchange: () => save(limit, { enabled: !limit.enabled }) }), h("strong", {}, limit.target)),
          hint(`${used(limit.usedSeconds)} of ${limit.minutesPerDay} min used today${limit.usedUp ? ". Blocked until midnight." : "."}`),
          limit.problem && h("p", { class: "chip", "data-tone": "wait" }, limit.problem)),
        h("span", { class: "row" },
          h("input", { type: "number", id: `limit-minutes-${limit.id}`, min: 1, max: 1440, value: limit.minutesPerDay, "aria-label": `Minutes a day for ${limit.target}`, onchange: (event: Event) => {
            const field = event.target as HTMLInputElement;
            if (field.value && field.checkValidity()) return save(limit, { minutesPerDay: field.valueAsNumber });
            say("Enter 1 to 1440 minutes.", true);
            field.value = String(limit.minutesPerDay);
          } }),
          h("button", { type: "button", id: `limit-remove-${limit.id}`, "aria-label": `Remove limit for ${limit.target}`, onclick: () => act("removeLimit", { id: limit.id }) }, "Remove")))))),
    card("New limit", h("form", { id: "limit-form", onsubmit: async (event: Event) => {
      event.preventDefault();
      const limit = { id: "", kind: kind.value, target: target.value, minutesPerDay: minutes.valueAsNumber, enabled: true };
      if (await act("saveLimit", { limit }, "Limit saved.")) clearDrafts(document.getElementById("limit-form")!);
    } }, h("div", { class: "row" }, kind, target, minutes, h("span", {}, "minutes a day")),
      h("div", { class: "row" }, h("button", { type: "submit", class: "primary", id: "limit-save" }, "Add limit"))))
  ];
}

function privacy() {
  const { settings } = state;
  return [
    card("Page checks",
      toggle("consent", "Eclipse may read pages during sessions", settings.pageReadingConsent, (value) => update({ pageReadingConsent: value }), "Reads the address, title, description, headings and a short text sample. Everything stays on this computer. Page text is not saved. This includes Incognito windows if Chrome allows Eclipse there; nothing about their pages is saved, not even a decision."),
      number("excerpt", "Text sample in characters", settings.excerptChars, 0, 4000, (value) => update({ excerptChars: value }), "0 uses only the title, description and headings.")),
    siteList("privacy", "Private websites", "Never read. They stay open unless they are on your blocklist.", settings.privacyList,
      toggle("builtin", "Also protect known banking, health, mail and login sites", settings.builtinPrivacy, (value) => update({ builtinPrivacy: value }), "Includes private network addresses. The list cannot be complete, so add your own sites.")),
    card("Stored data",
      hint("Tasks, lists, schedules, limits with today's time, and settings are saved on this computer. Past decisions are saved as anonymous codes without addresses or text."),
      h("p", {}, `${state.cachedDecisions} saved decisions`),
      h("div", { class: "row" }, button("clear-cache", "Delete saved decisions", () => act("clearCache", {}, "Deleted.")), button("data-folder", "Open data folder", () => run(() => backend.openPlace("dataFolder")))))
  ];
}

const FITS = {
  gpu: "Runs on your GPU", shared: "Runs on your GPU and CPU together", cpu: "Runs on your CPU, slowly", no: "Needs more memory than this computer has"
};
const gigabytes = (bytes: number) => `${(bytes / 1e9).toFixed(1)} GB`;

function progress(download: backend.Download) {
  const { phase, received, total, message } = download;
  const done = total ? `${gigabytes(received)} of ${gigabytes(total)}` : "";
  const text = { preparing: "Preparing", downloading: "Downloading", waiting: "Trying again soon", verifying: "Checking the file", failed: "Not finished" }[phase];
  return h("div", { role: "status" }, h("p", { class: "chip", "data-tone": phase === "failed" ? "bad" : "wait" }, [text, done].filter(Boolean).join(": ")),
    total > 0 && h("progress", { max: total, value: received, "aria-label": "Downloaded" }), message && hint(message));
}

let hardwareAsked = false;

function modelList() {
  const { models, download } = state;
  if (!hardwareAsked && models.some((model) => model.fit === null)) {
    hardwareAsked = true;
    void act("checkHardware");
  }
  const running = download !== null && download.phase !== "failed";
  const entry = (model: backend.CatalogModel) => {
    const own = download?.key === model.key ? download : null;
    const label = model.recommended ? "Recommended" : model.alternative ? "The best one for this computer" : null;
    return h("li", {}, h("div", {},
      h("p", {}, h("strong", {}, model.name), ` ${model.quantization}, about ${gigabytes(model.megabytes * 1e6)}, ${model.license} `, label && h("span", { class: "chip", "data-tone": "good" }, label)),
      hint(`${model.correct} of ${model.decisions} decisions were right in ${model.testedInEclipse ? "a test with Eclipse" : "an earlier test outside Eclipse"}. ${model.caution ? `${model.caution} ` : ""}${model.fit ? `${FITS[model.fit]}.` : "Checking your hardware…"}`),
      own && progress(own)),
      h("span", { class: "row" },
        own && running ? button(`stop-${model.key}`, "Stop", () => act("stopDownload"))
          : model.selected ? h("span", { class: "chip", "data-tone": "good" }, "In use")
          : model.installed ? button(`use-${model.key}`, "Use", () => act("useModel", { key: model.key }), true)
          : button(`download-${model.key}`, model.partialBytes ? "Continue" : model.fit === "no" ? "Download anyway" : "Download", () => act("downloadModel", { key: model.key }), model.recommended && model.fit !== "no", running),
        !(own && running) && !model.selected && (model.installed || model.partialBytes > 0) && button(`delete-${model.key}`, "Delete", () => act("deleteModel", { key: model.key }, "Deleted."))));
  };
  return card("Download a model",
    hint("Eclipse downloads a model only when you choose it here, from Hugging Face, and checks that the file is complete. This is the only time Eclipse uses the internet. Hugging Face sees your internet address, but nothing about you, your tasks or your pages. Afterwards everything works offline."),
    hint("Smaller models need less memory and make more mistakes. Most numbers come from tests of the same models with another program (Ollama). Not every file was tried with this version of Eclipse."),
    h("ul", { class: "list" }, ...models.map(entry)));
}

function ai() {
  const { settings: { model, resources, ...settings }, ai: status, memory } = state;
  const setModel = (values: object) => update({ model: values });
  const setResources = (values: object) => update({ resources: values });
  const gib = (mib: number) => `${(mib / 1024).toFixed(1)} GB`;
  const { tone, text } = aiStatus(state);
  return [
    card("AI model",
      h("p", { class: "chip", "data-tone": tone }, text), status.message && hint(status.message), status.backend && hint(`Runs on: ${status.backend}`),
      status.model ? h("p", {}, h("strong", {}, status.model.name), ` (${status.model.architecture}, ${gib(status.model.sizeMib)})`)
        : hint("Eclipse does not include a model. Download one below, or choose a GGUF file that you already have."),
      model.modelPath && hint(model.modelPath),
      h("div", { class: "row" }, button("choose-model", model.modelPath ? "Choose another model" : "Choose GGUF file", () => run(() => backend.chooseFile("model")), !model.modelPath),
        button("model-page", "Find models online", () => run(() => backend.openPlace("modelPage"))),
        model.modelPath && button("clear-model", "Remove", () => act("clearModel")),
        (["failed", "suspended"].includes(status.phase) || (status.phase === "ready" && status.message)) && button("retry", "Try again", () => act("retryAi"))),
      toggle("ai-enabled", "Check pages with AI", settings.aiEnabled, (value) => update({ aiEnabled: value }), "When off, only your blocklist works.")),
    modelList(),
    card("Decisions",
      toggle("neutral", "Also block pages without a clear connection to your tasks", settings.blockNeutral, (value) => update({ blockNeutral: value }), "Stricter. Otherwise only clearly unrelated pages are blocked."),
      choice("display", "While something is checked", settings.assessingDisplay, [["indicator", "Show a small notice"], ["overlay", "Cover the page"], ["none", "Show nothing"]], (value) => update({ assessingDisplay: value })),
      number("timeout", "Longest check in seconds", settings.assessmentTimeoutSeconds, 3, 120, (value) => update({ assessmentTimeoutSeconds: value }), "After this time the page stays open."),
      number("cache", "Reuse decisions within a session for hours", settings.cacheHours, 0, 168, (value) => update({ cacheHours: value })),
      number("override", "Allow explained pages for minutes", settings.overrideMinutes, 5, 480, (value) => update({ overrideMinutes: value }))),
    card("Hardware",
      hint(`Available system RAM: ${gib(memory.ramAvailableMib)} of ${gib(memory.ramTotalMib)}.${memory.pressure ? ` Memory pressure reported by macOS: ${memory.pressure}.` : ""}${memory.vramFreeMib === null ? "" : ` Free dedicated GPU memory: ${gib(memory.vramFreeMib)} of ${gib(memory.vramTotalMib ?? 0)}.`}`),
      ...state.gpus.map((gpu) => hint(`GPU: ${gpu}.`)),
      status.runtime && hint(`Expected: ${status.runtime.estimate}.${state.runtimeMemory ? ` Measured: llama.cpp uses ${gib(state.runtimeMemory.currentMib)} of system RAM, ${gib(state.runtimeMemory.peakMib)} at most.` : ""}`),
      choice("backend", "Run the model on", model.backend, [["auto", "Automatic"], ["gpu", "GPU only"], ["cpu", "CPU only"]], (value) => setModel({ backend: value }), `Automatic prefers the GPU and uses the CPU if that is not possible. With “GPU only”, Eclipse shows an error instead. Both share the work with the CPU if the model does not fit into ${onMac() ? "the memory that the GPU may use" : "GPU memory"}.`),
      h("details", { id: "advanced" }, h("summary", {}, "Advanced"),
        number("layers-optional", "GPU layers", model.gpuLayers, 0, 999, (value) => setModel({ gpuLayers: value })),
        number("threads-optional", "CPU threads", model.threads, 1, 128, (value) => setModel({ threads: value })),
        number("context", "Context size in tokens", model.contextTokens, 1024, 32768, (value) => setModel({ contextTokens: value })),
        number("load-timeout", "Longest model start in seconds", model.loadTimeoutSeconds, 10, 900, (value) => setModel({ loadTimeoutSeconds: value })),
        number("ram-floor", "Pause AI below this much free RAM (MB)", resources.ramFloorMib, 256, 65536, (value) => setResources({ ramFloorMib: value }), onMac() ? "Used only while macOS itself reports that memory is short." : "Not used while a dedicated GPU holds the whole model."),
        // The GPU of a Mac uses the same memory.
        !onMac() && number("vram-floor", "Pause AI below this much free GPU memory (MB)", resources.vramFloorMib, 0, 65536, (value) => setResources({ vramFloorMib: value })),
        number("cooldown", "Wait before resuming in seconds", resources.cooldownSeconds, 10, 3600, (value) => setResources({ cooldownSeconds: value })),
        number("unload", "Unload the model after a session in seconds", resources.releaseDelaySeconds, 0, 3600, (value) => setResources({ releaseDelaySeconds: value })),
        status.runtime && hint(`llama.cpp reports: ${status.runtime.reported}`),
        h("p", {}, `llama.cpp: ${model.runtimePath ?? `included version ${state.runtimeRelease}`}`),
        h("div", { class: "row" }, button("choose-runtime", "Use another llama-server", () => run(() => backend.chooseFile("runtime"))),
          model.runtimePath && button("clear-runtime", "Use the included version", () => act("clearRuntime")))))
  ];
}

function browserState(browser: backend.Browser): [string, string] {
  const { state: connection, privateAccess, privateName } = browser;
  if (connection === "unsupported") return ["off", "Not covered: Eclipse has no extension for this browser"];
  if (connection === "disconnected") return ["off", "Not connected, or closed"];
  if (connection === "silent") return ["bad", "The extension does not answer"];
  return privateAccess === false ? ["wait", `Connected, ${privateName} windows not covered`] : ["good", "Connected"];
}

function browserCard(browser: backend.Browser) {
  const { id, name, firefox, extensionsPage, privateName, state: connection, privateAccess, setupSeconds } = browser;
  const [tone, text] = browserState(browser);
  if (connection === "unsupported") {
    return card(name, h("p", { class: "chip", "data-tone": tone }, text),
      hint("Eclipse cannot check, block or count websites there. If you do not want to use it during sessions, add it under Applications to the blocked applications."));
  }
  const setUp = (place: "extensionFolder" | "firefoxFolder") => run(async () => { await backend.dispatch("setUpBrowser", { id }); await backend.openPlace(place); }, `${name} stays usable for 5 minutes.`);
  const steps = firefox
    ? ["Choose “Set up”. A folder opens.", `Open Firefox and enter ${extensionsPage} in the address bar.`, "Choose “Load Temporary Add-on” and select the file manifest.json in that folder.",
      "Choose the Eclipse icon and allow it on all websites. For private windows, also allow it under Add-ons, Project Eclipse, “Run in Private Windows”.", "Reload pages that were already open."]
    : [onMac() ? "Choose “Set up”. Finder shows the folder “chrome-extension”." : "Choose “Set up”. A folder opens.", `Open ${name} and enter ${extensionsPage} in the address bar.`, "Turn on Developer mode.",
      onMac() ? "Drag the folder “chrome-extension” from Finder onto that page." : "Choose “Load unpacked” and select that folder.", "Reload pages that were already open."];
  return card(name, h("p", { class: "chip", "data-tone": tone }, text),
    connection !== "connected" && h("details", { id: `steps-${id}`, open: setupSeconds !== null }, h("summary", {}, "Set up the extension"),
      h("ol", {}, ...steps.map((step) => h("li", {}, step))),
      firefox && hint("Firefox removes a temporary add-on when it is closed. A permanent one has to be signed by Mozilla, which this version is not."),
      setupSeconds !== null && hint(`${name} is not minimized for ${duration(setupSeconds * 1000)}.`),
      h("div", { class: "row" }, button(`set-up-${id}`, "Set up", () => setUp(firefox ? "firefoxFolder" : "extensionFolder"), true))),
    connection === "connected" && (privateAccess === null ? null
      : privateAccess ? hint(`${privateName} windows are covered like others. Nothing about their pages is saved.`)
      : h("div", {}, hint(`Nothing is checked, blocked or counted in ${privateName} windows. Only you can allow this:`),
        h("ol", {}, h("li", {}, `Open ${name} and enter ${firefox ? "about:addons" : extensionsPage} in the address bar.`), h("li", {}, firefox ? "Choose Project Eclipse." : "Choose “Details” for Project Eclipse."),
          h("li", {}, firefox ? "Allow “Run in Private Windows”." : "Turn on the switch that allows the extension in private windows (“Allow in Incognito”)."), h("li", {}, "Reload pages that were already open.")))));
}

function browser() {
  const id = h("input", { id: "extension-id", maxlength: 32, spellcheck: "false", "aria-label": "Extension ID", "data-draft": true }) as HTMLInputElement;
  const watched = state.desktopSupported && state.settings.applicationMonitoring;
  return [
    card("Browsers",
      hint(watched ? "During a session, Eclipse minimizes a browser whose extension is missing for more than 20 seconds. It never closes one. To use a browser anyway, set up its extension or add it to the allowed applications."
        : "A browser without the extension is not covered. Eclipse can keep it minimized during sessions if you allow it to see the application in use, under Applications."),
      state.browsers.length === 0 && hint("No browser was found yet."),
      h("div", { class: "row" }, button("repair", "Repair connections", () => run(backend.repairConnection, "Browsers will connect within a minute."))),
      hint(`Outside Firefox, the extension must have the ID ${state.extensionId}.`)),
    ...state.browsers.map(browserCard),
    h("details", { id: "other-ids", class: "card" }, h("summary", {}, "Other extension IDs"),
      hint("Only for development copies with another ID. Every extension you add here can read your policy and ask for page checks."),
      h("form", { class: "row", onsubmit: async (event: Event) => { event.preventDefault(); if (await act("addExtensionId", { id: id.value }, "Added.")) (document.getElementById(id.id) as HTMLInputElement).value = ""; } }, id, h("button", { type: "submit" }, "Add")),
      h("ul", { class: "list" }, ...state.settings.extraExtensionIds.map((entry) => h("li", {}, h("span", {}, entry), button(`remove-id-${entry}`, "Remove", () => act("removeExtensionId", { id: entry })))))),
    card("About", h("p", {}, `Project Eclipse ${state.version}`), hint("Blocking works in browsers with the extension, and only while you want it: you can end a session, quit Eclipse or remove the extension at any time."),
      h("div", { class: "row" }, button("help", "Help", () => run(() => backend.openPlace("helpPage"))), button("quit", "Quit Eclipse", backend.quit)))
  ];
}

const day = (time: number) => new Date(time).toLocaleDateString([], { dateStyle: "medium" });

function history() {
  const used = (task: backend.Task) => task.lastUsed ?? task.createdAt;
  const tasks = [...state.tasks].sort((a, b) => used(b) - used(a));
  return [
    card("Your tasks",
      hint("Eclipse suggests these while you type a task. Only the tasks themselves are saved, on this computer, not the pages or programs you used. A task is checked again when a session needs it."),
      tasks.length === 0 && hint("Tasks that you enter appear here."),
      tasks.some((task) => task.done) && h("div", { class: "row" }, button("remove-finished", "Remove finished tasks", () => act("removeFinishedTasks", {}, "Removed.")))),
    ...tasks.map((task) => card(task.title,
      hint([task.done ? "Finished" : task.active ? "Current" : "Paused", task.sessions === 1 ? "1 session" : `${task.sessions} sessions`, task.lastUsed ? `last on ${day(task.lastUsed)}` : null].filter(Boolean).join(", ")),
      h("div", { class: "field" }, h("label", { for: `summary-${task.id}` }, "Summary for yourself"),
        h("input", { id: `summary-${task.id}`, maxlength: 300, value: task.summary, placeholder: "Optional. AI does not see it.", onchange: (event: Event) => act("updateTask", { id: task.id, summary: (event.target as HTMLInputElement).value }, "Saved.") })),
      task.exceptions.length > 0 && h("div", {}, hint("Always allowed while you work on this task:"),
        h("ul", { class: "list" }, ...task.exceptions.map(({ id, host, createdAt }) => h("li", {}, h("span", {}, `${host}, since ${day(createdAt)}`),
          button(`exception-${id}`, "Remove", () => act("removeException", { id }, "Removed.")))))),
      h("div", { class: "row" }, button(`forget-${task.id}`, "Remove this task", () => act("removeTask", { id: task.id }, "Removed.")))))
  ];
}

const sections: [string, string, () => (Node | string)[]][] = [
  ["session", "Focus session", overview], ["tasks", "Tasks", history], ["schedules", "Schedules", schedules], ["websites", "Websites", websites],
  ["applications", "Applications", applications], ["limits", "Limits", limits],
  ["ai", "AI", ai], ["privacy", "Privacy", privacy], ["browser", "Browsers and help", browser]
];
let section = "session";

function render(force = false) {
  // Memory and time change constantly. They alone do not rebuild the page.
  const { now: _now, memory: _memory, ...relevant } = state;
  const key = section + JSON.stringify(relevant);
  if (!force && key === shown) return;
  const moved = !shown.startsWith(section);
  shown = key;
  rerender(nav, h("div", { class: "brand" }, h("img", { src: "/icon.svg", alt: "", width: 28, height: 28 }), "Project Eclipse"),
    ...sections.map(([id, title]) => h("button", { type: "button", id: `nav-${id}`, "aria-current": id === section && "page", onclick: () => { section = id; render(); } }, title)));
  const [, title, build] = sections.find(([id]) => id === section)!;
  rerender(main, state.notice && h("p", { class: "notice" }, state.notice, " ", button("dismiss", "Dismiss", () => act("dismissNotice"))), h("h1", {}, title), ...build());
  if (moved) main.scrollTop = 0;
}

let asked = 0;
let answered = 0;

async function refresh(force = false) {
  const own = ++asked;
  const snapshot = await backend.snapshot();
  // Answers can arrive in another order. An older one never replaces a newer one.
  if (own < answered) return;
  answered = own;
  state = snapshot;
  render(force);
}

app.classList.add("wide");
app.replaceChildren(nav, main, message);
void backend.onChange(() => { void refresh(); });
setInterval(() => { if ((section === "session" && state?.session) || (section === "limits" && state?.limits.length)) void refresh(true); }, 15000);
backend.autostart().then((value) => { startsAtSignIn = value; return refresh(true); }).catch(() => refresh(true));
