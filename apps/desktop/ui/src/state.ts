// The current state of the engine, for every window.
import * as backend from "./backend";
import type { Settings, Snapshot, Task } from "./backend";

const dark = matchMedia("(prefers-color-scheme: dark)");
let appearance: Settings["appearance"] = "system";

function paint() {
  document.documentElement.dataset.theme = appearance === "system" ? (dark.matches ? "dark" : "light") : appearance;
}
dark.addEventListener("change", paint);
paint();

/** Calls `draw` now and after every change. Returns a function that reads the state again. */
export function follow(draw: (state: Snapshot) => void): () => Promise<void> {
  let asked = 0;
  let answered = 0;
  const refresh = async () => {
    const own = ++asked;
    const state = await backend.snapshot();
    // Answers can arrive in another order. An older one never replaces a newer one.
    if (own < answered) return;
    answered = own;
    appearance = state.settings.appearance;
    paint();
    draw(state);
  };
  void backend.onChange(() => { void refresh(); });
  void refresh();
  return refresh;
}

export const currentTask = (state: Snapshot): Task | undefined => state.tasks.find(({ active, done }) => active && !done);

/** What fits into a small window: the short name of the user, or the beginning of the title. */
export function shortName({ title, summary }: Task, most = 18): string {
  const name = summary && summary.length <= most ? summary : title;
  if (name.length <= most) return name;
  // A word that ends exactly at the limit stays.
  const words = name.slice(0, most + 1).split(" ");
  const whole = words.length > 1 ? words.slice(0, -1).join(" ") : name.slice(0, most - 1);
  return `${whole.replace(/[\s,;:.]+$/, "")}…`;
}

/** Minutes and seconds, with hours only if there are any. */
export function countdown(milliseconds: number): string {
  const seconds = Math.max(0, Math.ceil(milliseconds / 1000));
  const two = (value: number) => String(value).padStart(2, "0");
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  return hours ? `${hours}:${two(minutes)}:${two(seconds % 60)}` : `${two(minutes)}:${two(seconds % 60)}`;
}
