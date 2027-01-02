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
  const box = h("main", { class: "session-box" },
    h("span", { class: "label" }, "Task:"),
    h("div", { class: "line" }, h("span", { class: `task${expanded ? " whole" : ""}` }, expanded ? task.title : short), arrow, timer));
  tick();
  app.replaceChildren(box);
  const { width, height } = box.getBoundingClientRect();
  void backend.resizeSession(Math.ceil(width), Math.ceil(height));
}

// The application moves the window with the cursor. The listeners are on an element that stays when
// the box is drawn again.
let moving = false;
let moved = false; // Meanwhile. The last step counts, otherwise the box would stop too early.
app.addEventListener("pointerdown", (event) => {
  if (event.button !== 0 || (event.target as Element).closest("button")) return;
  app.setPointerCapture(event.pointerId);
  void backend.dragSession([(innerWidth - event.clientX) * devicePixelRatio, (innerHeight - event.clientY) * devicePixelRatio]);
});
app.addEventListener("pointermove", (event) => {
  if (app.hasPointerCapture(event.pointerId)) void step();
});

async function step() {
  moved = true;
  if (moving) return;
  moving = true;
  while (moved) {
    moved = false;
    await backend.dragSession(null).catch(() => {});
  }
  moving = false;
}

follow((next) => { state = next; draw(); });
setInterval(tick, 250);
