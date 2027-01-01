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

// Why AI does not protect the session at the moment, or null. A choice of the user is no problem.
export function aiProblem({ ai, settings, session, desktopSupported }: Snapshot): { text: string; retry: boolean } | null {
  const checks = settings.pageReadingConsent || (settings.applicationMonitoring && desktopSupported);
  if (!session || !checks) return null;
  const reason = ai.message ?? "";
  switch (ai.phase) {
    case "loading": return { text: "The AI model is loading. Until it is ready, only your lists apply.", retry: false };
    case "suspended": return { text: `AI is paused, so only your lists apply. ${reason}`, retry: true };
    case "failed": return { text: `AI does not work, so only your lists apply. ${reason}`, retry: true };
    case "noModel": case "noRuntime": return { text: `AI is not set up, so only your lists apply. ${reason}`, retry: false };
    case "ready": return reason ? { text: reason, retry: false } : null;
    default: return null;
  }
}

export function browserStatus({ browsers, browserConnections, incognitoAccess }: Snapshot): Status {
  if (browserConnections === 0) return { tone: "bad", text: "No browser connected" };
  const names = browsers.filter(({ state }) => state === "connected").map(({ name }) => name).join(", ") || "Browser";
  return incognitoAccess === false ? { tone: "wait", text: `${names} connected, private windows not covered` } : { tone: "good", text: `${names} connected` };
}
