// The compact window: declare tasks, run a session and explain blocked pages.
import * as backend from "./backend";
import type { BlockedPage, Snapshot, Task } from "./backend";
import { clock, duration, errorText, h, rerender } from "./dom";
import { aiStatus, browserStatus, type Status } from "./status";

let state: Snapshot;
let explaining: BlockedPage | null = null;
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
const composer = h("form", { class: "composer" }, error, context, h("div", { class: "row" }, input, send));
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

function renderSession() {
  const { session: current, settings } = state;
  if (current) {
    const text = current.endsAt === null ? "No end time" : `Ends at ${clock(current.endsAt)}`;
    rerender(session,
      h("div", {}, h("strong", { id: "remaining" }), h("p", {}, current.scheduleId ? `${text}, scheduled` : text)),
      h("div", { class: "row" },
        current.endsAt !== null && !current.scheduleId && h("button", { type: "button", id: "extend", onclick: () => act("extendSession", { minutes: 15 }) }, "+15 min"),
        h("button", { type: "button", id: "stop", onclick: () => act("stopSession") }, "End session")));
    ended = current.endsAt ?? 0;
    tick();
  } else {
    const minutes = h("select", { id: "minutes", "aria-label": "Session length", "data-draft": true, value: settings.defaultSessionMinutes },
      ...[...new Set([25, 50, 90, 120, settings.defaultSessionMinutes])].sort((a, b) => a - b).map((value) => h("option", { value }, duration(value * 60000))),
      h("option", { value: "" }, "No end time")) as HTMLSelectElement;
    rerender(session,
      h("div", {}, h("strong", {}, "No session"), h("p", {}, state.nextSchedule ? `Next: ${new Date(state.nextSchedule).toLocaleString([], { weekday: "short", hour: "2-digit", minute: "2-digit" })}` : "Nothing is blocked now.")),
      h("div", { class: "row" }, minutes, h("button", { type: "button", id: "start", class: "primary", onclick: () => act("startSession", { minutes: minutes.value ? Number(minutes.value) : null }) }, "Start")));
  }
}

function tick() {
  const element = document.getElementById("remaining");
  if (element) element.textContent = ended ? `${duration(ended - Date.now())} left` : "Session active";
}

function taskBubble(task: Task) {
  return h("article", { class: `bubble own${task.done ? " done" : ""}` },
    h("p", {}, task.title),
    h("div", { class: "row" },
      !task.done && h("label", { class: "check" }, h("input", { type: "checkbox", id: `active-${task.id}`, checked: task.active, onchange: (event: Event) => act("updateTask", { id: task.id, active: (event.target as HTMLInputElement).checked }) }), "Working on this"),
      h("button", { type: "button", class: "link", id: `done-${task.id}`, onclick: () => act("updateTask", { id: task.id, done: !task.done, active: task.done }) }, task.done ? "Reopen" : "Done"),
      h("button", { type: "button", class: "link", id: `remove-${task.id}`, "aria-label": `Remove ${task.title}`, onclick: () => act("removeTask", { id: task.id }) }, "Remove")));
}

function blockedBubble(page: BlockedPage) {
  return [
    h("article", { class: "bubble" },
      h("p", {}, page.resolved ? "This page is allowed for now: " : "I blocked a page that does not fit your tasks: ", h("strong", {}, page.title || page.host), ` (${page.host})`),
      !page.resolved && h("button", { type: "button", class: "link", id: `explain-${page.assessmentId}`, onclick: () => explain(page) }, "This page is relevant")),
    ...replies.filter(({ id }) => id === page.assessmentId).map(({ text, own }) => h("article", { class: own ? "bubble own" : "bubble" }, h("p", {}, text)))
  ];
}

function renderStream() {
  const bottom = stream.scrollHeight - stream.scrollTop - stream.clientHeight < 60;
  const greeting = state.tasks.some(({ active }) => active)
    ? "I compare the pages you open during a session with these tasks."
    : "What are you working on? Tell me your task, then start a session.";
  rerender(stream,
    state.notice && h("article", { class: "bubble notice" }, h("p", {}, state.notice), h("button", { type: "button", class: "link", id: "dismiss", onclick: () => act("dismissNotice") }, "Dismiss")),
    h("article", { class: "bubble" }, h("p", {}, greeting)),
    ...state.tasks.map(taskBubble),
    ...[...state.blocked].sort((a, b) => a.blockedAt - b.blockedAt).flatMap(blockedBubble));
  if (bottom) stream.scrollTop = stream.scrollHeight;
}

function explain(page: BlockedPage | null) {
  explaining = page;
  renderComposer();
  input.value = "";
  input.focus();
}

function renderComposer() {
  if (explaining && !state.blocked.some(({ assessmentId, resolved }) => assessmentId === explaining!.assessmentId && !resolved)) explaining = null;
  context.hidden = !explaining;
  context.replaceChildren(...(explaining ? [h("span", {}, `About: ${explaining.title || explaining.host}`), h("button", { type: "button", class: "link", onclick: () => explain(null) }, "Cancel")] : []));
  const label = explaining ? "How does this page help with your task?" : "What are you working on?";
  input.placeholder = label;
  input.setAttribute("aria-label", label);
  input.maxLength = explaining ? 500 : 200;
  send.textContent = busy ? "Checking…" : explaining ? "Explain" : "Add task";
  (send as HTMLButtonElement).disabled = busy;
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
      h("li", {}, "Private windows, login pages, and known banking, health and mail sites are not read.")),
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

async function refresh() {
  state = await backend.snapshot();
  render();
}

composer.addEventListener("submit", async (event) => {
  event.preventDefault();
  const text = input.value.trim();
  if (!text || busy) return;
  error.hidden = true;
  if (!explaining) {
    await run(async () => { await backend.dispatch("addTask", { title: text }); input.value = ""; });
    stream.scrollTop = stream.scrollHeight;
    return;
  }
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
