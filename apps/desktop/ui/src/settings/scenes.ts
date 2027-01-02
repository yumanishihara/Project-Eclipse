// The pictures of the setup: simple drawings of windows and switches, moved only by style sheets.
// Without animations, each one shows its last moment, which already tells everything. None of them
// imitates a real program exactly.
import { onMac } from "./controls";
import type { Frame } from "./connection";

const SVG = "http://www.w3.org/2000/svg";
type Child = SVGElement | string | false;

function s(tag: string, attributes: Record<string, string | number> = {}, ...children: Child[]): SVGElement {
  const element = document.createElementNS(SVG, tag);
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, String(value));
  element.append(...children.filter((child): child is SVGElement | string => child !== false));
  return element;
}

/** `text` says the same in words, for people who do not see the picture. */
const scene = (name: string, text: string, ...children: Child[]) =>
  s("svg", { viewBox: "0 0 640 220", class: `scene ${name}`, role: "img", "aria-label": text }, ...children);
const box = (x: number, y: number, width: number, height: number, look = "panel", radius = 8) => s("rect", { x, y, width, height, rx: radius, class: look });
const line = (x: number, y: number, width: number, look = "ink") => s("rect", { x, y, width, height: 7, rx: 3.5, class: look });
const words = (x: number, y: number, text: string, look = "") => s("text", { x, y, class: look }, text);
const group = (look: string, ...children: Child[]) => s("g", { class: look }, ...children);

/** The sign of Eclipse, 40 wide. */
const sign = (x: number, y: number, size = 40) => s("g", { transform: `translate(${x} ${y}) scale(${size / 1040})` }, s("g", { transform: "translate(20 34)" },
  s("rect", { x: -8, y: -22, width: 1016, height: 1016, rx: 220, class: "tile" }),
  ...["M500 272 547 408 663 454 543 500 499 632 456 500 337 455 453 408Z", "M447 508C301 516 166 582 64 699 180 608 321 553 462 551Z", "M551 508C699 516 834 582 936 701 820 608 677 553 537 551Z"].map((d) => s("path", { d, class: "logo" }))));

const frame = (x: number, y: number, width: number, height: number) => group("", box(x, y, width, height), s("path", { d: `M${x} ${y + 26}h${width}`, class: "edge" }),
  ...[0, 1, 2].map((index) => s("circle", { cx: x + 14 + index * 13, cy: y + 13, r: 4, class: "dot" })));
const folder = (x: number, y: number, name: string) => group("", s("path", { d: `M${x} ${y + 8}q0-6 6-6h18l7 8h29q6 0 6 6v30q0 6-6 6h-54q-6 0-6-6z`, class: "folder" }), s("text", { x: x + 33, y: y + 72, class: "middle small" }, name));
const control = (x: number, y: number, look: string) => group(`control ${look}`, box(x, y, 44, 22, "track", 11), s("circle", { cx: x + 33, cy: y + 11, r: 7, class: "knob" }));
const hand = (x: number, y: number, look = "tap") => group(look, s("path", { d: `M${x} ${y}v22l6-5 4 9 5-2-4-9h8z`, class: "hand" }));
const press = (x: number, y: number, width: number, text: string) => group("", box(x, y, width, 28, "strong", 7), s("text", { x: x + width / 2, y: y + 19, class: "middle inverse" }, text));
const arrow = (d: string) => s("path", { d, class: "arrow" });
const tick = (x: number, y: number, look = "tick") => group(look, s("circle", { cx: x, cy: y, r: 13, class: "good" }), s("path", { d: `M${x - 6} ${y}l4 5 8-9`, class: "mark" }));

export const welcome = () => scene("welcome-scene", "Of three open pages, Eclipse covers the one that does not belong to the task.",
  box(190, 8, 260, 32, "panel", 16), words(320, 29, "Task: Report about volcanoes", "middle"),
  ...[["Volcanoes", 40], ["Videos of cats", 235], ["Plate tectonics", 430]].map(([title, x], index) => group(index === 1 ? "away" : "",
    frame(x as number, 62, 170, 140), words((x as number) + 14, 112, title as string, "bold"), line((x as number) + 14, 126, 140), line((x as number) + 14, 142, 118), line((x as number) + 14, 158, 130))),
  tick(192, 190), tick(582, 190), group("moon", s("circle", { cx: 320, cy: 132, r: 62, class: "disc" }), sign(292, 104, 56)));

const page = (title: string, ...content: Child[]) => [frame(110, 12, 420, 196), box(124, 45, 392, 24, "field", 12), words(138, 61, title, "small address-text"), ...content];

