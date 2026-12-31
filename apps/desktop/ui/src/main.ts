// The compact window: declare tasks, run a session and explain blocked pages.
import * as backend from "./backend";
import type { BlockedPage, Snapshot, Task } from "./backend";
import { clock, duration, errorText, h, rerender } from "./dom";
import { aiProblem, aiStatus, browserStatus, type Status } from "./status";
import { suggest } from "./suggest";

let state: Snapshot;
let explaining: BlockedPage | null = null;
let changing: Task | null = null;
let busy = false;
let ended = 0; // The end of the session shown last, for the countdown.
const replies: { text: string; own: boolean; id: string }[] = []; // This window only; not stored.

const app = document.getElementById("app")!;
const header = h("header");
const session = h("section", { class: "session", "aria-label": "Focus session" });
const stream = h("main", { class: "stream", "aria-live": "polite" });
const input = h("textarea", { id: "composer", rows: 1, maxlength: 200 }) as HTMLTextAreaElement;
const send = h("button", { type: "submit", class: "primary" });
const context = h("div", { class: "context", hidden: true });
const error = h("p", { class: "error", role: "alert", hidden: true });
const suggestions = h("div", { class: "row suggestions", role: "group", "aria-label": "Earlier tasks", hidden: true });
const composer = h("form", { class: "composer" }, error, context, suggestions, h("div", { class: "row" }, input, send));
const footer = h("footer");

function fail(problem: unknown) {
  error.textContent = errorText(problem);
  error.hidden = false;
}

async function run(action: () => Promise<unknown>) {
  error.hidden = true;
  try {
    await action();
    await refresh();
  } catch (problem) { fail(problem); }
}

const act = (type: string, values = {}) => run(() => backend.dispatch(type, values));

const menuButton = h("button", { type: "button", id: "menu", class: "icon", "aria-label": "Menu", "aria-haspopup": "menu", "aria-expanded": "false", onclick: () => toggleMenu() }, "☰");
const menuItem = (text: string, action: () => unknown) => h("button", { type: "button", role: "menuitem", onclick: () => { toggleMenu(false); void action(); } }, text);
const menu = h("div", { class: "menu", role: "menu", hidden: true },
  menuItem("Settings and focus sessions", () => run(backend.openSettings)),
  menuItem("Help", () => run(() => backend.openPlace("helpPage"))),
  menuItem("Quit Eclipse", backend.quit));
header.append(h("img", { src: "/icon.svg", alt: "", width: 28, height: 28 }), h("h1", {}, "Project Eclipse"), menuButton, menu);

function toggleMenu(open = menu.hidden) {
  menu.hidden = !open;
  menuButton.setAttribute("aria-expanded", String(open));
  if (open) (menu.firstElementChild as HTMLElement).focus();
  else menuButton.focus();
}

function renderSuggestions() {
  const titles = explaining || busy ? [] : suggest(state.tasks, input.value);
  suggestions.hidden = !titles.length;
  suggestions.replaceChildren(...titles.map((title) => h("button", { type: "button", onclick: () => addTask(title) }, title)));
}

async function addTask(title: string) {
  await run(async () => { await backend.dispatch("addTask", { title }); input.value = ""; });
  renderSuggestions();
  input.focus();
  stream.scrollTop = stream.scrollHeight;
}

function renderSession() {
  const { session: current, settings, gate } = state;
  if (current) {
    const text = `Ends at ${clock(current.endsAt ?? 0)}`;
    rerender(session,
      h("div", {}, h("strong", { id: "remaining" }), h("p", {}, current.scheduleId ? `${text}, scheduled` : text)),
      h("div", { class: "row" },
        !current.scheduleId && h("button", { type: "button", id: "extend", onclick: () => act("extendSession", { minutes: 15 }) }, "+15 min"),
        h("button", { type: "button", id: "stop", onclick: () => act("stopSession") }, "End session")));
    ended = current.endsAt ?? 0;
    tick();
  } else if (gate) {
    const length = gate.minutes ? `${duration(gate.minutes * 60000)} after that.` : `Scheduled until ${clock(gate.endsAt ?? 0)}.`;
    const [title, text] = {
      checking: ["Checking your task…", `The session starts by itself. ${length}`],
      needsTask: ["What is your task?", `A scheduled session is waiting for it. ${length}`],
      unclear: ["Please make your task clearer", `Change it, or keep it as it is. ${length}`]
    }[gate.state] as [string, string];
    rerender(session, h("div", {}, h("strong", {}, title), h("p", {}, text)),
      h("div", { class: "row" }, h("button", { type: "button", id: "stop", onclick: () => act("stopSession") }, gate.scheduleId ? "Skip this session" : "Cancel")));
  } else {
    const rules = settings.strictOutsideSessions || state.limits.some(({ usedUp }) => usedUp);
    const minutes = h("select", { id: "minutes", "aria-label": "Session length", "data-draft": true, value: settings.defaultSessionMinutes },
      ...[...new Set([25, 50, 90, 120, settings.defaultSessionMinutes])].sort((a, b) => a - b).map((value) => h("option", { value }, duration(value * 60000)))) as HTMLSelectElement;
    rerender(session,
      h("div", {}, h("strong", {}, "No session"), h("p", {}, state.nextSchedule ? `Next: ${new Date(state.nextSchedule).toLocaleString([], { weekday: "short", hour: "2-digit", minute: "2-digit" })}` : rules ? "Only your own rules apply." : "Nothing is blocked now.")),
      h("div", { class: "row" }, minutes, h("button", { type: "button", id: "start", class: "primary", onclick: () => act("startSession", { minutes: Number(minutes.value) }) }, "Start")));
  }
}

