// The interactive tutorial. It looks and reacts like Eclipse, but it is only a drawing: nothing in
// here talks to the engine, so no task, session or schedule can begin by accident.
import type { Lesson, Schedule } from "../backend";
import { h, rerender } from "../dom";
import { icon } from "../icons";
import { countdown } from "../state";
import { scheduleForm, times } from "./focus";

const EXAMPLE = "Report about volcanoes";
const REASON = "Cats near a volcano are an example in my report";
const MINUTES = 25;

interface Desk {
  open: boolean; mode: "task" | "dispute"; text: string; panel: boolean; page: "good" | "other"; allowed: boolean;
  checking: boolean; accepted: boolean; ends: number | null; ended: boolean; schedules: Schedule[];
}
/** `here` is the part of the picture that the user needs next. */
interface Goal { text: string; here: string; met: () => boolean }
interface Plan { id: Lesson; title: string; begin: Partial<Desk>; goals: Goal[]; done: string[] }

const fresh: Desk = { open: false, mode: "task", text: "", panel: false, page: "good", allowed: false, checking: false, accepted: false, ends: null, ended: false, schedules: [] };
let desk: Desk = { ...fresh };
const blocked = () => desk.ends !== null && desk.page === "other" && !desk.allowed;
const running = () => ({ ends: Date.now() + MINUTES * 60_000 });

const openBar: Goal = { text: "Click the arrow above the taskbar.", here: "#chevron", met: () => desk.open };
export const PLANS: Plan[] = [
  { id: "chatbar", title: "Open and close the chatbar", begin: {}, goals: [openBar, { text: "Close it again with the small arrow on top of it. The Esc key does the same.", here: "#collapse", met: () => !desk.open }],
    done: ["The arrow stays above the taskbar or Dock, also while you work in another program."] },
  { id: "task", title: "Start a focus session", begin: {}, goals: [openBar,
    { text: "Write what you want to do, or use the example. The number is the duration in minutes.", here: "#input", met: () => desk.text.trim().length > 2 || desk.checking || desk.ends !== null },
    { text: "Send it with the red button. AI checks whether it is a useful task, and the session begins.", here: "#send", met: () => desk.ends !== null }],
    done: ["Declaring a task is all it takes: the focus session begins with it.", "If AI rejects a task, you can change it or use it anyway."] },
  { id: "status", title: "See what is happening", begin: {}, goals: [
    { text: "A session is running. Open the page “Videos of cats”, which does not belong to the task.", here: "#tab-other", met: () => desk.page === "other" },
    { text: "The page is blocked. Now open the chatbar with the arrow.", here: "#chevron", met: () => desk.open },
    { text: "Click the round light. It shows whether everything works.", here: "#light", met: () => desk.panel }],
    done: ["Green: everything works. Yellow: something is paused or starting. Red: something needs your help.", "The task and the remaining time are in the corner of the screen, or in the menu bar of macOS."] },
  { id: "dispute", title: "Ask for a blocked page", begin: { page: "other" }, goals: [
    { text: "This page is blocked, but you need it. Open the chatbar.", here: "#chevron", met: () => desk.open },
    { text: "The chatbar now says “Dispute”. Explain why you need the page, or use the example.", here: "#input", met: () => desk.text.trim().length > 2 || desk.checking || desk.allowed },
    { text: "Send your explanation.", here: "#send", met: () => desk.allowed }],
    done: ["AI reads your explanation. If it is convinced, the page opens until the session ends.", "Your blocklist and used-up limits accept no explanation, and pages in private windows are not listed here."] },
  { id: "end", title: "What happens at the end", begin: {}, goals: [
    { text: "Open the chatbar. A session also ends by itself when its time is over.", here: "#chevron", met: () => desk.open || desk.ended },
    { text: "Click the round light.", here: "#light", met: () => desk.panel || desk.ended },
    { text: "Choose “End session”.", here: "#stop", met: () => desk.ended }],
    done: ["Everything that AI blocked opens again. Entries that you block always stay blocked.", "Pages that were allowed for the session and everything AI decided are forgotten, except for anonymous codes that save time.", "The AI model leaves the memory after a short while.", "You can quit Eclipse again. During a session its menus do not offer that, but you can always end the session first."] },
  { id: "schedule", title: "Plan a focus session", begin: {}, goals: [
    { text: "Name the focus session, choose its days and time, and give it a task if you like. Then add it.", here: "#schedule-save", met: () => desk.schedules.length > 0 }],
    done: ["A schedule starts by itself. With an assigned task the session begins at once, and the task stays until it ends.", "Without one, Eclipse asks for your task and covers the screen until there is one. You can always skip it.", "You find the real schedules in the settings under Focus Sessions."] }
];