/** What the user does in the browser. Names of buttons are those of the browsers. */
export function browser(kind: Frame, { firefox, extensionsPage, privateName, state, name }: { firefox: boolean; extensionsPage: string; privateName: string; state: string; name: string }, text: string) {
  const own = state === "incomplete" && firefox ? "about:addons" : extensionsPage;
  const load = firefox ? "Load Temporary Add-on…" : "Load unpacked";
  const look = `browser-scene ${kind}-frame`;
  switch (kind) {
    case "folder": return scene(look, text, frame(170, 20, 300, 180), words(232, 37, onMac() ? "Finder" : "Folder", "small"), group("pop", folder(286, 82, firefox ? "firefox-extension" : "chrome-extension")), sign(300, 92, 26));
    case "address": return scene(look, text, frame(110, 12, 420, 196), group("glow", box(124, 45, 392, 34, "field", 17)), group("typed", words(142, 68, own, "large")), line(140, 104, 250), line(140, 122, 320), line(140, 140, 200), hand(470, 62));
    case "developer": return scene(look, text, ...page(own, words(134, 100, "Extensions", "bold"), words(366, 102, "Developer mode", "small"), group("glow", control(462, 87, "turns")), line(134, 130, 180), line(134, 148, 260), hand(486, 100)));
    case "load":
      if (onMac() && !firefox) return scene(look, text, frame(20, 50, 170, 130), group("travels", folder(72, 86, "chrome-extension")), frame(250, 12, 370, 196), words(266, 62, "Extensions", "bold"), group("glow", box(270, 78, 330, 112, "drop", 10)), group("lands", sign(300, 108), words(352, 133, "Eclipse", "bold")), arrow("M176 118c40-26 62-26 96-6"));
      return scene(look, text, ...page(own, group("glow", press(134, 86, firefox ? 190 : 122, load)), hand(firefox ? 316 : 248, 102), group("lands", box(134, 130, 372, 58, "card-in", 8), sign(146, 139), words(198, 164, firefox ? "manifest.json: Eclipse" : "Eclipse", "bold")), !firefox && folder(436, 68, "")));
    case "details": return scene(look, text, ...page(own, box(134, 92, 372, 92, "card-in", 8), sign(148, 106), words(200, 131, "Eclipse", "bold"), !firefox && group("glow", press(400, 142, 92, "Details")), hand(firefox ? 250 : 466, firefox ? 130 : 156)));
    case "private": return scene(look, text, ...page(firefox ? "about:addons" : own, sign(134, 82, 34), words(178, 105, "Eclipse", "bold"), box(134, 128, 372, 58, "card-in", 8), words(150, 162, firefox ? "Run in Private Windows" : `Allow in ${privateName}`), group("glow", control(444, 146, "turns")), hand(468, 158)));
    default: return scene(look, text, frame(110, 12, 420, 196), words(320, 120, name, "middle large"), line(230, 138, 180));
  }
}

/** One permission of macOS, or the start with Windows. */
export const permissions = () => onMac()
  ? scene("permission-scene", "In System Settings, under Privacy & Security, Accessibility, the switch of Eclipse is turned on.",
    frame(90, 12, 460, 196), s("path", { d: "M240 38v170", class: "edge" }), line(106, 54, 100), box(100, 74, 130, 24, "chosen", 6), words(110, 90, "Accessibility", "small"), line(106, 112, 84), line(106, 130, 108),
    words(258, 64, "Accessibility", "bold"), line(258, 76, 220), box(256, 104, 278, 56, "card-in", 8), sign(268, 112), words(322, 137, "Eclipse", "bold"), group("glow", control(474, 121, "turns")), hand(498, 134))
  : scene("permission-scene", "After the sign-in, Eclipse is in the taskbar.",
    box(110, 12, 420, 196, "panel", 10), s("circle", { cx: 320, cy: 74, r: 26, class: "dot" }), s("path", { d: "M274 138q0-34 46-34t46 34z", class: "dot" }), words(320, 162, "You sign in", "middle small"),
    box(110, 178, 420, 30, "chosen", 8), group("lands", sign(482, 181, 24)), arrow("M372 150c60 0 104 4 114 24"));

export const model = () => scene("model-scene", "A page and your task go to the AI model on this computer. Only its answer comes out. Nothing leaves the computer.",
  s("rect", { x: 20, y: 12, width: 600, height: 196, rx: 14, class: "home" }), words(320, 36, "This computer", "middle small"),
  frame(54, 66, 130, 100), line(68, 108, 96), line(68, 124, 78), line(68, 140, 90), words(119, 190, "Page and task", "middle small"),
  arrow("M196 116h52"), group("thinks", box(262, 66, 116, 100, "strong", 14), ...[0, 1, 2].flatMap((row) => [0, 1, 2].map((column) => s("circle", { cx: 292 + column * 28, cy: 92 + row * 24, r: 5, class: `cell c${(row + column) % 3}` })))), words(320, 190, "AI model", "middle small"),
  arrow("M392 116h52"), tick(478, 98, "tick first"), words(502, 103, "fits"), group("tick", s("circle", { cx: 478, cy: 138, r: 13, class: "bad" }), s("path", { d: "M473 133l10 10M483 133l-10 10", class: "mark" })), words(502, 143, "is blocked"), words(520, 190, "Answer", "middle small"));

export const finish = (ready: boolean) => scene("finish-scene", ready ? "Everything is ready." : "Some steps are left.",
  s("circle", { cx: 320, cy: 110, r: 88, class: "halo" }), sign(262, 52, 116), ready ? tick(386, 168) : group("tick", s("circle", { cx: 386, cy: 168, r: 13, class: "wait" }), s("path", { d: "M386 161v8M386 174v.5", class: "mark" })));
