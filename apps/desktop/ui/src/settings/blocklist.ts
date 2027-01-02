import * as backend from "../backend";
import type { SiteList } from "../backend";
import { clearDrafts, h } from "../dom";
import { act, button, card, folded, hint, onMac, run, say, view } from "./controls";

let installed: { name: string; program: string }[] | null = null;
let filter = "";

function entries(list: SiteList, patterns: string[], always?: string[]) {
  const { locked } = view.state;
  return h("ul", { class: "list" }, ...patterns.map((pattern) => {
    const permanent = always?.includes(pattern) ?? false;
    return h("li", {}, h("span", {}, pattern), h("span", { class: "row" },
      always && h("select", { id: `when-${list}-${pattern}`, "aria-label": `When ${pattern} is blocked`, value: permanent ? "always" : "sessions", disabled: locked && permanent,
        onchange: (event: Event) => act("setAlways", { list, pattern, always: (event.target as HTMLSelectElement).value === "always" }, "Saved.") },
        h("option", { value: "sessions" }, "During focus sessions"), h("option", { value: "always" }, "Always")),
      button(`remove-${list}-${pattern}`, "Remove", () => act("removeSite", { list, pattern }), { disabled: locked && always !== undefined, label: `Remove ${pattern}` })));
  }));
}

function addForm(list: SiteList, label: string, placeholder: string) {
  const input = h("input", { id: `add-${list}`, placeholder, "aria-label": label, spellcheck: "false", autocomplete: "off", "data-draft": true }) as HTMLInputElement;
  return h("form", { class: "row", onsubmit: async (event: Event) => {
    event.preventDefault();
    const pattern = input.value;
    if (!pattern.trim()) return;
    if (await act("addSite", { list, pattern }, "Added.")) (document.getElementById(input.id) as HTMLInputElement).value = "";
  } }, input, h("button", { type: "submit", id: `submit-${list}` }, "Add"));
}

function chooser() {
  const found = h("div", { class: "found", role: "group", "aria-label": "Installed applications" });
  const draw = () => {
    const blocked = new Set(view.state.settings.strictApps);
    const matching = (installed ?? []).filter(({ name, program }) => !blocked.has(program) && `${name} ${program}`.toLowerCase().includes(filter.toLowerCase()));
    found.replaceChildren(...matching.map(({ name, program }) => h("button", { type: "button", onclick: () => act("addSite", { list: "blockedApps", pattern: program }, `${name} was added.`) }, name)),
      ...(installed && !matching.length ? [hint("No application was found. Choose its file instead.")] : []));
  };
  const search = h("input", { id: "search-apps", placeholder: "Search", "aria-label": "Search installed applications", autocomplete: "off", "data-draft": true, oninput: () => { filter = search.value; draw(); } }) as HTMLInputElement;
  draw();
  return h("details", { id: "installed-apps", ontoggle: async (event: Event) => {
    if (!(event.target as HTMLDetailsElement).open || installed) return;
    found.replaceChildren(hint("Looking for applications…"));
    installed = await backend.installedApps().catch(() => []);
    draw();
  } }, h("summary", {}, "Choose an installed application"), search, found);
}

const used = (seconds: number) => `${Math.floor(seconds / 60)} min`;

function limits() {
  const { state } = view;
  const example = onMac() ? "Chess" : "game.exe";
  const kind = h("select", { id: "limit-kind", "aria-label": "Kind", "data-draft": true }, h("option", { value: "website" }, "Website"), h("option", { value: "application" }, "Application")) as HTMLSelectElement;
  const target = h("input", { id: "limit-target", required: true, placeholder: `example.com or ${example}`, "aria-label": "Website or application", spellcheck: "false", autocomplete: "off", "data-draft": true }) as HTMLInputElement;
  const minutes = h("input", { type: "number", id: "limit-minutes", required: true, min: 1, max: 1440, value: 30, "aria-label": "Minutes a day", "data-draft": true }) as HTMLInputElement;
  minutes.defaultValue = "30";
  const save = (limit: backend.UsageLimit, values: Partial<backend.UsageLimit>) => {
    const { id, kind, target, minutesPerDay, enabled } = { ...limit, ...values };
    return act("saveLimit", { limit: { id, kind, target, minutesPerDay, enabled } }, "Saved.");
  };
  return card("Daily limits", hint("Blocks a website or application for the rest of the day after this time. Only time in the foreground counts."),
    h("form", { id: "limit-form", class: "row", onsubmit: async (event: Event) => {
      event.preventDefault();
      const limit = { id: "", kind: kind.value, target: target.value, minutesPerDay: minutes.valueAsNumber, enabled: true };
      if (await act("saveLimit", { limit }, "Saved.")) clearDrafts(document.getElementById("limit-form")!);
    } }, kind, target, minutes, h("span", {}, "min"), h("button", { type: "submit", id: "limit-save" }, "Add limit")),
    h("ul", { class: "list" }, ...state.limits.map((limit) => h("li", {},
      h("div", {}, h("span", {}, limit.target), hint(`${used(limit.usedSeconds)} of ${limit.minutesPerDay} min used today${limit.usedUp ? ". Blocked until midnight." : "."}`),
        limit.problem && h("p", { class: "chip", "data-tone": "wait" }, limit.problem)),
      h("span", { class: "row" },
        h("input", { type: "number", id: `limit-minutes-${limit.id}`, min: 1, max: 1440, value: limit.minutesPerDay, "aria-label": `Minutes a day for ${limit.target}`, onchange: (event: Event) => {
          const field = event.target as HTMLInputElement;
          if (field.value && field.checkValidity()) return save(limit, { minutesPerDay: field.valueAsNumber });
          say("Enter 1 to 1440 minutes.", true);
          field.value = String(limit.minutesPerDay);
        } }),
        button(`limit-remove-${limit.id}`, "Remove", () => act("removeLimit", { id: limit.id }), { label: `Remove limit for ${limit.target}` }),
        h("input", { type: "checkbox", role: "switch", class: "switch", id: `limit-on-${limit.id}`, "aria-label": `Limit for ${limit.target}`, checked: limit.enabled, onchange: () => save(limit, { enabled: !limit.enabled }) }))))));
}

export function blocklist() {
  const { settings, desktopSupported } = view.state;
  const chooseFile = () => run(async () => {
    const pattern = await backend.chooseFile("application");
    if (pattern) await backend.dispatch("addSite", { list: "blockedApps", pattern });
  });
  return [
    card("Blocked websites", hint("Blocked without AI and without exceptions, including subdomains."),
      addForm("strict", "Add a website", "example.com or https://example.com/section"), entries("strict", settings.strictList, settings.alwaysSites)),
    card("Blocked applications", desktopSupported ? hint("Minimized without AI. Eclipse never closes a program.") : hint("Eclipse can see applications on Windows and macOS only."),
      chooser(),
      h("div", { class: "row" }, button("choose-application", "Choose a file", chooseFile)),
      addForm("blockedApps", "Add an application by name", onMac() ? "Chess" : "game.exe"),
      entries("blockedApps", settings.strictApps, settings.alwaysApps)),
    limits(),
    settings.whitelist.length + settings.privacyList.length > 0 && folded("earlier", "Entries from an earlier version",
      hint("Eclipse no longer has lists of allowed and private websites. What you entered there still works until you remove it."),
      settings.whitelist.length > 0 && h("div", {}, hint("Never blocked by AI:"), entries("whitelist", settings.whitelist)),
      settings.privacyList.length > 0 && h("div", {}, hint("Private, so only the name of the website is checked:"), entries("privacy", settings.privacyList)))
  ];
}
