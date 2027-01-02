// The chevron above the taskbar and the chatbar that it opens: declare a task, explain why
// something blocked is needed, and see whether everything works.
import * as backend from "./backend";
import type { BlockedPage, Snapshot } from "./backend";
import { errorText, h } from "./dom";
import { icon, square } from "./icons";
import { countdown, currentTask, follow } from "./state";
import { aiStatus, browserStatus, overall, type Status } from "./status";
import { suggest } from "./suggest";

type Mode = "task" | "dispute";
const WIDTH = 720;
const ACCEPTED = 1000;
const REJECTED = 3000;
const NEWS = 6000;

let state: Snapshot;
let open = location.search === "?open";
let mode: Mode = "task";
let panel = false;
/** The entry for which the chatbar changed to "Dispute" by itself. */
let noticed = "";
const drafts: Record<Mode, string> = { task: "", dispute: "" };
let disputing: BlockedPage | null = null;
/** What the user can still do after a rejection, until they type. */
let rejection: { text: string; task: string | null } | null = null;
let result = false;
let hide = 0;
let closing = 0;
let verdicts: number | null = null;
let news: number | null = null;
let typed = 0;
let length = "";

const app = document.getElementById("app")!;
const above = h("div", { class: "above" });
const chevron = h("button", { type: "button", id: "chevron", "aria-label": "Open Eclipse", onclick: () => show(true) }, icon("up", 2.5));
const collapse = h("button", { type: "button", id: "collapse", "aria-label": "Close the chatbar", onclick: () => show(false) }, icon("down", 2.5));
const selector = h("select", { id: "mode", "aria-label": "Task or dispute", onchange: () => choose(selector.value as Mode) },
  h("option", { value: "task" }, "Task"), h("option", { value: "dispute" }, "Dispute")) as HTMLSelectElement;
const input = h("input", { id: "input", autocomplete: "off", spellcheck: "true" }) as HTMLInputElement;
const minutes = h("input", { id: "minutes", inputmode: "numeric", maxlength: 4, autocomplete: "off", "aria-label": "Duration in minutes" }) as HTMLInputElement;
const time = h("label", { class: "duration" }, minutes, "min");
const light = h("button", { type: "button", id: "light", onclick: () => { panel = !panel; draw(); } });
const send = h("button", { type: "submit", id: "send" });
const form = h("form", { class: "chatbar", onsubmit: (event: Event) => { event.preventDefault(); void (busy() ? cancel() : submit()); } },
  collapse,
  h("button", { type: "button", id: "gear", "aria-label": "Settings", onclick: () => backend.openSettings() }, icon("gear", 1.6)),
  selector, input, time, light, send);

/** The task that came with the schedule. The chatbar shows it instead of a field to type in. */
const assigned = () => (mode === "task" && state?.session?.assignedTask ? currentTask(state)?.title ?? null : null);
let fixed = false;
const typedText = () => (fixed ? "" : input.value);
const keepDraft = () => { if (!fixed) drafts[mode] = input.value; };
const busy = () => disputing !== null || Boolean(state?.checkingTask);
const target = () => state.blocked.filter(({ resolved }) => !resolved).sort((a, b) => b.blockedAt - a.blockedAt)[0];
/** A schedule decides about the time, and a running session already has one. */
const hasTime = () => mode === "task" && !state.session && !(state.gate?.scheduleId);

function show(next: boolean) {
  clearTimeout(closing);
  open = next || state.settings.alwaysShowChatbar || Boolean(state.gate?.covered);
  if (!open) panel = false;
  draw(open);
  if (open) input.focus();
}

function choose(next: Mode) {
  keepDraft();
  mode = next;
  fixed = false;
  input.value = drafts[mode];
  rejection = null;
  draw();
  input.focus();
}

function announce(message: backend.Message | null, milliseconds = 0) {
  clearTimeout(hide);
  result = message !== null && message.kind !== "loading";
  void backend.showMessage(message);
  if (milliseconds) hide = window.setTimeout(() => announce(null), milliseconds);
}

