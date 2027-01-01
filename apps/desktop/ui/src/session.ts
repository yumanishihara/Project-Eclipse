// The task and its remaining time in a corner of the screen.
import * as backend from "./backend";
import type { Snapshot } from "./backend";
import { h } from "./dom";
import { icon } from "./icons";
import { countdown, currentTask, follow, shortName } from "./state";

const app = document.getElementById("app")!;
let expanded = false;
let end = 0;
let state: Snapshot;

const timer = h("span", { class: "timer", role: "timer" });

function tick() {
  const left = end - Date.now();
  timer.textContent = countdown(left);
  timer.classList.toggle("last", left < 10_000);
}

function draw() {
  const task = currentTask(state);
  if (!state.session || !task) { app.replaceChildren(); return; }
  end = state.session.endsAt ?? 0;
  const short = shortName(task);
  const arrow = short !== task.title && h("button", { type: "button", id: "expand", class: "plain", "aria-expanded": String(expanded), "aria-label": expanded ? "Show the short name" : "Show the whole task",
    onclick: () => { expanded = !expanded; draw(); } }, icon(expanded ? "left" : "right"));
  const box = h("main", { class: "session-box", "data-tauri-drag-region": true },
    h("span", { class: "label", "data-tauri-drag-region": true }, "Task:"),
    h("div", { class: "line", "data-tauri-drag-region": true }, h("span", { class: `task${expanded ? " whole" : ""}`, "data-tauri-drag-region": true }, expanded ? task.title : short), arrow, timer));
  tick();
  app.replaceChildren(box);
  const { width, height } = box.getBoundingClientRect();
  void backend.resizeSession(Math.ceil(width), Math.ceil(height));
}

follow((next) => { state = next; draw(); });
setInterval(tick, 250);
