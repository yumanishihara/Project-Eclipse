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
let startsWithWindows: boolean | null = null;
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
const button = (id: string, text: string, onclick: () => unknown, primary = false) => h("button", { type: "button", id, class: primary && "primary", onclick }, text);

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
  const { session, settings } = state;
  const length = h("input", { type: "number", id: "length", min: 1, max: 1440, value: settings.defaultSessionMinutes, "data-draft": true, "aria-label": "Minutes" }) as HTMLInputElement;
  return [
    session
      ? card("Focus session",
        h("p", { class: "big" }, session.endsAt === null ? "Active, no end time" : `${duration(session.endsAt - Date.now())} left`),
        hint(`Started at ${clock(session.startedAt)}${session.endsAt ? `, ends at ${clock(session.endsAt)}` : ""}.${session.scheduleId ? " Started by a schedule." : ""}`),
        h("div", { class: "row" },
          session.endsAt !== null && !session.scheduleId && button("extend", "Extend by 15 minutes", () => act("extendSession", { minutes: 15 })),
          button("stop", "End session", () => act("stopSession"))))
      : card("Focus session", hint("Strict blocking and page checks work during a session."),
        h("div", { class: "row" }, length, h("span", {}, "minutes"),
          button("start", "Start", () => { if (length.checkValidity()) act("startSession", { minutes: length.valueAsNumber }); else say("Enter 1 to 1440 minutes.", true); }, true),
          button("start-open", "Start without end", () => act("startSession", { minutes: null })))),
    card("Status",
      h("p", { class: "chip", "data-tone": aiStatus(state).tone }, aiStatus(state).text),
      state.ai.message && hint(state.ai.message),
      h("p", { class: "chip", "data-tone": browserStatus(state).tone }, browserStatus(state).text),
      hint(`${state.tasks.filter(({ active, done }) => active && !done).length} active tasks. Add tasks in the main window.`)),
    card("Temporarily allowed pages",
      state.overrides.length === 0 && hint("Pages appear here when you explained why they are relevant."),
      h("ul", { class: "list" }, ...state.overrides.map(({ id, host, expiresAt, provisional }) => h("li", {},
        h("span", {}, `${host}, one page until ${clock(expiresAt)}${provisional ? " (not checked by AI)" : ""}`),
        button(`override-${id}`, "Remove", () => act("removeOverride", { id })))))),
    card("Defaults",
      number("default-minutes", "Session length in minutes", settings.defaultSessionMinutes, 1, 720, (value) => update({ defaultSessionMinutes: value })),
      startsWithWindows !== null && toggle("autostart", "Start Eclipse when you sign in", startsWithWindows, (value) => run(async () => { startsWithWindows = await backend.autostart(value); }, "Saved."),
        "Needed for schedules. Eclipse starts in the notification area."))
  ];
}

