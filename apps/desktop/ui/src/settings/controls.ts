// What all pages of the settings are made of.
import * as backend from "../backend";
import type { Snapshot } from "../backend";
import { errorText, h } from "../dom";

type Content = Parameters<typeof h>[2][];

/** The state that is shown. Every page reads it from here. */
export const view: { state: Snapshot; refresh: (force?: boolean) => Promise<void> } = { state: undefined as unknown as Snapshot, refresh: async () => {} };
export const toast = h("p", { class: "toast", role: "status", hidden: true });
let timer = 0;

export function say(text: string, bad = false) {
  toast.textContent = text;
  toast.classList.toggle("bad", bad);
  toast.hidden = false;
  clearTimeout(timer);
  timer = window.setTimeout(() => { toast.hidden = true; }, bad ? 9000 : 2500);
}

export async function run(action: () => Promise<unknown>, done?: string): Promise<boolean> {
  try {
    await action();
    await view.refresh();
    if (done) say(done);
    return true;
  } catch (problem) {
    say(errorText(problem), true);
    await view.refresh(true); // Shows the real values again.
    return false;
  }
}

export const act = (type: string, values = {}, done?: string) => run(() => backend.dispatch(type, values), done);
export const update = (patch: object) => act("updateSettings", { patch }, "Saved.");
export const onMac = () => view.state.platform === "macos";

export const card = (title: string, ...content: Content) => h("section", { class: "card" }, title && h("h2", {}, title), ...content);
export const folded = (id: string, title: string, ...content: Content) => h("details", { class: "card", id }, h("summary", {}, title), ...content);
export const hint = (text: string) => h("p", { class: "hint" }, text);
export const chip = (tone: string, text: string) => h("p", { class: "chip", "data-tone": tone }, text);
export const button = (id: string, text: string, onclick: () => unknown, { primary = false, disabled = false, label = "" } = {}) =>
  h("button", { type: "button", id, class: primary && "primary", disabled, "aria-label": label || null, onclick }, text);

export function toggle(id: string, label: string, checked: boolean, change: (value: boolean) => unknown, { note = "", disabled = false } = {}) {
  return h("div", { class: "setting" }, h("div", {}, h("label", { for: id }, label), note && h("p", { class: "hint", id: `${id}-note` }, note)),
    h("input", { type: "checkbox", role: "switch", class: "switch", id, checked, disabled, "aria-describedby": note && `${id}-note`, onchange: (event: Event) => change((event.target as HTMLInputElement).checked) }));
}

/** An empty field means "Automatic" if that is possible. */
export function number(id: string, label: string, value: number | null, min: number, max: number, change: (value: number | null) => unknown, { note = "", optional = false, disabled = false } = {}) {
  return h("div", { class: "setting" }, h("div", {}, h("label", { for: id }, label), note && hint(note)),
    h("input", { type: "number", id, min, max, disabled, value: value ?? "", placeholder: optional && "Automatic", onchange: (event: Event) => {
      const field = event.target as HTMLInputElement;
      if (field.value === "" && optional && !field.validity.badInput) return change(null);
      if (field.value === "" || !field.checkValidity()) {
        say(`Enter a whole number from ${min} to ${max}.`, true);
        field.value = String(value ?? "");
        return;
      }
      change(field.valueAsNumber);
    } }));
}

export function choice(id: string, label: string, value: string, options: [string, string][], change: (value: string) => unknown, { note = "", disabled = false } = {}) {
  return h("div", { class: "setting" }, h("div", {}, h("label", { for: id }, label), note && hint(note)),
    h("select", { id, value, disabled, onchange: (event: Event) => change((event.target as HTMLSelectElement).value) }, ...options.map(([key, text]) => h("option", { value: key }, text))));
}

/** Buttons that were clicked once, and until when. Kept here, because the page can be drawn again in between. */
const asked = new Map<string, number>();

/** Deleting everything needs a second click. */
export function deleteAll(id: string, text: string, action: () => unknown, disabled = false) {
  const show = () => {
    const left = (asked.get(id) ?? 0) - Date.now();
    element.textContent = left > 0 ? "Click again to confirm" : text;
    if (left > 0) setTimeout(() => { if (element.isConnected) show(); }, left + 10);
  };
  const element = button(id, text, () => {
    const sure = (asked.get(id) ?? 0) > Date.now();
    if (sure) asked.delete(id);
    else asked.set(id, Date.now() + 4000);
    show();
    return sure ? action() : undefined;
  }, { disabled });
  show();
  return element;
}

export const gigabytes = (bytes: number) => `${(bytes / 1e9).toFixed(1)} GB`;
export const gib = (mib: number) => `${(mib / 1024).toFixed(1)} GB`;
export const day = (time: number) => new Date(time).toLocaleDateString([], { dateStyle: "medium" });