function accepted(text: string) {
  input.value = drafts[mode] = "";
  length = ""; // The next task begins with the usual time.
  rejection = null;
  announce({ kind: "accepted", text }, ACCEPTED);
  closing = window.setTimeout(() => { if (!typedText() && !busy() && !panel) show(false); }, ACCEPTED);
}

function rejected(text: string, task: string | null = null) {
  rejection = { text, task };
  announce({ kind: "rejected", text }, REJECTED);
}

async function attempt(action: () => Promise<unknown>) {
  try { await action(); } catch (error) { rejected(errorText(error)); }
  await refresh();
}
const act = (type: string, values = {}) => attempt(() => backend.dispatch(type, values));

async function submit() {
  const text = typedText().trim();
  if (!text) return;
  panel = false;
  if (mode === "dispute") return explain(text);
  const value = Number(minutes.value);
  if (hasTime() && !(Number.isInteger(value) && value >= 1 && value <= 1440)) {
    rejected("Enter 1 to 1440 minutes.");
    draw();
    return;
  }
  announce({ kind: "loading", text: "" });
  await act("declareTask", { title: text, minutes: hasTime() ? value : null });
  // Without a check, the answer is already there.
  if (!state.checkingTask && !result) announce(null);
}

async function explain(text: string) {
  const page = target();
  if (!page) return;
  disputing = page;
  announce({ kind: "loading", text: "" });
  draw();
  try {
    const answer = await backend.dispute(page.assessmentId, text);
    if (disputing !== page) return; // Cancelled meanwhile.
    disputing = null;
    if (answer.outcome === "rejected") rejected(answer.message);
    else accepted(answer.outcome === "provisional" ? answer.message : "");
  } catch (error) {
    if (disputing !== page) return;
    disputing = null;
    rejected(errorText(error));
  }
  await refresh();
}

async function cancel() {
  const type = disputing ? "cancelDispute" : "cancelTask";
  disputing = null;
  announce(null);
  await act(type);
}

// ----- Drawing -----

const chip = ({ tone, text, help, page }: Status) => h("div", { class: "status" },
  h("p", { class: "chip", "data-tone": tone }, text), help && h("p", { class: "hint" }, help),
  page && tone !== "good" && h("button", { type: "button", class: "link", onclick: () => backend.openSettings(page) }, page === "ai" ? "Open Local AI" : "Open Connection"));
const button = (id: string, text: string, onclick: () => unknown) => h("button", { type: "button", id, onclick }, text);

function statusPanel() {
  const { session, gate, notice, ai, applicationCheck } = state;
  const task = currentTask(state);
  return h("section", { class: "box panel", "aria-label": "Status" },
    notice && h("div", { class: "status" }, h("p", { class: "chip", "data-tone": "bad" }, notice), button("dismiss-notice", "Dismiss", () => act("dismissNotice"))),
    chip(browserStatus(state)), chip(aiStatus(state)),
    ["failed", "suspended"].includes(ai.phase) && button("retry", "Try again", () => act("retryAi")),
    applicationCheck && h("p", { class: "hint", id: "application-check" }, applicationCheck.text),
    session && h("div", { class: "row between" },
      h("p", {}, `${session.leisure ? "Free time" : "Focus session"}${task ? `: ${task.title}` : ""}, `, h("span", { class: "timer", id: "left" }, countdown((session.endsAt ?? 0) - Date.now())), " left"),
      h("span", { class: "row" },
        !session.scheduleId && button("extend", "Add 15 minutes", () => act("extendSession", { minutes: 15 })),
        session.scheduleId && !session.assignedTask && button("finish", "Finish task", () => act("finishTask")),
        button("stop", session.scheduleId ? "End this session" : "End session", () => act("stopSession")))),
    !session && gate && !gate.open && h("div", { class: "row between" },
      h("p", {}, gate.scheduleId ? "A scheduled focus session waits for your task." : "Your task is being checked."),
      button("stop", gate.scheduleId ? "Skip this session" : "Cancel", () => act("stopSession"))),
    !session && (!gate || gate.open) && h("p", { class: "hint" }, state.nextSchedule
      ? `Next focus session: ${new Date(state.nextSchedule).toLocaleString([], { weekday: "short", hour: "2-digit", minute: "2-digit" })}.` : "No focus session is running."),
    h("div", { class: "row between" }, h("span", { class: "hint" }, `Eclipse ${state.version}`), h("button", { type: "button", class: "link", id: "quit", disabled: !state.canQuit, onclick: backend.quit }, state.canQuit ? "Quit Eclipse" : "Quit Eclipse (after the focus session)")));
}

