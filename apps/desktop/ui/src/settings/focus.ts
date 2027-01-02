import type { Schedule } from "../backend";
import { clearDrafts, h } from "../dom";
import { act, button, card, hint, number, update, view } from "./controls";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
let editing: Schedule | null = null;
const NEW: Schedule = { id: "", name: "", days: [0, 1, 2, 3, 4], startMinute: 540, endMinute: 720, enabled: true, task: null };
const time = (minute: number) => `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;
const minuteOf = (text: string) => { const [hours, minutes] = text.split(":").map(Number); return hours! * 60 + minutes!; };

export const times = ({ days, startMinute, endMinute }: Schedule) => `${days.map((day) => DAYS[day]).join(", ")}, ${time(startMinute)} to ${time(endMinute)}`;

/** The form for a schedule. Also used by the tutorial, where nothing is saved. */
export function scheduleForm(source: Schedule, save: (schedule: Schedule) => unknown, text: string, cancel?: () => void) {
  const draft = { "data-draft": source.id };
  const name = h("input", { id: "schedule-name", maxlength: 60, required: true, value: source.name, ...draft }) as HTMLInputElement;
  const start = h("input", { type: "time", id: "schedule-start", required: true, min: "00:01", max: "23:55", value: time(source.startMinute), ...draft }) as HTMLInputElement;
  const end = h("input", { type: "time", id: "schedule-end", required: true, min: "00:05", max: "23:59", value: time(source.endMinute), ...draft }) as HTMLInputElement;
  for (const field of [start, end]) field.defaultValue = field.value;
  const days = DAYS.map((_, day) => h("input", { type: "checkbox", id: `day-${day}`, checked: source.days.includes(day), ...draft }) as HTMLInputElement);
  // A hidden field must not stop the form, so it is required only while it is shown.
  const assign = h("input", { type: "checkbox", id: "schedule-assign", checked: source.task !== null, ...draft }) as HTMLInputElement;
  const task = h("input", { id: "schedule-task", maxlength: 200, autocomplete: "off", value: source.task ?? "", ...draft }) as HTMLInputElement;
  task.defaultValue = task.value;
  const taskField = h("div", { class: "field" }, h("label", { for: "schedule-task" }, "Task"), task,
    hint("The session begins with this task. It cannot be changed until the session ends."));
  const showTask = () => { taskField.hidden = !assign.checked; task.required = assign.checked; };
  assign.addEventListener("change", () => { showTask(); if (assign.checked) task.focus(); });
  showTask();
  queueMicrotask(showTask); // After a redraw has put back what the user chose.
  return h("form", { id: "schedule-form", onsubmit: (event: Event) => {
    event.preventDefault();
    void save({ id: source.id, name: name.value, days: days.flatMap((box, day) => (box.checked ? [day] : [])), startMinute: minuteOf(start.value), endMinute: minuteOf(end.value), enabled: source.enabled, task: assign.checked ? task.value : null });
  } },
    h("div", { class: "field" }, h("label", { for: "schedule-name" }, "Name"), name),
    h("fieldset", {}, h("legend", {}, "Days of the week"), h("div", { class: "row" }, ...days.map((box, day) => h("label", { class: "check" }, box, DAYS[day]!)))),
    h("div", { class: "row" }, h("label", { for: "schedule-start" }, "Start"), start, h("label", { for: "schedule-end" }, "End"), end),
    hint("An end before the start means the next day."),
    h("label", { class: "check" }, assign, "Assign a specific task"), taskField,
    h("div", { class: "row" }, h("button", { type: "submit", class: "primary", id: "schedule-save" }, text),
      cancel && button("schedule-cancel", "Cancel", cancel)));
}

async function save(schedule: Schedule) {
  const previous = editing;
  editing = null;
  if (!await act("saveSchedule", { schedule }, "Saved.")) { editing = previous; return; }
  clearDrafts(document.getElementById("schedule-form")!);
  await view.refresh(true);
}

export function focus() {
  const { state } = view;
  // The schedule that runs now cannot be changed until it is over.
  const active = state.locked ? state.session?.scheduleId : null;
  const form = scheduleForm(editing ?? NEW, save, editing ? "Save changes" : "Add focus session", editing ? () => { editing = null; void view.refresh(true); } : undefined);
  return [
    card("Scheduled focus sessions", hint("When one begins, Eclipse uses the task you assigned. Without one, it asks for your task and covers the screen until there is one. You can always skip it."),
      h("ul", { class: "list" }, ...state.schedules.map((schedule) => h("li", {},
        h("div", {}, h("strong", {}, schedule.name), hint(`${times(schedule)}${schedule.id === active ? ". Active now, so it cannot be changed." : ""}`), schedule.task && hint(`Task: ${schedule.task}`)),
        h("span", { class: "row" },
          button(`edit-${schedule.id}`, "Edit", async () => { editing = schedule; await view.refresh(true); document.getElementById("schedule-name")?.focus(); }, { disabled: schedule.id === active, label: `Edit ${schedule.name}` }),
          button(`delete-${schedule.id}`, "Delete", () => { if (editing?.id === schedule.id) editing = null; return act("removeSchedule", { id: schedule.id }); }, { disabled: schedule.id === active, label: `Delete ${schedule.name}` }),
          h("input", { type: "checkbox", role: "switch", class: "switch", id: `enabled-${schedule.id}`, "aria-label": schedule.name, checked: schedule.enabled, disabled: schedule.id === active, onchange: () => act("saveSchedule", { schedule: { ...schedule, enabled: !schedule.enabled } }) })))))),
    card(editing ? "Edit focus session" : "New focus session", form),
    card("", number("default-minutes", "Default task duration in minutes", state.settings.defaultSessionMinutes, 1, 1440, (value) => update({ defaultSessionMinutes: value })))
  ];
}