let plan: Plan = PLANS[0]!;
let host: HTMLElement | null = null;
let learned: (lesson: Lesson) => void = () => {};
let told = false;
let reached = 0;
let form: HTMLElement | null = null;
const timers = new Set<number>();
let clock = 0;

const later = (action: () => void, milliseconds: number) => {
  const timer = window.setTimeout(() => { timers.delete(timer); action(); draw(); }, milliseconds);
  timers.add(timer);
};

/** Ends everything that could still run. */
export function stopPractice() {
  for (const timer of timers) clearTimeout(timer);
  timers.clear();
  clearInterval(clock);
  document.removeEventListener("keydown", escape);
  host = form = null;
}

export function startPractice(container: HTMLElement, lesson: Lesson, done: (lesson: Lesson) => void) {
  stopPractice();
  host = container;
  learned = done;
  plan = PLANS.find(({ id }) => id === lesson)!;
  told = false;
  reached = 0;
  desk = { ...fresh, ...plan.begin, ...(["status", "dispute", "end"].includes(lesson) && running()) };
  if (lesson === "schedule") {
    form = scheduleForm({ id: "practice", name: "Morning", days: [0, 1, 2, 3, 4], startMinute: 540, endMinute: 660, enabled: true, task: EXAMPLE },
      (schedule) => { set({ schedules: [{ ...schedule, id: "practice" }] }); }, "Add for practice");
  }
  clock = window.setInterval(() => { const left = host?.querySelector(".timer"); if (left && desk.ends) left.textContent = countdown(desk.ends - Date.now()); }, 1000);
  document.addEventListener("keydown", escape);
  draw();
}

function escape(event: KeyboardEvent) {
  if (event.key === "Escape" && desk.open) set({ open: false, panel: false });
}

function set(change: Partial<Desk>) {
  Object.assign(desk, change);
  draw();
}

function send() {
  if (desk.text.trim().length < 3 || desk.checking) return;
  desk.checking = true;
  const dispute = desk.mode === "dispute";
  later(() => {
    Object.assign(desk, { checking: false, accepted: true, text: "" }, dispute ? { allowed: true } : running());
    later(() => { Object.assign(desk, { accepted: false, open: false, mode: "task" }); }, 1100);
  }, 900);
  draw();
}

const small = (id: string, text: string, onclick: () => void, look = "") => h("button", { type: "button", id, class: look, onclick }, text);

function chatbar() {
  if (!desk.open) return h("div", { class: "bar" }, h("button", { type: "button", id: "chevron", "aria-label": "Open Eclipse", onclick: () => { set({ open: true, mode: blocked() ? "dispute" : "task" }); host?.querySelector<HTMLElement>("#input")?.focus({ preventScroll: true }); } }, icon("up", 2.5)));
  const question = desk.mode === "task" ? "Describe the task…" : "Why do you need this page?";
  return h("div", { class: "bar open" },
    desk.panel && h("section", { class: "box panel", "aria-label": "Status" }, h("p", { class: "chip", "data-tone": "good" }, "Browser connected"), h("p", { class: "chip", "data-tone": "good" }, "AI model is ready"),
      desk.ends !== null && h("div", { class: "row between" }, h("p", {}, `Focus session: ${EXAMPLE}`), small("stop", "End session", () => set({ ends: null, ended: true, allowed: false, panel: false, open: false })))),
    h("form", { class: "chatbar", onsubmit: (event: Event) => { event.preventDefault(); send(); } },
      h("button", { type: "button", id: "collapse", "aria-label": "Close the chatbar", onclick: () => set({ open: false, panel: false }) }, icon("down", 2.5)),
      h("span", { class: "mode" }, desk.mode === "task" ? "Task" : "Dispute"),
      h("input", { id: "input", value: desk.text, autocomplete: "off", maxlength: 200, placeholder: question, "aria-label": question, disabled: desk.checking, oninput: (event: Event) => {
        const before = now();
        desk.text = (event.target as HTMLInputElement).value;
        if (now() !== before) draw();
      } }),
      desk.mode === "task" && desk.ends === null && h("span", { class: "duration" }, String(MINUTES), " min"),
      h("button", { type: "button", id: "light", "data-tone": "good", "aria-label": "Status: Everything works", "aria-expanded": String(desk.panel), onclick: () => set({ panel: !desk.panel }) }),
      h("button", { type: "submit", id: "send", "aria-label": "Send" }, icon("send", 2.6))));
}

