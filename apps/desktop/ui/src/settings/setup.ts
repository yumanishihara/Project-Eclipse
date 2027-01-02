// The setup that opens when Eclipse is used for the first time, and again from the settings. What
// is done is looked up in the state of the engine, so nothing has to be confirmed twice. This file
// and everything it draws is loaded only when it is needed, and ends with the window.
import * as backend from "../backend";
import type { Browser, CatalogModel, SetupStep, Snapshot } from "../backend";
import { h, rerender } from "../dom";
import { icon } from "../icons";
import { aiStatus } from "../status";
import { catalog, FITS, progress } from "./ai";
import { beginSetUp, FIREFOX_FORGETS, repair, STATES, steps, titlePermission } from "./connection";
import { act, button, card, chip, folded, gib, gigabytes, hint, onMac, run, say, toast, view } from "./controls";
import { load, PRIVACY, starts, startToggle } from "./general";
import { PLANS, startPractice, stopPractice } from "./practice";
import * as scenes from "./scenes";
import "./setup.css";

type Content = (Node | string | false | null | undefined)[];
interface Step { id: SetupStep; title: string; heading: string; optional?: boolean; done: (state: Snapshot) => boolean; body: () => Content; picture: () => [string, () => SVGElement] | null }

const covered = ({ state }: Browser) => state === "connected" || state === "disconnected";
const hasBrowser = ({ browsers, browserConnections }: Snapshot) => browsers.some(covered) || (browsers.length === 0 && browserConnections > 0);
const hasModel = ({ settings, modelTest }: Snapshot) => settings.model.modelPath !== null && modelTest?.state === "passed";
const hasLearned = ({ setup }: Snapshot) => PLANS.every(({ id }) => setup.learned.includes(id));
const hasPermissions = ({ titleAccess }: Snapshot) => titleAccess && starts() !== false;

let at: SetupStep | null = null;
let chosen = "";
/** The instruction that the picture shows. */
let looked = 0;
let lesson = 0;
let file: backend.SetupFile | null = null;
let fileDeleted = false;
let leave: () => void = () => {};

// ----- The steps -----

const welcome = (): Content => [
  h("p", {}, "You tell Eclipse what you are working on. Until you are done, AI on this computer compares the websites and applications you open with your task and blocks what does not belong to it. For that, Eclipse has to see what you use."),
  card("What you agree to", h("ul", {}, ...PRIVACY.map((text) => h("li", {}, text)))),
  hint("Eclipse starts when you sign in and keeps browsers minimized that do not have its extension. You can change the start in the settings, end a session at any time and then quit Eclipse."),
  !view.state.onboarded && hint("The next steps take a few minutes: the browser extension, the AI model and a short tutorial. You can stop at any time and continue later.")
];

const pickBrowser = () => {
  const { browsers } = view.state;
  return browsers.find(({ id }) => id === chosen) ?? browsers.find((browser) => !covered(browser) && browser.state !== "unsupported") ?? browsers.find(({ state }) => state !== "unsupported") ?? browsers[0];
};

async function copy(text: string) {
  try { await navigator.clipboard.writeText(text); say("Copied. Paste it into the address bar."); } catch { say(`Enter this in the address bar: ${text}`); }
}

