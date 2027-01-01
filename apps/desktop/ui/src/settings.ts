// The settings window with its seven pages, and what Eclipse asks when it is used for the first time.
import * as backend from "./backend";
import { h, rerender } from "./dom";
import { advanced, localAi } from "./settings/ai";
import { blocking } from "./settings/blocking";
import { blocklist } from "./settings/blocklist";
import { connection } from "./settings/connection";
import { act, button, card, toast, view } from "./settings/controls";
import { focus } from "./settings/focus";
import { general, load, PRIVACY } from "./settings/general";
import { follow } from "./state";

const app = document.getElementById("app")!;
const nav = h("nav", { "aria-label": "Settings" });
const main = h("main", { class: "settings", tabindex: "-1" });
const pages: [string, string, () => (Node | string | false | null)[]][] = [
  ["general", "General", general], ["focus", "Focus Sessions", focus], ["blocklist", "Blocklist", blocklist], ["blocking", "Blocking", blocking],
  ["connection", "Connection", connection], ["ai", "Local AI", localAi], ["advanced", "Advanced", advanced]
];
let page = "general";
let shown = "";

function go(next: string) {
  if (pages.some(([id]) => id === next)) page = next;
  if (view.state) draw();
}

function welcome() {
  return h("main", { class: "welcome" },
    h("div", { class: "brand" }, h("img", { src: "/icon.svg", alt: "", width: 56, height: 56 }), "Eclipse"),
    h("h1", {}, "Stay with your task"),
    h("p", {}, "You tell Eclipse what you are working on. Until you are done, it blocks the websites and applications that do not belong to it. For that, Eclipse has to see what you use."),
    h("h2", {}, "What you agree to"),
    h("ul", {}, ...PRIVACY.map((text) => h("li", {}, text))),
    h("p", {}, "Eclipse starts when you sign in and keeps browsers minimized that do not have its extension. You can change the start in the settings, end a session at any time and then quit Eclipse."),
    h("div", { class: "row" },
      button("agree", "Agree and continue", async () => { if (await act("finishOnboarding", { consent: true })) { await load(); await view.refresh(true); } }, { primary: true }),
      button("decline", "Quit Eclipse", backend.quit)));
}

/** What is still missing before Eclipse can do its work. */
function missing() {
  const { browsers, browserConnections, settings } = view.state;
  const browser = !browserConnections && !browsers.some(({ state }) => state === "disconnected" || state === "connected");
  if (!browser && settings.model.modelPath) return null;
  return card("Two steps are left before Eclipse works".replace("Two steps are", browser && !settings.model.modelPath ? "Two steps are" : "One step is"),
    h("div", { class: "row" }, browser && button("step-browser", "Connect a browser", () => go("connection"), { primary: true }),
      !settings.model.modelPath && button("step-model", "Choose an AI model", () => go("ai"), { primary: true })));
}

function draw(force = false) {
  const { state } = view;
  // Memory and time change constantly. They alone do not rebuild the page.
  const { now: _now, memory: _memory, ...relevant } = state;
  const key = page + JSON.stringify(relevant);
  if (!force && key === shown) return;
  const moved = !shown.startsWith(page);
  shown = key;
  if (!state.onboarded) { app.replaceChildren(welcome(), toast); return; }
  if (!app.contains(main)) app.replaceChildren(nav, main, toast);
  rerender(nav, h("div", { class: "brand" }, h("img", { src: "/icon.svg", alt: "", width: 34, height: 34 }), "Eclipse"),
    ...pages.map(([id, title]) => h("button", { type: "button", id: `nav-${id}`, "aria-current": id === page && "page", onclick: () => go(id) }, title)));
  const [, title, build] = pages.find(([id]) => id === page)!;
  rerender(main, h("h1", {}, title),
    state.notice && h("section", { class: "card notice" }, h("p", {}, state.notice), h("div", { class: "row" }, button("dismiss", "Dismiss", () => act("dismissNotice")))),
    page === "general" && missing(),
    state.locked && ["general", "focus", "blocklist", "blocking", "ai", "advanced"].includes(page) && h("p", { class: "hint", id: "locked" }, "A focus session is running. What would weaken it can be changed afterwards."),
    ...build());
  if (moved) main.scrollTop = 0;
}

const refresh = follow((state) => { view.state = state; draw(forced); forced = false; });
let forced = false;
view.refresh = async (force = false) => { forced ||= force; await refresh(); };

void backend.onSettingsPage(() => { void backend.settingsPage().then(go); });
void backend.settingsPage().then(go).catch(() => {});
const reload = () => { void load().then(() => view.refresh(true)); };
reload();
void backend.onUpdates(reload);
// Time used, downloads of updates and the time of a browser change without an event.
setInterval(() => { if (page === "general" || page === "connection" || (page === "blocklist" && view.state?.limits.length)) reload(); }, 15000);