function screen() {
  const tab = (id: Desk["page"], title: string) => h("button", { type: "button", id: `tab-${id}`, "aria-pressed": String(desk.page === id), onclick: () => set({ page: id }) }, title);
  const message = desk.checking ? ["ring", "Loading…"] as const : desk.accepted ? ["check", "Accepted!"] as const : null;
  return h("div", { class: "desk", role: "group", "aria-label": "Practice screen" },
    h("div", { class: "desk-browser" }, h("div", { class: "desk-tabs" }, tab("good", "Volcanoes"), tab("other", "Videos of cats")),
      blocked() ? h("div", { class: "desk-page blocked", id: "practice-blocked" }, h("img", { src: "/icon.svg", alt: "", width: 34, height: 34 }), h("strong", {}, "This page does not belong to your task"), h("p", { class: "hint" }, EXAMPLE))
        : h("div", { class: "desk-page" }, h("strong", {}, desk.page === "good" ? "How volcanoes erupt" : "The ten funniest cats"), ...[90, 75, 84].map((width) => h("i", { class: `w${width}` })))),
    desk.ends !== null && h("div", { class: "session-box" }, h("span", { class: "label" }, "Task:"), h("div", { class: "line" }, h("span", { class: "task" }, "Report about…"), h("span", { class: "timer" }, countdown(desk.ends - Date.now())))),
    message && h("div", { class: "desk-message", role: "status" }, icon(message[0], 3), h("strong", {}, message[1])),
    h("div", { class: "desk-bar" }, chatbar()), h("div", { class: "desk-taskbar" }, h("i"), h("i"), h("i")));
}

/** The first goal that is left. Goals stay reached, even if the user goes on playing. */
function now() {
  let index = reached;
  while (plan.goals[index]?.met()) index += 1;
  return index;
}

function draw() {
  if (!host) return;
  reached = now();
  const goal = plan.goals[reached];
  if (!goal && !told) { told = true; learned(plan.id); }
  const example = goal?.here === "#input" && small("use-example", "Use the example", () => { desk.text = desk.mode === "task" ? EXAMPLE : REASON; draw(); }, "link");
  rerender(host,
    !goal && h("div", { class: "learned", role: "status" }, h("p", { class: "chip", "data-tone": "good" }, "Well done"), h("ul", {}, ...plan.done.map((text) => h("li", {}, text)))),
    goal && h("ol", { class: "goals" }, ...plan.goals.map(({ text }, index) => h("li", { class: index < reached ? "met" : index === reached ? "next" : "", "aria-current": index === reached && "step" }, text, index === reached && example && h("span", {}, " ", example)))),
    plan.id === "schedule" ? h("div", { class: "card" }, desk.schedules.length ? h("ul", { class: "list" }, ...desk.schedules.map((schedule) => h("li", {}, h("div", {}, h("strong", {}, schedule.name || "Focus session"), h("p", { class: "hint" }, times(schedule)), schedule.task && h("p", { class: "hint" }, `Task: ${schedule.task}`))))) : form) : screen());
  if (goal) (host.querySelector(goal.here) ?? host.querySelector("#chevron"))?.classList.add("here");
}