function browserStep(): Content {
  const { browsers } = view.state;
  const browser = pickBrowser();
  const intro = h("p", {}, "The extension lets Eclipse see and cover pages. Browsers do not let a program install one by itself, so a few clicks are yours. Each browser that you use needs it.");
  if (!browser) return [intro, card("", hint("No browser was found yet. Eclipse works with Chrome, Edge, Firefox, Brave, Opera and Vivaldi. Install one of them and start it: Eclipse finds it within a minute."))];
  const { id, name, state, firefox, privateName, extensionsPage, setupSeconds, passesLeft } = browser;
  const list = steps(browser);
  const address = state === "incomplete" && firefox ? "about:addons" : extensionsPage;
  const begun = setupSeconds !== null || !browser.restricted;
  const notes: Record<Browser["state"], string> = {
    connected: `Websites in ${name} are covered, also in ${privateName} windows. Pages that were open before have to be reloaded once.`,
    disconnected: "The extension worked before and does not answer now. That is normal while the browser is closed.",
    notInstalled: "Press the button first. It opens the folder with the extension and keeps the browser usable for 10 minutes. This page notices by itself when the extension answers.",
    incomplete: `The extension works, but not yet in ${privateName} windows. Without them a focus session could not be covered, so Eclipse keeps this browser minimized until you allow it.`,
    unsupported: "Eclipse has no extension for this browser and keeps it minimized. Use another one of the list above, or get one with this browser."
  };
  const label = { connected: "", disconnected: "Install it again", notInstalled: "Begin", incomplete: "Open it for 10 minutes", unsupported: "Open it for 10 minutes" }[state];
  return [intro,
    browsers.length > 1 && h("div", { class: "pick", role: "group", "aria-label": "Browsers" }, ...browsers.map((other) =>
      h("button", { type: "button", id: `pick-${other.id}`, "aria-pressed": String(other.id === id), onclick: () => { chosen = other.id; looked = 0; draw(true); } }, h("span", { class: "chip", "data-tone": STATES[other.state][0] }, other.name)))),
    card(name, chip(...STATES[state]), hint(notes[state]),
      state !== "connected" && h("div", { class: "row" },
        button("begin-browser", label, () => beginSetUp(browser, () => { looked = 0; }), { primary: true, disabled: passesLeft === 0 && setupSeconds === null }),
        state !== "unsupported" && button("copy-address", `Copy ${address}`, () => copy(address)),
        setupSeconds !== null && chip("wait", "Open for a few minutes")),
      state !== "connected" && h("ol", { class: "frames" }, ...list.map(([, text], index) => h("li", {},
        h("button", { type: "button", id: `frame-${index}`, "aria-pressed": String(index === looked), onclick: () => { looked = index; draw(true); } }, text)))),
      state !== "connected" && !begun && passesLeft === 0 && hint("This browser was opened three times already. You find the next possible time in the settings under Connection."),
      firefox && state !== "connected" && hint(FIREFOX_FORGETS)),
    folded("browser-help", "It does not work", h("ul", {},
      h("li", {}, "The folder has to stay where it is. The browser loads the extension from there."),
      h("li", {}, "After “Load unpacked”, Eclipse has to be in the list of extensions and switched on."),
      h("li", {}, "Allow the extension on all websites if the browser asks. Without that it cannot see pages."),
      h("li", {}, "Close the browser completely and start it again."),
      h("li", {}, "A browser of a company or school may not allow extensions. Use another browser then.")), repair(),
      h("div", {}, h("button", { type: "button", class: "link", id: "setup-help", onclick: () => run(() => backend.openPlace("helpPage")) }, "Open the guide")))
  ];
}

const permissionStep = (): Content => [
  h("p", {}, onMac() ? "macOS asks before a program may read the titles of windows. With the title, AI can tell a report from a game in the same program."
    : "Windows needs no permission for Eclipse. It runs with your ordinary rights, sees which program is in front, and never asks for an administrator."),
  onMac() && (view.state.titleAccess ? card("Window titles", chip("good", "Allowed")) : titlePermission()),
  onMac() && hint("This is recommended, but not necessary. Eclipse notices by itself when you allow it. It never reads your keys or your screen."),
  card("", startToggle() || hint("The start at sign-in cannot be read on this computer."), onMac() && hint("macOS may say that Eclipse was added to the login items. You find it in System Settings under General, Login Items."))
];

/** The approved recommendation, or the best one that runs here. Small models are never proposed. */
const proposal = (models: CatalogModel[]) => models.find(({ recommended, fit }) => recommended && fit !== "no") ?? models.find(({ alternative }) => alternative);