function restrictionBox() {
  const { restriction } = state;
  if (!restriction) return null;
  const { message, browser } = restriction;
  return h("section", { class: "box row between", role: "status", id: "restriction" }, h("p", {}, message),
    h("span", { class: "row" }, browser && button("set-up-browser", "Open Connection", () => backend.openSettings("connection")),
      button("dismiss-restriction", "Dismiss", () => act("dismissRestriction"))));
}

function boxes() {
  const status = overall(state);
  const page = target();
  const suggestions = mode === "task" && !busy() && !fixed ? suggest(state.session ? state.tasks.filter((task) => task !== currentTask(state)) : state.tasks, input.value) : [];
  const { task, text } = rejection ?? {};
  return [
    restrictionBox(),
    panel && statusPanel(),
    !panel && status.tone === "bad" && h("button", { type: "button", class: "box bubble", id: "problem", onclick: () => { panel = true; draw(); } }, status.text),
    text && h("section", { class: "box row between", id: "rejection" }, h("p", {}, text),
      task && button("keep", "Use this task anyway", () => { rejection = null; announce(null); return act("confirmTask", { id: task }); })),
    mode === "dispute" && h("section", { class: "box address", id: "address" }, page ? `${page.application ? "Application" : "Page"}: ${page.address || page.host}` : "Nothing is blocked now."),
    suggestions.length > 0 && h("div", { class: "box suggestions", role: "group", "aria-label": "Earlier tasks" },
      ...suggestions.map((title) => h("button", { type: "button", onclick: () => { input.value = title; draw(); input.focus(); } }, title)))
  ].filter((item): item is HTMLElement => Boolean(item));
}

function newsBox() {
  return news !== null && state.news?.number === news && newsUntil > Date.now() ? [h("section", { class: "box", role: "status", id: "news" }, state.news.text)] : [];
}
let newsUntil = 0;

function draw(focus = false) {
  if (!state?.onboarded) { app.replaceChildren(); return; }
  const working = busy();
  const task = assigned();
  if (task !== null) input.value = task;
  else if (fixed) input.value = drafts[mode];
  fixed = task !== null;
  selector.value = mode;
  const question = fixed ? "Assigned task" : mode === "task" ? "Describe the task…" : target()?.application ? "Why do you need this application?" : "Why do you need this page?";
  input.placeholder = question;
  input.setAttribute("aria-label", question);
  input.maxLength = mode === "task" ? 200 : 500;
  input.disabled = working || (mode === "dispute" && !target());
  // It can still be read to the end and copied.
  input.readOnly = fixed;
  input.title = task ? `${task}\nThis task was set with the schedule and stays until the session ends.` : "";
  send.toggleAttribute("disabled", fixed);
  selector.disabled = working;
  const usual = String(state.settings.defaultSessionMinutes);
  if (length !== usual) minutes.value = length = usual;
  time.hidden = !hasTime();
  collapse.hidden = state.settings.alwaysShowChatbar || Boolean(state.gate?.covered);
  const { tone, text } = overall(state);
  light.dataset.tone = tone;
  light.title = text;
  light.setAttribute("aria-label", `Status: ${text}`);
  light.setAttribute("aria-expanded", String(panel));
  send.setAttribute("aria-label", working ? "Cancel" : "Send");
  send.replaceChildren(working ? square() : icon("send", 2.6));

  const active = above.contains(document.activeElement) ? document.activeElement?.id : null;
  above.replaceChildren(...newsBox(), ...(open ? boxes() : []));
  if (active) document.getElementById(active)?.focus();
  const wanted = open ? [above, form] : [above, chevron];
  if (app.children.length !== 2 || app.lastChild !== wanted[1]) app.replaceChildren(...wanted);
  app.className = open ? "bar open" : "bar";
  fit(focus);
}

