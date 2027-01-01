// Covers a screen except for the taskbar while a scheduled session waits for a task. The
// operating system blurs what is behind it. There is always a way out.
import * as backend from "./backend";
import { clock, h } from "./dom";
import { follow } from "./state";

const app = document.getElementById("app")!;
const first = location.search === "?first";

follow(({ gate }) => {
  if (!first || !gate) { app.replaceChildren(); return; }
  app.replaceChildren(h("main", { class: "shade" },
    h("h1", {}, "What are you working on?"),
    h("p", {}, `A focus session is scheduled${gate.endsAt ? ` until ${clock(gate.endsAt)}` : ""}. Enter your task below.`),
    h("button", { type: "button", id: "skip", onclick: () => backend.dispatch("stopSession") }, "Skip this session")));
});
