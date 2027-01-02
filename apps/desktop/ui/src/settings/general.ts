import * as backend from "../backend";
import { h } from "../dom";
import { act, button, card, choice, chip, deleteAll, folded, gigabytes, hint, onMac, run, toggle, update, view } from "./controls";

let startsAtSignIn: boolean | null = null;
let updates: backend.Updates | null = null;
let licenses = "";

/** What is not part of the state of the engine. */
export async function load() {
  const answers = await Promise.allSettled([backend.autostart(), backend.updates()]);
  if (answers[0].status === "fulfilled") startsAtSignIn = answers[0].value;
  if (answers[1].status === "fulfilled") updates = answers[1].value;
}

export const PRIVACY = [
  "AI runs on this computer. Eclipse does not send pages, applications, tasks or results of AI to the internet.",
  "Eclipse has to work in private windows too. Without that, a focus session could not be covered completely.",
  "What you open in private windows and what Eclipse decides about it is never saved.",
  "Eclipse reads the address, title, headings and a short text sample of a page, and the name and window title of the application in front, only while a task is running. It never reads your keys, passwords or screen.",
  "At other times Eclipse sees which program is in front, to keep your blocklist and limits and to notice a browser without its extension.",
  "Known banking, health, mail and sign-in sites are private: Eclipse never reads their pages. AI compares only the name of the website with your task, such as mail.example.com, or its address if it has no name. Nothing about that is saved. Other pages with a password field are neither read nor checked.",
  "Tasks, lists, schedules, settings and anonymous codes of decisions are saved on this computer only.",
  "Eclipse uses the internet only to download a model that you choose and to look for updates. Neither contains anything about you or your use."
];

function updateParts() {
  if (!updates) return [];
  const { configured, phase, version, received, total, message } = updates;
  const call = (action: () => Promise<void>) => run(async () => { await action(); updates = await backend.updates(); await view.refresh(true); });
  if (!configured) return [hint("This build has no source for updates. New versions are installed by hand.")];
  return [
    h("div", { class: "row" }, button("check-updates", "Check for updates", () => call(backend.checkUpdates), { disabled: ["checking", "downloading"].includes(phase) }),
      phase === "available" && button("download-update", "Download update", () => call(backend.downloadUpdate), { primary: true }),
      phase === "ready" && button("install-update", "Install and restart", () => call(backend.installUpdate), { primary: true, disabled: view.state.locked || Boolean(view.state.session) })),
    phase === "checking" && chip("wait", "Checking…"),
    phase === "current" && chip("good", "Eclipse is up to date."),
    phase === "available" && chip("wait", `Version ${version} is available.`),
    phase === "downloading" && h("div", { role: "status" }, chip("wait", total ? `Downloading: ${gigabytes(received)} of ${gigabytes(total)}` : "Downloading…"), total > 0 && h("progress", { max: total, value: received, "aria-label": "Downloaded" })),
    phase === "ready" && hint(view.state.session ? `Version ${version} was downloaded and verified. It can be installed after the session.` : `Version ${version} was downloaded and verified. Settings, tasks and models stay.`),
    phase === "failed" && chip("bad", message ?? "The update did not work.")
  ];
}

export const starts = () => startsAtSignIn;
export const startToggle = () => startsAtSignIn !== null && toggle("autostart", "Launch on device sign-in", startsAtSignIn, (value) => run(async () => { startsAtSignIn = await backend.autostart(value); await view.refresh(true); }, "Saved."), { note: "Needed for schedules." });

export function general(openSetup: () => void) {
  const { settings, version, build, locked } = view.state;
  const open = (place: "helpPage" | "dataFolder") => run(() => backend.openPlace(place));
  const licenseText = h("pre", {}, licenses);
  const licensePart = h("details", { id: "licenses", ontoggle: async (event: Event) => {
    if (!licenses && (event.target as HTMLDetailsElement).open) { licenses = await backend.licenses(); licenseText.textContent = licenses; }
  } }, h("summary", {}, "Licenses"), licenseText);
  return [
    card("About", h("p", {}, `Version ${version}${build ? ` (build ${build})` : ""}`), hint("Keeps you with your task: local AI compares websites and applications with what you want to do."),
      h("div", { class: "row" }, h("button", { type: "button", class: "link", id: "help", onclick: () => open("helpPage") }, "Help"),
        h("button", { type: "button", class: "link", id: "open-setup", onclick: openSetup }, "Setup and tutorial")), licensePart,
      toggle("check-updates-automatically", "Automatically check for updates", settings.checkUpdates, (value) => update({ checkUpdates: value })),
      ...updateParts()),
    folded("privacy", "Privacy Statement", h("ul", {}, ...PRIVACY.map((text) => h("li", {}, text))),
      h("div", { class: "row" }, button("data-folder", "Open data folder", () => open("dataFolder")))),
    card("", choice("appearance", "Appearance", settings.appearance, [["system", "Match device"], ["light", "Light"], ["dark", "Dark"]], (value) => update({ appearance: value }))),
    card("",
      startToggle(),
      toggle("always-chatbar", "Always show the chatbar", settings.alwaysShowChatbar, (value) => update({ alwaysShowChatbar: value }), { note: "The chatbar then stays open instead of the chevron." }),
      toggle("session-indicator", "Show active session indicator", settings.sessionIndicator, (value) => update({ sessionIndicator: value }), { note: onMac() ? "The remaining time in the menu bar." : "The task and the remaining time in the corner of the screen." }),
      toggle("notifications", "Notifications", settings.notifications, (value) => update({ notifications: value }), { note: "Only applies to non-essential notifications." }),
      toggle("timer-with-task", "Show timer with task", settings.timerWithTask, (value) => update({ timerWithTask: value }), { note: onMac() ? "Shows the task next to the time in the menu bar." : "Only for the menu bar of macOS. On this computer the indicator always shows both." })),
    card("", choice("display", "While a page/app is checked", settings.assessingDisplay, [["none", "Show nothing"], ["indicator", "Show a small notice"], ["overlay", "Cover the page"]], (value) => update({ assessingDisplay: value }), { note: "An app cannot be covered, so a small notice is shown for it instead." })),
    card("Reset all settings", hint("Tasks, schedules, blocklist, limits, saved decisions and the AI model stay."),
      h("div", { class: "row" }, deleteAll("reset", "Reset all settings", () => act("resetSettings", {}, "The settings were reset."), locked)))
  ];
}
