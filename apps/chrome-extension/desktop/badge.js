// A mark on the button of the extension while a session runs that Eclipse cannot fully enforce.
// Contains no information about pages.
const FAILURE = "#a32a2a";
const WAITING = "#8a5a00";
const TITLE = "Project Eclipse";

// What is wrong, or null. Choices of the user, such as working without AI, are not a problem.
export function describeProblem({ connected, interrupted, rulesOk, policy }) {
  if (interrupted) return { text: "!", color: FAILURE, title: "Not connected to Eclipse. Pages are not checked." };
  if (!connected) return null;
  if (!rulesOk) return { text: "!", color: FAILURE, title: "The browser did not accept the blocklist rules." };
  if (!policy.sessionActive) return null;
  const { phase, message } = policy.ai;
  if (phase === "loading") return { text: "…", color: WAITING, title: "The AI model is loading. Pages are checked when it is ready." };
  if (phase === "suspended") return { text: "!", color: WAITING, title: "AI is paused to free memory. Pages are not checked." };
  if (phase === "failed" || phase === "noRuntime" || (phase === "noModel" && message)) {
    return { text: "!", color: FAILURE, title: "AI is not available. Pages are not checked. Open Eclipse for details." };
  }
  return null;
}

export function createBadge() {
  let shown = null;
  const set = (name, details) => Promise.resolve(chrome.action?.[name]?.(details)).catch(() => {}); // The tab may be closed.
  return {
    show(problem) {
      const next = JSON.stringify(problem);
      if (next === shown) return;
      shown = next;
      void set("setBadgeBackgroundColor", { color: problem?.color ?? WAITING });
      void set("setBadgeText", { text: problem?.text ?? "" });
      void set("setTitle", { title: problem ? `${TITLE}: ${problem.title}` : TITLE });
    },
    // One page without a decision. Chrome removes this by itself when the tab leaves the page.
    mark(tabId, failed) {
      void set("setBadgeText", { tabId, text: failed ? "!" : null });
    }
  };
}