function tick() {
  const element = document.getElementById("remaining");
  if (element) element.textContent = `${duration(ended - Date.now())} left`;
}

function checkText({ check }: Task) {
  if (check === "unclear") return "It is not clear what you want to get done. Add what exactly you work on.";
  if (check === "unchecked" && (state.session || state.gate)) return "Checking…";
  if (check === "notChecked" && state.session) return "Not checked by AI.";
  return null;
}

// Puts the title into the composer to change it there.
function change(task: Task) {
  changing = task;
  explaining = null;
  renderComposer();
  input.value = task.title;
  input.focus();
}

function taskBubble(task: Task) {
  const note = task.active && !task.done ? checkText(task) : null;
  const waits = note && ["unclear", "unchecked"].includes(task.check);
  return h("article", { class: `bubble own${task.done ? " done" : ""}` },
    h("p", {}, task.title),
    note && h("small", {}, note),
    h("div", { class: "row" },
      waits && h("button", { type: "button", class: "link", id: `change-${task.id}`, onclick: () => change(task) }, "Change"),
      waits && h("button", { type: "button", class: "link", id: `confirm-${task.id}`, onclick: () => act("confirmTask", { id: task.id }) }, "Keep it as it is"),
      !task.done && h("label", { class: "check" }, h("input", { type: "checkbox", id: `active-${task.id}`, checked: task.active, onchange: (event: Event) => act("updateTask", { id: task.id, active: (event.target as HTMLInputElement).checked }) }), "Working on this"),
      h("button", { type: "button", class: "link", id: `done-${task.id}`, onclick: () => act("updateTask", { id: task.id, done: !task.done, active: task.done }) }, task.done ? "Reopen" : "Done"),
      h("button", { type: "button", class: "link", id: `remove-${task.id}`, "aria-label": `Remove ${task.title}`, onclick: () => act("removeTask", { id: task.id }) }, "Remove")));
}

function blockedBubble(page: BlockedPage) {
  const kind = page.application ? "application" : "page";
  return [
    h("article", { class: "bubble" },
      h("p", {}, page.resolved ? `This ${kind} is allowed for now: ` : page.application ? "I minimized an application that does not fit your tasks: " : "I blocked a page that does not fit your tasks: ", h("strong", {}, page.title || page.host), ` (${page.host})`),
      !page.resolved && h("button", { type: "button", class: "link", id: `explain-${page.assessmentId}`, onclick: () => explain(page) }, `This ${kind} is relevant`)),
    ...replies.filter(({ id }) => id === page.assessmentId).map(({ text, own }) => h("article", { class: own ? "bubble own" : "bubble" }, h("p", {}, text)))
  ];
}

function renderStream() {
  const bottom = stream.scrollHeight - stream.scrollTop - stream.clientHeight < 60;
  const greeting = state.tasks.some(({ active }) => active)
    ? "I compare what you open during a session with these tasks."
    : "What are you working on? Tell me your task, then start a session.";
  const problem = aiProblem(state);
  const finished = state.tasks.filter(({ done }) => done).length;
  rerender(stream,
    state.notice && h("article", { class: "bubble notice" }, h("p", {}, state.notice), h("button", { type: "button", class: "link", id: "dismiss", onclick: () => act("dismissNotice") }, "Dismiss")),
    h("article", { class: "bubble" }, h("p", {}, greeting)),
    ...state.tasks.map(taskBubble),
    finished > 0 && h("button", { type: "button", class: "link", id: "remove-finished", onclick: () => act("removeFinishedTasks") }, "Delete finished tasks"),
    state.session && !state.browserConnections && h("article", { class: "bubble notice" }, h("p", {}, "No browser is connected, so websites are not covered now. This is normal while it is closed.")),
    problem && h("article", { class: "bubble notice", id: "ai-problem" }, h("p", {}, problem.text),
      problem.retry && h("button", { type: "button", class: "link", id: "retry-ai", onclick: () => act("retryAi") }, "Try again")),
    ...[...state.blocked].sort((a, b) => a.blockedAt - b.blockedAt).flatMap(blockedBubble),
    state.applicationCheck && h("article", { class: "bubble notice", id: "application-check" }, h("p", {}, state.applicationCheck.text)),
    state.restriction && h("article", { class: "bubble notice" }, h("p", {}, state.restriction.message),
      state.restriction.browser && h("button", { type: "button", class: "link", id: "set-up-browser", onclick: () => run(async () => { await backend.dispatch("setUpBrowser", { id: state.restriction!.browser }); await backend.openSettings(); }) }, "Set up"),
      h("button", { type: "button", class: "link", id: "dismiss-restriction", onclick: () => act("dismissRestriction") }, "Dismiss")));
  if (bottom) stream.scrollTop = stream.scrollHeight;
}