function modelStep(): Content {
  const { models, download, modelTest, settings, memory, ai, locked } = view.state;
  const checked = models.some(({ fit }) => fit !== null);
  const used = models.find(({ selected }) => selected);
  const best = proposal(models);
  const path = settings.model.modelPath;
  const loading = download !== null;
  const offer = !path && !loading;
  const reason = best && `${best.correct} of ${best.decisions} decisions were right in our evaluation${best.testedInEclipse ? "" : ", which used another program"}. Download: ${gigabytes(best.megabytes * 1e6)}. ${best.fit ? `${FITS[best.fit]}.` : ""}`;
  return [
    h("p", {}, "The model decides whether a page fits your task. It runs only on this computer and is in the memory only while a session needs it. Without a model, only your blocklist works."),
    !checked && chip("wait", "Checking your hardware…"),
    checked && hint(`This computer has ${gib(memory.ramTotalMib)} of RAM${view.state.gpus.length ? ` and ${view.state.gpus.join("; ")}` : " and no GPU that Eclipse can use"}.`),
    checked && offer && best && card(best.name, chip("good", best.recommended ? "Recommended" : "Best for this computer"), hint(reason!), best.caution && hint(best.caution),
      best.fit === "cpu" && hint("On the processor alone, an answer can take several seconds."),
      h("div", { class: "row" }, best.installed ? button("setup-use", "Use this model", () => act("useModel", { key: best.key }), { primary: true })
        : button("setup-download", best.partialBytes ? "Continue the download" : "Download", () => act("downloadModel", { key: best.key }), { primary: true }))),
    checked && offer && !best && card("No model fits this computer well", hint("The models that were reliable in our evaluation need more memory than this computer has. You can use Eclipse with your blocklist only. Smaller models are in the list below, but they let many unrelated pages through.")),
    loading && card(models.find(({ key }) => key === download.key)?.name ?? "Download", progress(download), hint("You can go on meanwhile. The file is checked before it is used, and an interrupted download continues later."),
      h("div", { class: "row" }, download.phase === "failed" ? button("setup-retry-download", "Continue the download", () => act("downloadModel", { key: download.key }), { primary: true }) : button("setup-stop", "Stop", () => act("stopDownload")))),
    path && card(used?.name ?? ai.model?.name ?? "Your own model", used?.caution && hint(used.caution), !used && hint("This file was not part of our evaluation, so nobody knows how good its decisions are."),
      modelTest === null && hint("The file is complete. Now Eclipse starts the model once and asks it a question, to be sure that it works here."),
      modelTest?.state === "running" && h("div", { role: "status" }, chip("wait", ai.phase === "ready" ? "The model is loaded. Waiting for its answer…" : "Starting the model…"), hint("The first start can take a few minutes on a slow disk.")),
      modelTest?.state === "passed" && h("div", { role: "status" }, chip("good", "The model works"), hint("It was started and gave an answer. It leaves the memory again after a short while.")),
      modelTest?.state === "failed" && h("div", { role: "alert" }, chip("bad", "The model does not work yet"), hint(modelTest.message), hint("Close other programs that need much memory, or choose another model below. The settings under Local AI have more options.")),
      modelTest?.state !== "running" && h("div", { class: "row" }, button("test-model", modelTest ? "Test again" : "Test the model", () => act("testModel"), { primary: modelTest?.state !== "passed", disabled: locked }))),
    h("div", { class: "card" }, catalog(false, "Choose another model"))
  ];
}

const practice = h("div", { class: "practice" });

function tutorialStep(): Content {
  const { learned } = view.state.setup;
  return [
    h("p", {}, "Try Eclipse here. ", h("strong", {}, "This is only a practice screen: nothing begins, and nothing is saved.")),
    h("div", { class: "pick", role: "group", "aria-label": "Lessons" }, ...PLANS.map(({ id, title }, index) =>
      h("button", { type: "button", id: `lesson-${id}`, "aria-pressed": String(index === lesson), onclick: () => teach(index) }, learned.includes(id) && icon("check", 3), title))),
    practice,
    h("div", { class: "row" }, button("repeat-lesson", "Repeat", () => teach(lesson)), lesson < PLANS.length - 1 && button("next-lesson", "Next lesson", () => teach(lesson + 1), { primary: learned.includes(PLANS[lesson]!.id) }))
  ];
}

function teach(index: number) {
  lesson = index;
  startPractice(practice, PLANS[index]!.id, (id) => { void act("learn", { lesson: id }); });
  draw(true);
  practice.scrollIntoView({ block: "nearest" });
}

/** What full enforcement needs. Everything else only helps. */
const isReady = (state: Snapshot) => state.onboarded && hasBrowser(state) && hasModel(state);

