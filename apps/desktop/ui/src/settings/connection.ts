import * as backend from "../backend";
import { clock, duration, h } from "../dom";
import { act, button, card, chip, folded, hint, onMac, run, view } from "./controls";

export const STATES: Record<backend.BrowserState, [string, string]> = {
  connected: ["good", "Connected"], disconnected: ["wait", "Installed but disconnected"], notInstalled: ["bad", "Not installed"],
  incomplete: ["bad", "Incomplete"], unsupported: ["bad", "Not supported"]
};

/** What an instruction is about. The setup draws a picture of it. */
export type Frame = "folder" | "address" | "developer" | "load" | "details" | "private" | "other";

export function steps({ firefox, name, extensionsPage, privateName, state }: backend.Browser): [Frame, string][] {
  if (state === "incomplete") {
    return firefox ? [["address", "Open Firefox and enter about:addons in the address bar."], ["details", "Choose Eclipse."], ["private", "Allow “Run in Private Windows”."]]
      : [["address", `Open ${name} and enter ${extensionsPage} in the address bar.`], ["details", "Choose “Details” for Eclipse."], ["private", `Turn on the switch that allows the extension in ${privateName} windows.`]];
  }
  if (state === "unsupported") return [["other", `Use ${name} to get one of these browsers: Chrome, Edge, Firefox, Brave, Opera or Vivaldi.`], ["other", "Start it. Eclipse finds it within a minute and shows it here."]];
  if (firefox) {
    return [["folder", "A folder opens. Keep it open."], ["address", `Open Firefox and enter ${extensionsPage} in the address bar.`], ["load", "Choose “Load Temporary Add-on” and select the file manifest.json in that folder."],
      ["private", "Enter about:addons, choose Eclipse, allow it on all websites and allow “Run in Private Windows”."]];
  }
  return [["folder", onMac() ? "Finder shows the folder “chrome-extension”." : "A folder opens. Keep it open."], ["address", `Open ${name} and enter ${extensionsPage} in the address bar.`], ["developer", "Turn on Developer mode."],
    ["load", onMac() ? "Drag the folder “chrome-extension” from Finder onto that page." : "Choose “Load unpacked” and select that folder."],
    ["private", `Choose “Details” for Eclipse and allow it in ${privateName} windows.`]];
}

/** Lets the user work in the browser for a while, and shows what has to be installed there. */
export const beginSetUp = ({ id, name, firefox, state }: backend.Browser, begun?: () => void) => run(async () => {
  await backend.dispatch("setUpBrowser", { id });
  begun?.();
  if (state === "notInstalled" || state === "disconnected") await backend.openPlace(firefox ? "firefoxFolder" : "extensionFolder");
}, `${name} can be used for 10 minutes.`);

export const FIREFOX_FORGETS = "Firefox removes a temporary add-on when it is closed. A permanent one has to be signed by Mozilla.";

function browserCard(browser: backend.Browser) {
  const { id, name, firefox, state, restricted, setupSeconds, passesLeft, passesAgain, privateName } = browser;
  const [tone, text] = STATES[state];
  const needsExtension = state === "notInstalled" || state === "disconnected";
  const label = { notInstalled: "Install extension", disconnected: "Reinstall extension", incomplete: `Allow ${privateName} windows`, unsupported: "Open for 10 minutes", connected: "" }[state];
  const begin = () => beginSetUp(browser, () => document.getElementById(`steps-${id}`)?.setAttribute("open", ""));
  const note = {
    connected: null,
    disconnected: "The extension does not answer at the moment. That is normal while the browser is closed. If it stays that way for 2 minutes while you use it, the browser is restricted.",
    notInstalled: "Websites here cannot be covered, so Eclipse keeps this browser minimized until the extension is installed.",
    incomplete: `Eclipse cannot check ${privateName} windows, so it keeps this browser minimized until you allow that.`,
    unsupported: "Eclipse has no extension for this browser and keeps it minimized."
  }[state];
  return card(name, chip(tone, text), note && hint(note),
    setupSeconds !== null && chip("wait", `Open for ${duration(setupSeconds * 1000)}. Once everything works, it stays open.`),
    state !== "connected" && h("details", { id: `steps-${id}`, open: setupSeconds !== null }, h("summary", {}, "What to do"), h("ol", {}, ...steps(browser).map(([, step]) => h("li", {}, step))),
      firefox && needsExtension && hint(FIREFOX_FORGETS)),
    state !== "connected" && h("div", { class: "row" },
      button(`set-up-${id}`, label, begin, { primary: true, disabled: passesLeft === 0 && setupSeconds === null }),
      restricted && hint(passesLeft ? `Opens it for 10 minutes. ${passesLeft} of 3 left.` : `Possible again on ${new Date(passesAgain ?? 0).toLocaleDateString()} at ${clock(passesAgain ?? 0)}.`)));
}

/** The one permission of macOS that Eclipse asks for. */
export const titlePermission = () => card("Permission of macOS", chip("wait", "Window titles cannot be read yet"),
  hint("Allow Eclipse in System Settings under Privacy & Security, Accessibility. If it is already there, for example after an update, remove it with “−” and allow it again. Until then, AI knows only the names of applications."),
  h("div", { class: "row" }, button("title-access", "Ask for permission", () => run(() => backend.askForTitleAccess())), button("permission-page", "Open System Settings", () => run(() => backend.openPlace("permissionPage")))));

export const repair = () => card("", h("div", { class: "setting" }, hint("A browser does not connect although the extension is installed?"), button("repair", "Repair connections", () => run(backend.repairConnection, "Browsers will connect within a minute."))));

export function connection() {
  const { browsers, extensionId, settings } = view.state;
  const id = h("input", { id: "extension-id", maxlength: 32, spellcheck: "false", "aria-label": "Extension ID", "data-draft": true }) as HTMLInputElement;
  return [
    hint("Eclipse needs its extension in each browser. Browsers do not let a program install one by itself, so a few steps are yours."),
    !view.state.titleAccess && titlePermission(),
    ...browsers.map(browserCard),
    browsers.length === 0 && card("", hint("No browser was found yet.")),
    repair(),
    folded("other-ids", "Other extension IDs", hint(`Only for development copies. The extension has the ID ${extensionId}. Every other one that you add here can read your rules and ask for checks.`),
      h("form", { class: "row", onsubmit: async (event: Event) => { event.preventDefault(); if (await act("addExtensionId", { id: id.value }, "Added.")) (document.getElementById(id.id) as HTMLInputElement).value = ""; } }, id, h("button", { type: "submit" }, "Add")),
      h("ul", { class: "list" }, ...settings.extraExtensionIds.map((entry) => h("li", {}, h("span", {}, entry), button(`remove-id-${entry}`, "Remove", () => act("removeExtensionId", { id: entry }))))))
  ];
}