function explain(page: BlockedPage | null) {
  explaining = page;
  changing = null;
  renderComposer();
  input.value = "";
  input.focus();
}

function renderComposer() {
  if (explaining && !state.blocked.some(({ assessmentId, resolved }) => assessmentId === explaining!.assessmentId && !resolved)) explaining = null;
  if (changing && !state.tasks.some(({ id }) => id === changing!.id)) changing = null;
  const about = explaining ? `About: ${explaining.title || explaining.host}` : changing && `Changing: ${changing.title}`;
  context.hidden = !about;
  context.replaceChildren(...(about ? [h("span", {}, about), h("button", { type: "button", class: "link", onclick: () => explain(null) }, "Cancel")] : []));
  const label = explaining ? `How does this ${explaining.application ? "application" : "page"} help with your task?` : "What are you working on?";
  input.placeholder = label;
  input.setAttribute("aria-label", label);
  input.maxLength = explaining ? 500 : 200;
  send.textContent = busy ? "Checking…" : explaining ? "Explain" : changing ? "Save task" : "Add task";
  (send as HTMLButtonElement).disabled = busy;
  renderSuggestions();
}

function renderFooter() {
  const chip = ({ tone, text }: Status) => h("button", { type: "button", class: "chip", "data-tone": tone, onclick: () => run(backend.openSettings) }, text);
  footer.replaceChildren(chip(aiStatus(state)), chip(browserStatus(state)));
}

function renderOnboarding() {
  const finish = (consent: boolean) => act("finishOnboarding", { consent });
  app.replaceChildren(h("main", { class: "onboarding" },
    h("img", { src: "/icon.svg", alt: "", width: 56, height: 56 }),
    h("h1", {}, "Welcome to Project Eclipse"),
    h("p", {}, "Eclipse helps you stay with your task. During a focus session it blocks the websites on your blocklist and can check other pages with an AI model on this computer."),
    h("h2", {}, "May Eclipse read pages during sessions?"),
    h("p", {}, "To check a page, Eclipse reads its address, title, description, headings and a short text sample."),
    h("ul", {},
      h("li", {}, "Everything stays on this computer. Nothing is sent to the internet."),
      h("li", {}, "Page text is not saved, and nothing is read outside sessions."),
      h("li", {}, "Login pages, and known banking, health and mail sites are not read."),
      h("li", {}, "Incognito windows follow the same rules once you allow Eclipse there in your browser. Nothing about their pages is saved.")),
    h("p", {}, "You can change this at any time. Without it, only your blocklist works."),
    h("div", { class: "row" },
      h("button", { type: "button", class: "primary", onclick: () => finish(true) }, "Allow page checks"),
      h("button", { type: "button", onclick: () => finish(false) }, "Only use the blocklist")),
    error));
}

function render() {
  if (!state.onboarded) return renderOnboarding();
  if (!app.contains(stream)) {
    composer.prepend(error);
    app.replaceChildren(header, session, stream, composer, footer);
  }
  renderSession();
  renderStream();
  renderComposer();
  renderFooter();
}

let asked = 0;
let answered = 0;

async function refresh() {
  const own = ++asked;
  const snapshot = await backend.snapshot();
  // Answers can arrive in another order. An older one never replaces a newer one.
  if (own < answered) return;
  answered = own;
  state = snapshot;
  render();
}

composer.addEventListener("submit", async (event) => {
  event.preventDefault();
  const text = input.value.trim();
  if (!text || busy) return;
  error.hidden = true;
  if (changing) {
    const { id } = changing;
    await run(async () => { await backend.dispatch("updateTask", { id, title: text }); changing = null; input.value = ""; });
    return;
  }
  if (!explaining) return addTask(text);
  const id = explaining.assessmentId;
  busy = true;
  renderComposer();
  try {
    const result = await backend.dispute(id, text);
    replies.push({ id, own: true, text }, { id, own: false, text: result.message });
    input.value = "";
  } catch (problem) { fail(problem); }
  busy = false;
  await refresh();
  stream.scrollTop = stream.scrollHeight;
});
input.addEventListener("input", renderSuggestions);
input.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    (composer as HTMLFormElement).requestSubmit();
  }
});
document.addEventListener("keydown", (event) => { if (event.key === "Escape" && !menu.hidden) toggleMenu(false); });
document.addEventListener("click", (event) => { if (!menu.hidden && !header.contains(event.target as Node)) toggleMenu(false); });
setInterval(tick, 5000);

void backend.onChange(() => { void refresh(); });
void refresh();