function finishStep(): Content {
  const { state } = view;
  const open = state.browsers.filter((browser) => !covered(browser));
  const fits = state.settings.model.modelPath ? aiStatus(state) : null;
  const rows: [string, string, string, SetupStep][] = [
    ["good", "Agreement", "You agreed to what Eclipse sees.", "welcome"],
    [hasBrowser(state) ? "good" : "bad", "Browser extension", hasBrowser(state) ? `${state.browsers.filter(covered).map(({ name }) => name).join(", ") || "A browser"} is covered.` : "No browser has the extension. Websites cannot be blocked.", "browser"],
    ...open.map(({ name, state: found }): [string, string, string, SetupStep] => ["wait", name, found === "unsupported" ? "Eclipse has no extension for it and keeps it minimized." : found === "incomplete" ? "Private windows are not allowed yet. Eclipse keeps it minimized." : "It has no extension. Eclipse keeps it minimized.", "browser"]),
    ...(onMac() ? [[state.titleAccess ? "good" : "wait", "Window titles", state.titleAccess ? "Allowed." : "Not allowed. AI knows only the names of applications.", "permissions"] as [string, string, string, SetupStep]] : []),
    [starts() === false ? "wait" : "good", "Start at sign-in", starts() === false ? "Off. Schedules work only while Eclipse runs." : "On.", "permissions"],
    [hasModel(state) ? "good" : "bad", "AI model", hasModel(state) ? "It was started and gave an answer." : !fits ? "There is no model. Only your blocklist works." : state.modelTest?.state === "failed" ? "It does not work yet." : "It was not tested yet.", "model"],
    [hasLearned(state) ? "good" : "wait", "Tutorial", hasLearned(state) ? "Finished." : `${state.setup.learned.length} of ${PLANS.length} lessons. You can repeat it at any time.`, "tutorial"]
  ];
  return [
    h("p", { id: "verdict" }, isReady(state) ? "Eclipse is ready. Declare a task in the chatbar, and your first focus session begins." : "You can begin, but Eclipse cannot block everything yet. What is missing is marked red. You find the setup again in the settings under General."),
    h("ul", { class: "card list summary" }, ...rows.map(([tone, title, text, step]) => h("li", {}, h("div", {}, h("p", { class: "chip", "data-tone": tone }, h("strong", {}, title)), hint(text)),
      tone !== "good" && button(`fix-${step}-${title}`.replaceAll(" ", "-"), "Go to step", () => go(step), { label: `Go to step: ${title}` })))),
    file && card("The downloaded setup file", hint(`Eclipse was installed from “${file.name}” in ${file.folder}${file.bytes ? ` (${gigabytes(file.bytes)})` : ""}. It is not needed any more. Nothing else in this folder is touched.`),
      h("div", { class: "row" }, button("delete-setup-file", "Delete this file", async () => {
        if (await run(backend.deleteSetupFile)) { file = null; fileDeleted = true; await view.refresh(true); }
      }))),
    fileDeleted && chip("good", "The setup file was deleted.")
  ];
}

const STEPS: Step[] = [
  { id: "welcome", title: "Welcome", heading: "Stay with your task", done: ({ onboarded }) => onboarded, body: welcome, picture: () => ["welcome", scenes.welcome] },
  { id: "browser", title: "Browser", heading: "Connect your browser", done: hasBrowser, body: browserStep, picture: () => {
    const browser = pickBrowser();
    if (!browser || browser.state === "connected") return ["connected", () => scenes.finish(Boolean(browser))];
    const [kind, text] = steps(browser)[looked] ?? steps(browser)[0]!;
    return [`${browser.id} ${browser.state} ${kind}`, () => scenes.browser(kind, browser, text)];
  } },
  { id: "permissions", title: "Permissions", heading: "Permissions", optional: true, done: hasPermissions, body: permissionStep, picture: () => ["permissions", scenes.permissions] },
  { id: "model", title: "AI model", heading: "Choose the AI model", done: hasModel, body: modelStep, picture: () => ["model", scenes.model] },
  { id: "tutorial", title: "Tutorial", heading: "Try it out", optional: true, done: hasLearned, body: tutorialStep, picture: () => null },
  { id: "finish", title: "Finish", heading: "You are all set", done: ({ setup }) => setup.finished, body: finishStep, picture: () => { const ready = isReady(view.state); return [`finish ${ready}`, () => scenes.finish(ready)]; } }
];

// ----- The frame around them -----

const rail = h("nav", { class: "rail", "aria-label": "Steps of the setup" });
const heading = h("h1", { tabindex: "-1" });
const count = h("p", { class: "hint" });
const picture = h("div", { class: "picture" });
let body = h("div", { class: "body" });
const foot = h("div", { class: "foot" });
const main = h("main", { class: "stage" }, count, heading, picture, body);
const frame = h("div", { class: "setup" }, rail, h("div", { class: "right" }, main, foot));
let pictured = "";
let shown = "";

