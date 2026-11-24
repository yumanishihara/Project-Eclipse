import { getBlockingRuleState, setBlockingEnabled } from "./rules.js";

export function createBlockingController() {
  let queue = Promise.resolve();

  async function verify(enabled) {
    if (await getBlockingRuleState() !== (enabled ? "on" : "off")) {
      throw new Error("The installed blocking rules could not be verified.");
    }
  }

  async function reconcile(freshInstall = false) {
    const stored = await chrome.storage.local.get("blockingEnabled");
    const actual = await getBlockingRuleState();
    let enabled = stored.blockingEnabled;
    if (typeof enabled !== "boolean") {
      const missing = !Object.hasOwn(stored, "blockingEnabled");
      enabled = missing && !freshInstall && actual === "on";
      // Save migration first so a later worker has a deterministic repair target.
      await chrome.storage.local.set({ blockingEnabled: enabled });
      if (!missing || actual === "inconsistent") {
        console.warn("Eclipse corrected an invalid preference or incomplete legacy rules to OFF.");
      }
    }
    if (actual !== (enabled ? "on" : "off")) {
      await setBlockingEnabled(enabled);
      await verify(enabled);
    }
    return enabled;
  }

  async function change(enabled) {
    const previous = await reconcile();
    if (enabled === previous) return previous;
    let rulesChanged = false;
    try {
      await setBlockingEnabled(enabled);
      rulesChanged = true;
      await verify(enabled);
      await chrome.storage.local.set({ blockingEnabled: enabled });
      const stored = await chrome.storage.local.get("blockingEnabled");
      if (stored.blockingEnabled !== enabled) {
        throw new Error("The blocking preference could not be verified.");
      }
      return enabled;
    } catch (error) {
      if (rulesChanged) {
        // DNR and storage have no shared transaction. Recover both independently.
        try {
          await setBlockingEnabled(previous);
          await verify(previous);
        } catch {
          console.warn("Eclipse could not restore previous blocking rules; retry state verification.");
        }
        try {
          const stored = await chrome.storage.local.get("blockingEnabled");
          if (stored.blockingEnabled !== previous) {
            await chrome.storage.local.set({ blockingEnabled: previous });
          }
        } catch {
          try {
            await chrome.storage.local.set({ blockingEnabled: previous });
          } catch {
            console.warn("Eclipse could not restore the saved preference; retry state verification.");
          }
        }
      }
      throw error;
    }
  }

  function enqueue(operation) {
    const result = queue.then(async () => {
      try {
        return { ok: true, blockingEnabled: await operation() };
      } catch {
        let actualState = "unknown";
        try { actualState = await getBlockingRuleState(); } catch { /* Inspection is best effort. */ }
        return {
          ok: false,
          error: "Unable to verify or update website blocking. Retry to reconcile the saved preference.",
          actualState
        };
      }
    });
    // A failed operation must never poison later requests.
    queue = result.catch(() => {});
    return result;
  }

  return {
    initialize: (freshInstall = false) => enqueue(() => reconcile(freshInstall)),
    handle(message, sender) {
      return enqueue(async () => {
        const popupURL = chrome.runtime.getURL("popup/popup.html");
        if (sender.id !== chrome.runtime.id || sender.url !== popupURL || sender.tab) {
          throw new Error("Only the extension popup may request blocking state changes.");
        }
        if (!message || typeof message !== "object" || Array.isArray(message)
          || !["GET_BLOCKING_STATE", "SET_BLOCKING_ENABLED"].includes(message.type)
          || (message.type === "SET_BLOCKING_ENABLED" && typeof message.enabled !== "boolean")) {
          throw new TypeError("Invalid blocking request.");
        }
        return message.type === "GET_BLOCKING_STATE" ? reconcile() : change(message.enabled);
      });
    }
  };
}