let size = "";
function fit(focus = false) {
  const wide = open || above.childElementCount > 0;
  app.style.width = wide ? `${Math.min(WIDTH, screen.availWidth - 24)}px` : "";
  const { width, height } = app.getBoundingClientRect();
  const next = `${Math.ceil(width)} ${Math.ceil(height)}`;
  if (next === size && !focus) return;
  size = next;
  void backend.resizeBar(Math.ceil(width), Math.ceil(height), focus);
}

const refresh = follow((next) => {
  const before = state as Snapshot | undefined;
  state = next;
  if (!next.onboarded) { draw(); return; }

  const page = target();
  if (page && page.assessmentId !== noticed && !(mode === "task" && (typedText() || next.gate?.scheduleId))) {
    if (mode !== "dispute") { keepDraft(); fixed = false; mode = "dispute"; input.value = drafts.dispute = ""; }
    noticed = page.assessmentId;
  } else if (!page && mode === "dispute" && noticed && !disputing) {
    drafts.dispute = "";
    mode = "task";
    input.value = drafts.task;
    noticed = "";
  }
  if (next.gate?.scheduleId && next.gate.state === "needsTask" && mode === "dispute") { mode = "task"; input.value = drafts.task; }

  const { verdict } = next;
  const number = verdict?.number ?? 0;
  if (verdicts !== null && verdict && number > verdicts) {
    if (verdict.accepted) accepted(verdict.message);
    else rejected(verdict.message, verdict.task);
  } else if (next.checkingTask && !before?.checkingTask) announce({ kind: "loading", text: "" });
  else if (before?.checkingTask && !next.checkingTask && !result) announce(null);
  verdicts = number;

  if (next.news && news !== null && next.news.number > news) {
    newsUntil = Date.now() + NEWS;
    setTimeout(() => draw(), NEWS + 50);
  }
  news = Math.max(news ?? 0, next.news?.number ?? 0);

  const covered = Boolean(next.gate?.covered);
  const opens = !open && (next.settings.alwaysShowChatbar || covered);
  if (opens) open = true;
  draw(covered && !before?.gate?.covered);
  if (covered && !before?.gate?.covered) input.focus();
});

input.addEventListener("input", () => {
  drafts[mode] = input.value;
  if (rejection) { rejection = null; announce(null); }
  // Between two tasks of a schedule, the screen is not covered while the user is typing.
  if (mode === "task" && state.gate && Date.now() - typed > 3000) { typed = Date.now(); void backend.dispatch("typing").catch(() => {}); }
  draw();
});
input.addEventListener("keydown", (event) => {
  if (event.key !== "ArrowUp") return;
  const buttons = above.querySelectorAll<HTMLElement>(".suggestions button");
  if (buttons.length) { event.preventDefault(); buttons[buttons.length - 1]!.focus(); }
});
document.addEventListener("keydown", (event) => {
  if (event.key !== "Escape") return;
  if (panel) { panel = false; draw(); input.focus(); } else if (open) show(false);
});
setInterval(() => {
  const left = document.getElementById("left");
  if (left && state.session) left.textContent = countdown((state.session.endsAt ?? 0) - Date.now());
}, 500);
new ResizeObserver(() => fit()).observe(app);
void backend.onOpenBar(() => { void refresh().then(() => show(true)); });