function go(step: SetupStep) {
  if (at === "tutorial") stopPractice();
  at = step;
  looked = 0;
  // A new element, so that it slides in.
  const next = h("div", { class: "body" });
  body.replaceWith(next);
  body = next;
  if (step === "model" && view.state.models.some(({ fit }) => fit === null)) void act("checkHardware");
  if (step === "permissions" || step === "finish") void load().then(() => draw(true));
  if (step === "finish") void backend.setupFile().then((found) => { file = found; draw(true); }).catch(() => {});
  if (!view.state.setup.finished && view.state.onboarded) void act("setupAt", { step });
  if (step === "tutorial") teach(Math.max(0, PLANS.findIndex(({ id }) => !view.state.setup.learned.includes(id))));
  draw(true);
  main.scrollTop = 0;
  heading.focus({ preventScroll: true });
}

/** Where to begin: where the user was, or at the next step that is left. */
function first(state: Snapshot): SetupStep {
  if (!state.onboarded) return "welcome";
  const from = state.setup.finished ? 1 : Math.max(1, STEPS.findIndex(({ id }) => id === state.setup.step));
  const left = STEPS.slice(from).find(({ done }) => !done(state));
  return left?.id ?? (state.setup.finished ? "browser" : "finish");
}

export function open(app: HTMLElement, close: () => void) {
  leave = close;
  file = null;
  fileDeleted = false;
  pictured = shown = "";
  app.replaceChildren(frame, toast);
  void load().then(() => { go(first(view.state)); });
}

/** Ends everything that could still run while the settings stay open. */
export function close() {
  stopPractice();
  at = null;
  picture.replaceChildren();
}

function footer(step: Step, index: number): Content {
  const { onboarded, setup } = view.state;
  const next = STEPS[index + 1];
  if (!onboarded) {
    return [button("decline", "Quit Eclipse", backend.quit), h("span", { class: "grow" }),
      button("agree", "Agree and continue", async () => { if (await act("finishOnboarding", { consent: true })) { await load(); go("browser"); } }, { primary: true })];
  }
  return [
    index > 0 && button("back", "Back", () => go(STEPS[index - 1]!.id)),
    setup.finished ? button("close-setup", "Close", leave) : button("later", "Finish later", async () => { if (await act("postponeSetup")) leave(); }),
    h("span", { class: "grow" }),
    next ? button("continue", step.done(view.state) ? "Continue" : "Skip for now", () => go(next.id), { primary: step.done(view.state) })
      : button("begin", setup.finished ? "Open the chatbar" : "Begin using Eclipse", () => run(backend.beginUsing), { primary: true })
  ];
}

export function draw(force = false) {
  if (!at) return;
  const { state } = view;
  // Memory and time change constantly. They alone do not draw anything.
  const { now: _now, memory: _memory, ...relevant } = state;
  const key = at + JSON.stringify(relevant);
  if (!force && key === shown) return;
  shown = key;
  const index = STEPS.findIndex(({ id }) => id === at);
  const step = STEPS[index]!;
  rerender(rail, h("div", { class: "brand" }, h("img", { src: "/icon.svg", alt: "", width: 34, height: 34 }), "Eclipse"),
    h("ol", {}, ...STEPS.map(({ id, title, optional, done }, number) => {
      const finished = done(state);
      return h("li", { class: finished ? "done" : "" }, h("button", { type: "button", id: `step-${id}`, "aria-current": id === at && "step", disabled: !state.onboarded && id !== "welcome", onclick: () => go(id) },
        h("span", { class: "mark" }, finished ? icon("check", 3.5) : String(number + 1)), h("span", {}, title, (finished || optional) && h("small", {}, finished ? "Done" : "Optional"))));
    })));
  count.textContent = `Step ${index + 1} of ${STEPS.length}`;
  heading.textContent = at === "finish" && !isReady(state) ? "Almost ready" : step.heading;
  // The picture stays as it is while the rest changes. Otherwise it would begin again each time.
  const wanted = step.picture();
  if ((wanted?.[0] ?? "") !== pictured) {
    pictured = wanted?.[0] ?? "";
    picture.replaceChildren(...(wanted ? [wanted[1]()] : []));
  }
  picture.hidden = !wanted;
  picture.classList.toggle("stays", at === "browser");
  const notice = state.notice && h("section", { class: "card notice" }, h("p", {}, state.notice), h("div", { class: "row" }, button("dismiss", "Dismiss", () => act("dismissNotice"))));
  rerender(body, ...[notice, ...step.body()].map((item) => item || null));
  rerender(foot, ...footer(step, index).map((item) => item || null));
}
