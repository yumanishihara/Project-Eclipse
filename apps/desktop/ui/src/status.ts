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

export function browserStatus({ browserConnections }: Snapshot): Status {
  return browserConnections > 0 ? { tone: "good", text: "Chrome connected" } : { tone: "bad", text: "Chrome not connected" };
}
