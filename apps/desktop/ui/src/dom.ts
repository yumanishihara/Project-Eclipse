// A minimal helper to build elements. Text always becomes a text node, never markup.
type Child = Node | string | null | false | undefined;
type Attributes = Record<string, unknown>;

// The value each field was drawn with, to tell what the user typed since.
const drawn = new WeakMap<Element, string>();
// Typed in since it was drawn or saved, even if the value is the first one again.
const edited = new WeakSet<Element>();
let drawing = false;

export function h(tag: string, attributes: Attributes = {}, ...children: (Child | Child[])[]): HTMLElement {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (value === null || value === undefined || value === false) continue;
    if (name === "onchange" && typeof value === "function") {
      // Browsers also report a change when a field is removed, with what is typed so far.
      element.addEventListener("change", (event) => { if (!drawing) (value as EventListener)(event); });
    } else if (name.startsWith("on") && typeof value === "function") element.addEventListener(name.slice(2), value as EventListener);
    else if (name === "value") {
      (element as HTMLInputElement).value = String(value);
      if (tag === "input") {
        drawn.set(element, String(value));
        element.addEventListener("input", () => edited.add(element));
        element.addEventListener("change", () => edited.delete(element));
      }
    }
    else if (value === true) element.setAttribute(name, "");
    else element.setAttribute(name, String(value));
  }
  for (const child of children.flat()) if (child !== null && child !== false && child !== undefined) element.append(child);
  if (tag === "select" && attributes.value !== undefined) (element as HTMLSelectElement).value = String(attributes.value);
  return element;
}

type Field = HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;
const draftKey = (field: Field) => `${field.id} ${field.dataset.draft}`;

// Text that was put into a new field counts for the browser as unchanged, so it would not say
// "change" when the user leaves the field, and the text would not be saved.
function reportChange(field: Field): void {
  let reported = false;
  const report = () => {
    if (reported || drawing || !field.isConnected) return;
    field.dispatchEvent(new Event("change", { bubbles: true }));
  };
  field.addEventListener("change", () => { reported = true; });
  field.addEventListener("blur", report);
  field.addEventListener("keydown", (event) => { if ((event as KeyboardEvent).key === "Enter") setTimeout(report); });
}

// Replaces the content but keeps what the user is typing, the focus and open details.
export function rerender(container: HTMLElement, ...content: Child[]): void {
  const drafts = new Map<string, { value: string; checked: boolean }>();
  for (const field of container.querySelectorAll<Field>("[data-draft]")) {
    drafts.set(draftKey(field), { value: field.value, checked: (field as HTMLInputElement).checked });
  }
  const opened = new Set([...container.querySelectorAll<HTMLDetailsElement>("details[open]")].map((item) => item.id));
  const active = container.contains(document.activeElement) ? (document.activeElement as Field) : null;
  const original = active ? drawn.get(active) : undefined;
  const typed = active?.id && "value" in active && (active.value !== original || edited.has(active)) ? active.value : null;
  let selection: [number | null, number | null] | null = null;
  try { if (active) selection = [(active as HTMLInputElement).selectionStart, (active as HTMLInputElement).selectionEnd]; } catch { /* Not a text field. */ }
  // Fields for numbers do not tell their selection. All of it is selected after the Tab key.
  const whole = active instanceof HTMLInputElement && active.value !== "" && document.getSelection()?.toString() === active.value;

  drawing = true;
  container.replaceChildren(...content.filter((child): child is Node | string => Boolean(child)));
  drawing = false;

  for (const field of container.querySelectorAll<Field>("[data-draft]")) {
    const draft = drafts.get(draftKey(field));
    if (!draft) continue;
    field.value = draft.value;
    if ("checked" in field) field.checked = draft.checked;
  }
  for (const id of opened) if (id) container.querySelector(`#${CSS.escape(id)}`)?.setAttribute("open", "");
  const next = active?.id ? container.querySelector<Field>(`#${CSS.escape(active.id)}`) : null;
  if (!next) return;
  next.focus({ preventScroll: true });
  if (typed !== null && "value" in next && next.tagName !== "BUTTON") {
    next.value = typed;
    if (original !== undefined && next.dataset.draft === undefined) reportChange(next);
  }
  if (whole) (next as HTMLInputElement).select();
  else try { if (selection && "value" in next) (next as HTMLInputElement).setSelectionRange(selection[0], selection[1]); } catch { /* Not a text field. */ }
}

export function clearDrafts(form: HTMLElement): void {
  for (const field of form.querySelectorAll<Field>("[data-draft]")) {
    if (field instanceof HTMLInputElement && field.type === "checkbox") field.checked = field.defaultChecked;
    else if (field instanceof HTMLInputElement) field.value = field.defaultValue;
    else if (field instanceof HTMLSelectElement) field.selectedIndex = 0;
    else field.value = "";
  }
}

export function duration(milliseconds: number): string {
  const minutes = Math.max(0, Math.ceil(milliseconds / 60000));
  const hours = Math.floor(minutes / 60);
  return hours ? `${hours} h ${minutes % 60} min` : `${minutes} min`;
}

export const clock = (time: number) => new Date(time).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
export const errorText = (error: unknown) => (typeof error === "string" ? error : "Something went wrong. Try again.");
