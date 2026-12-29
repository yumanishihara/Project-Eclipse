import type { Snapshot } from "./backend";

export interface Status { tone: "good" | "wait" | "bad" | "off"; text: string }

export function aiStatus({ ai, settings, desktopSupported }: Snapshot): Status {
  if (!settings.pageReadingConsent && !(settings.applicationMonitoring && desktopSupported)) return { tone: "off", text: "Page checks are off" };
  const [tone, text]: [Status["tone"], string] = {
    off: ["off", "AI is off"],
    noModel: ["bad", "Choose an AI model"],
    noRuntime: ["bad", "llama.cpp is missing"],
    idle: ["good", "AI available"],
    loading: ["wait", "AI model is loading"],
    ready: ["good", "AI ready"],
    suspended: ["wait", "AI paused to free memory"],
    failed: ["bad", "AI error"]
  }[ai.phase] as [Status["tone"], string];
  return { tone, text };
}

export function browserStatus({ browsers, browserConnections, incognitoAccess }: Snapshot): Status {
  if (browserConnections === 0) return { tone: "bad", text: "No browser connected" };
  const names = browsers.filter(({ state }) => state === "connected").map(({ name }) => name).join(", ") || "Browser";
  return incognitoAccess === false ? { tone: "wait", text: `${names} connected, private windows not covered` } : { tone: "good", text: `${names} connected` };
}
