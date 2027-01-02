import type { Task } from "../backend";
import { clock, h } from "../dom";
import { act, button, card, day, deleteAll, hint, number, toggle, update, view } from "./controls";

const CHECKS: Partial<Record<Task["check"], string>> = { unclear: "not understood", unproductive: "not productive", recreational: "recreational", confirmed: "kept by you" };

function decisions() {
  const { overrides, tasks, cachedDecisions } = view.state;
  const current = tasks.find(({ active, done }) => active && !done);
  const kept = tasks.flatMap((task) => task.exceptions.map((exception) => ({ ...exception, task })));
  const empty = !overrides.length && !kept.length && !cachedDecisions;
  return card("Saved decisions", hint("Pages and applications that you explained and that Eclipse allowed."),
    h("ul", { class: "list" },
      ...overrides.map(({ id, host, createdAt, expiresAt, provisional, private: secret }) => h("li", {},
        h("div", {}, h("span", {}, host), hint(`Allowed until ${clock(expiresAt)}${provisional ? ", not checked by AI" : ""}`)),
        h("span", { class: "row" },
          !provisional && !secret && current && !current.exceptions.some((other) => other.host === host && other.createdAt >= createdAt)
            && button(`keep-${id}`, "Keep for this task", () => act("keepOverride", { id, task: current.id }, "Kept for this task.")),
          button(`override-${id}`, "Delete", () => act("removeOverride", { id }), { label: `Delete ${host}` })))),
      ...kept.map(({ id, host, createdAt, task }) => h("li", {},
        h("div", {}, h("span", {}, host), hint(`Always allowed for “${task.title}”, since ${day(createdAt)}`)),
        button(`exception-${id}`, "Delete", () => act("removeException", { id }, "Deleted."), { label: `Delete ${host}` })))),
    hint(`${cachedDecisions} decisions of AI are saved as anonymous codes, so that the same page is not checked twice.`),
    h("div", { class: "row" }, deleteAll("delete-decisions", "Delete all", () => act("removeAllDecisions", {}, "Deleted."), empty)));
}

function savedTasks() {
  const used = (task: Task) => task.lastUsed ?? task.createdAt;
  const tasks = [...view.state.tasks].sort((a, b) => used(b) - used(a));
  return card("Saved tasks", hint("Suggested while you type a task."),
    tasks.length === 0 && hint("Tasks that you declare appear here."),
    h("ul", { class: "list" }, ...tasks.map((task) => h("li", {},
      h("div", {},
        h("details", { id: `task-${task.id}` }, h("summary", {}, task.title),
          h("div", { class: "field" }, h("label", { for: `summary-${task.id}` }, "Short name"),
            h("input", { id: `summary-${task.id}`, maxlength: 300, value: task.summary, placeholder: "For the session indicator and to find the task", onchange: (event: Event) => act("updateTask", { id: task.id, summary: (event.target as HTMLInputElement).value }, "Saved.") }))),
        hint([task.active && !task.done ? "Current" : null, CHECKS[task.check], task.sessions === 1 ? "1 session" : `${task.sessions} sessions`, task.lastUsed ? `last on ${day(task.lastUsed)}` : null].filter(Boolean).join(", "))),
      button(`forget-${task.id}`, "Delete", () => act("removeTask", { id: task.id }, "Deleted."), { label: `Delete ${task.title}`, disabled: Boolean(view.state.session) && task.active && !task.done })))),
    h("div", { class: "row" }, deleteAll("delete-tasks", "Delete all", () => act("removeAllTasks", {}, "Deleted."), !tasks.length)));
}

export function blocking() {
  const { settings, locked } = view.state;
  return [
    card("", number("timeout", "Longest check in seconds", settings.assessmentTimeoutSeconds, 10, 120, (value) => update({ assessmentTimeoutSeconds: value }), { note: "After this time the page stays open.", disabled: locked })),
    card("",
      toggle("outside", "Keep AI evaluation active outside focus sessions", settings.evaluateOutsideSessions, (value) => update({ evaluateOutsideSessions: value }),
        { note: "You then always declare what you do, also something recreational such as talking with friends. What does not belong to it is blocked." }),
      toggle("strict-block", "Strict block", settings.blockNeutral, (value) => update({ blockNeutral: value }), { note: "Also blocks pages and applications without a clear connection to your task (“Uncertain”)." })),
    decisions(),
    savedTasks()
  ];
}