const time = (minute: number) => `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;
const minuteOf = (text: string) => { const [hours, minutes] = text.split(":").map(Number); return hours! * 60 + minutes!; };

function schedules() {
  const source = editing ?? { id: "", name: "", days: [0, 1, 2, 3, 4], startMinute: 540, endMinute: 720, enabled: true };
  const draft = editing ? {} : { "data-draft": true };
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
    card("Schedules", state.schedules.length === 0 && hint("Start sessions automatically at fixed times."),
      h("ul", { class: "list" }, ...state.schedules.map((schedule) => h("li", {},
        h("label", { class: "check" }, h("input", { type: "checkbox", id: `enabled-${schedule.id}`, checked: schedule.enabled, onchange: () => act("saveSchedule", { schedule: { ...schedule, enabled: !schedule.enabled } }) }),
          h("span", {}, h("strong", {}, schedule.name), ` ${schedule.days.map((day) => DAYS[day]).join(", ")}, ${time(schedule.startMinute)} to ${time(schedule.endMinute)}`)),
        h("span", { class: "row" },
          button(`edit-${schedule.id}`, "Edit", async () => { editing = schedule; await refresh(true); document.getElementById("schedule-name")?.focus(); }),
          button(`delete-${schedule.id}`, "Delete", () => { if (editing?.id === schedule.id) editing = null; return act("removeSchedule", { id: schedule.id }); })))))),
    card(editing ? "Edit schedule" : "New schedule", form)
  ];
}

function siteList(list: SiteList, title: string, text: string, entries: string[], extra?: Node) {
  const input = h("input", { id: `add-${list}`, placeholder: "example.com or example.com/section", "aria-label": `Add to ${title}`, spellcheck: "false", autocomplete: "off", "data-draft": true }) as HTMLInputElement;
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

function privacy() {
  const { settings } = state;
  return [
    card("Page checks",
      toggle("consent", "Eclipse may read pages during sessions", settings.pageReadingConsent, (value) => update({ pageReadingConsent: value }), "Reads the address, title, description, headings and a short text sample. Everything stays on this computer. Page text is not saved."),
      number("excerpt", "Text sample in characters", settings.excerptChars, 0, 4000, (value) => update({ excerptChars: value }), "0 uses only the title, description and headings.")),
    siteList("privacy", "Private websites", "Never read. They stay open unless they are on your blocklist.", settings.privacyList,
      toggle("builtin", "Also protect known banking, health, mail and login sites", settings.builtinPrivacy, (value) => update({ builtinPrivacy: value }), "Includes private network addresses. The list cannot be complete, so add your own sites.")),
    card("Stored data",
      hint("Tasks, lists, schedules and settings are saved on this computer. Past decisions are saved as anonymous codes without addresses or text."),
      h("p", {}, `${state.cachedDecisions} saved decisions`),
      h("div", { class: "row" }, button("clear-cache", "Delete saved decisions", () => act("clearCache", {}, "Deleted.")), button("data-folder", "Open data folder", () => run(() => backend.openPlace("dataFolder")))))
  ];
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
        : hint("Eclipse does not include a model. Recommended: Qwen3.5-4B as a Q4_K_M GGUF file, about 3 GB."),
      model.modelPath && hint(model.modelPath),
      h("div", { class: "row" }, button("choose-model", model.modelPath ? "Choose another model" : "Choose GGUF file", () => run(() => backend.chooseFile("model")), !model.modelPath),
        button("model-page", "Find models online", () => run(() => backend.openPlace("modelPage"))),
        model.modelPath && button("clear-model", "Remove", () => act("clearModel")),
        (["failed", "suspended"].includes(status.phase) || (status.phase === "ready" && status.message)) && button("retry", "Try again", () => act("retryAi"))),
      toggle("ai-enabled", "Check pages with AI", settings.aiEnabled, (value) => update({ aiEnabled: value }), "When off, only your blocklist works.")),
    card("Decisions",
      toggle("neutral", "Also block pages without a clear connection to your tasks", settings.blockNeutral, (value) => update({ blockNeutral: value }), "Stricter. Otherwise only clearly unrelated pages are blocked."),
      choice("display", "While a page is checked", settings.assessingDisplay, [["indicator", "Show a small notice"], ["overlay", "Cover the page"], ["none", "Show nothing"]], (value) => update({ assessingDisplay: value })),
      number("timeout", "Longest check in seconds", settings.assessmentTimeoutSeconds, 3, 120, (value) => update({ assessmentTimeoutSeconds: value }), "After this time the page stays open."),
      number("cache", "Reuse decisions within a session for hours", settings.cacheHours, 0, 168, (value) => update({ cacheHours: value })),
      number("override", "Allow explained pages for minutes", settings.overrideMinutes, 5, 480, (value) => update({ overrideMinutes: value }))),
    card("Hardware",
      hint(`Free system RAM: ${gib(memory.ramAvailableMib)} of ${gib(memory.ramTotalMib)}.${memory.vramFreeMib === null ? "" : ` Free dedicated GPU memory: ${gib(memory.vramFreeMib)} of ${gib(memory.vramTotalMib ?? 0)}.`}`),
      status.runtime && hint(`Expected: ${status.runtime.estimate}.${state.runtimeMemory ? ` Measured: llama.cpp uses ${gib(state.runtimeMemory.currentMib)} of system RAM, ${gib(state.runtimeMemory.peakMib)} at most.` : ""}`),
      choice("backend", "Run the model on", model.backend, [["auto", "Automatic"], ["gpu", "GPU only"], ["cpu", "CPU only"]], (value) => setModel({ backend: value }), "Automatic prefers the GPU and uses the CPU if that is not possible. With “GPU only”, Eclipse shows an error instead. Both share the work with the CPU if the model does not fit into GPU memory."),
      h("details", { id: "advanced" }, h("summary", {}, "Advanced"),
        number("layers-optional", "GPU layers", model.gpuLayers, 0, 999, (value) => setModel({ gpuLayers: value })),
        number("threads-optional", "CPU threads", model.threads, 1, 128, (value) => setModel({ threads: value })),
        number("context", "Context size in tokens", model.contextTokens, 1024, 32768, (value) => setModel({ contextTokens: value })),
        number("load-timeout", "Longest model start in seconds", model.loadTimeoutSeconds, 10, 900, (value) => setModel({ loadTimeoutSeconds: value })),
        number("ram-floor", "Pause AI below this much free RAM (MB)", resources.ramFloorMib, 256, 65536, (value) => setResources({ ramFloorMib: value })),
        number("vram-floor", "Pause AI below this much free GPU memory (MB)", resources.vramFloorMib, 0, 65536, (value) => setResources({ vramFloorMib: value })),
        number("cooldown", "Wait before resuming in seconds", resources.cooldownSeconds, 10, 3600, (value) => setResources({ cooldownSeconds: value })),
        number("unload", "Unload the model after a session in seconds", resources.releaseDelaySeconds, 0, 3600, (value) => setResources({ releaseDelaySeconds: value })),
        status.runtime && hint(`llama.cpp reports: ${status.runtime.reported}`),
        h("p", {}, `llama.cpp: ${model.runtimePath ?? `included version ${state.runtimeRelease}`}`),
        h("div", { class: "row" }, button("choose-runtime", "Use another llama-server", () => run(() => backend.chooseFile("runtime"))),
          model.runtimePath && button("clear-runtime", "Use the included version", () => act("clearRuntime")))))
  ];
}

function browser() {
  const { tone, text } = browserStatus(state);
  const id = h("input", { id: "extension-id", maxlength: 32, spellcheck: "false", "aria-label": "Extension ID", "data-draft": true }) as HTMLInputElement;
  return [
    card("Chrome", h("p", { class: "chip", "data-tone": tone }, text),
      h("ol", {},
        h("li", {}, "Open Chrome and enter chrome://extensions in the address bar."),
        h("li", {}, "Turn on Developer mode at the top right."),
        h("li", {}, "Choose “Load unpacked” and select the extension folder of Eclipse."),
        h("li", {}, "Reload pages that were already open.")),
      h("div", { class: "row" }, button("extension-folder", "Open extension folder", () => run(() => backend.openPlace("extensionFolder")), true),
        button("repair", "Repair connection", () => run(backend.repairConnection, "Chrome will connect within a minute."))),
      hint(`The extension must have the ID ${state.extensionId}.`)),
    h("details", { id: "other-ids", class: "card" }, h("summary", {}, "Other extension IDs"),
      hint("Only for development copies with another ID. Every extension you add here can read your policy and ask for page checks."),
      h("form", { class: "row", onsubmit: async (event: Event) => { event.preventDefault(); if (await act("addExtensionId", { id: id.value }, "Added.")) (document.getElementById(id.id) as HTMLInputElement).value = ""; } }, id, h("button", { type: "submit" }, "Add")),
      h("ul", { class: "list" }, ...state.settings.extraExtensionIds.map((entry) => h("li", {}, h("span", {}, entry), button(`remove-id-${entry}`, "Remove", () => act("removeExtensionId", { id: entry })))))),
    card("About", h("p", {}, `Project Eclipse ${state.version}`), hint("Blocking works in Chrome only, and only while you want it: you can end a session, quit Eclipse or remove the extension at any time."),
      h("div", { class: "row" }, button("help", "Help", () => run(() => backend.openPlace("helpPage"))), button("quit", "Quit Eclipse", backend.quit)))
  ];
}

const sections: [string, string, () => (Node | string)[]][] = [
  ["session", "Focus session", overview], ["schedules", "Schedules", schedules], ["websites", "Websites", websites],
  ["ai", "AI", ai], ["privacy", "Privacy", privacy], ["browser", "Browser and help", browser]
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

async function refresh(force = false) {
  state = await backend.snapshot();
  render(force);
}

app.classList.add("wide");
app.replaceChildren(nav, main, message);
void backend.onChange(() => { void refresh(); });
setInterval(() => { if (section === "session" && state?.session) void refresh(true); }, 15000);
backend.autostart().then((value) => { startsWithWindows = value; return refresh(true); }).catch(() => refresh(true));
