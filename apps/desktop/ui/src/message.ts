// The box in the middle of the screen: a check is running, or its result.
import * as backend from "./backend";
import { h } from "./dom";
import { icon } from "./icons";
import { follow } from "./state";

const app = document.getElementById("app")!;

async function draw() {
  const message = await backend.message();
  if (!message) { app.replaceChildren(); return; }
  const { kind, text } = message;
  const [title, picture] = { loading: ["Loading…", icon("ring", 2.4)], accepted: ["Accepted!", icon("check", 3)], rejected: ["Rejected!", icon("cross", 3)], quit: ["Session active", icon("cross", 3)] }[kind] as [string, SVGSVGElement];
  app.replaceChildren(h("button", { type: "button", class: `message ${kind}`, role: ["rejected", "quit"].includes(kind) ? "alert" : "status", title: kind === "loading" ? null : "Dismiss",
    onclick: () => { if (kind !== "loading") void backend.showMessage(null); } }, picture, h("strong", {}, title), text && h("span", {}, text)));
}

follow(() => {}); // Only for the appearance.
void backend.onMessage(() => { void draw(); });
void draw();
