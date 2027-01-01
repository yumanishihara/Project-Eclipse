import type { Snapshot } from "./backend";

export type Tone = "good" | "wait" | "bad";
/** `page`: where the settings help. */
export interface Status { tone: Tone; text: string; help?: string; page?: "ai" | "connection" }

export function aiStatus({ ai, settings }: Snapshot): Status {
  const page = "ai";
  if (!settings.aiEnabled) return { tone: "bad", text: "AI is off", help: "Turn it on under Local AI.", page };
  const help = ai.message ?? undefined;
  switch (ai.phase) {
    case "ready": return { tone: "good", text: "AI model is ready", help, page };
    case "idle": case "off": return { tone: "good", text: "AI model is available", page };
    case "loading": return { tone: "wait", text: "AI model is loading", page };
    case "suspended": return { tone: "wait", text: "AI is paused to free memory", help, page };
    case "noModel": return { tone: "bad", text: "No AI model", help: "Choose one under Local AI.", page };
    case "noRuntime": return { tone: "bad", text: "llama.cpp is missing", help: help ?? "Install Eclipse again.", page };
    case "failed": return { tone: "bad", text: "AI model does not work", help, page };
  }
}

export function browserStatus({ browsers, browserConnections, restriction }: Snapshot): Status {
  const page = "connection";
  const names = (state: string) => browsers.filter((browser) => browser.state === state).map(({ name }) => name).join(", ");
  if (restriction?.browser) return { tone: "bad", text: `${restriction.name} is restricted`, help: restriction.message, page };
  const incomplete = names("incomplete");
  if (incomplete) return { tone: "bad", text: `${incomplete}: private windows are not covered`, help: "Allow them under Connection.", page };
  const connected = names("connected");
  if (connected) return { tone: "good", text: `${connected} connected`, page };
  if (browserConnections) return { tone: "good", text: "Browser connected", page };
  if (names("disconnected")) return { tone: "wait", text: "No browser connected", help: "This is normal while it is closed.", page };
  return { tone: "bad", text: "No browser connected", help: "Install the extension under Connection.", page };
}

/** The most important one decides about the light of the chatbar. */
export function overall(state: Snapshot): Status {
  if (state.notice) return { tone: "bad", text: state.notice };
  const both = [aiStatus(state), browserStatus(state)];
  return both.find(({ tone }) => tone === "bad") ?? both.find(({ tone }) => tone === "wait") ?? { tone: "good", text: "Everything works" };
}
