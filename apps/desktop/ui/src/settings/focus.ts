import type { Schedule } from "../backend";
import { clearDrafts, h } from "../dom";
import { act, button, card, hint, number, update, view } from "./controls";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
let editing: Schedule | null = null;
const time = (minute: number) => `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;
const minuteOf = (text: string) => { const [hours, minutes] = text.split(":").map(Number); return hours! * 60 + minutes!; };

export function focus() {
  const { state } = view;
  // The schedule that runs now cannot be changed until it is over.
  const active = state.locked ? state.session?.scheduleId : null;
  const source = editing ?? { id: "", name: "", days: [0, 1, 2, 3, 4], startMinute: 540, endMinute: 720, enabled: true };
  const draft = { "data-draft": source.id };
  const name = h("input", { id: "schedule-name", maxlength: 60, required: true, value: source.name, ...draft }) as HTMLInputElement;
  const start = h("input", { type: "time", id: "schedule-start", required: true, min: "00:01", max: "23:55", value: time(source.startMinute), ...draft }) as HTMLInputElement;
  const end = h("input", { type: "time", id: "schedule-end", required: true, min: "00:05", max: "23:59", value: time(source.endMinute), ...draft }) as HTMLInputElement;
  for (const field of [start, end]) field.defaultValue = field.value;
  const days = DAYS.map((_, day) => h("input", { type: "checkbox", id: `day-${day}`, checked: source.days.includes(day), ...draft }) as HTMLInputElement);
  const form = h("form", { id: "schedule-form", onsubmit: async (event: Event) => {
    event.preventDefault();
    const schedule = { id: source.id, name: name.value, days: days.flatMap((box, day) => (box.checked ? [day] : [])), startMinute: minuteOf(start.value), endMinute: minuteOf(end.value), enabled: source.enabled };
    const previous = editing;
    editing = null;
    if (await act("saveSchedule", { schedule }, "Saved.")) clearDrafts(document.getElementById("schedule-form")!); else editing = previous;
  } },
    h("div", { class: "field" }, h("label", { for: "schedule-name" }, "Name"), name),
    h("fieldset", {}, h("legend", {}, "Days of the week"), h("div", { class: "row" }, ...days.map((box, day) => h("label", { class: "check" }, box, DAYS[day]!)))),
    h("div", { class: "row" }, h("label", { for: "schedule-start" }, "Start"), start, h("label", { for: "schedule-end" }, "End"), end),
    hint("An end before the start means the next day."),
    h("div", { class: "row" }, h("button", { type: "submit", class: "primary", id: "schedule-save" }, editing ? "Save changes" : "Add focus session"),
      editing && button("schedule-cancel", "Cancel", () => { editing = null; void view.refresh(true); })));
  return [
    card("Scheduled focus sessions", hint("When one begins, Eclipse asks for your task and covers the screen until there is one. You can always skip it."),
      h("ul", { class: "list" }, ...state.schedules.map((schedule) => h("li", {},
        h("div", {}, h("strong", {}, schedule.name), hint(`${schedule.days.map((day) => DAYS[day]).join(", ")}, ${time(schedule.startMinute)} to ${time(schedule.endMinute)}${schedule.id === active ? ". Active now, so it cannot be changed." : ""}`)),
        h("span", { class: "row" },
          button(`edit-${schedule.id}`, "Edit", async () => { editing = schedule; await view.refresh(true); document.getElementById("schedule-name")?.focus(); }, { disabled: schedule.id === active, label: `Edit ${schedule.name}` }),
          button(`delete-${schedule.id}`, "Delete", () => { if (editing?.id === schedule.id) editing = null; return act("removeSchedule", { id: schedule.id }); }, { disabled: schedule.id === active, label: `Delete ${schedule.name}` }),
          h("input", { type: "checkbox", role: "switch", class: "switch", id: `enabled-${schedule.id}`, "aria-label": schedule.name, checked: schedule.enabled, disabled: schedule.id === active, onchange: () => act("saveSchedule", { schedule: { ...schedule, enabled: !schedule.enabled } }) })))))),
    card(editing ? "Edit focus session" : "New focus session", form),
    card("", number("default-minutes", "Default task duration in minutes", state.settings.defaultSessionMinutes, 1, 1440, (value) => update({ defaultSessionMinutes: value })))
  ];
}
