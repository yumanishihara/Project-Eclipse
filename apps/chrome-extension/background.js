import { setBlockingEnabled } from "./blocking/rules.js";

// Temporary developer-only console control for Milestone 1; no popup or messages yet.
globalThis.eclipseBlocking = Object.freeze({ setEnabled: setBlockingEnabled });

chrome.runtime.onInstalled.addListener(({ reason }) => {
  if (reason === "install") {
    setBlockingEnabled(false).catch((error) => {
      console.error("Eclipse could not initialize blocking as disabled:", error);
    });
  }
});

// Dynamic rules survive worker suspension and browser restarts without a running worker.
// Do not reset developer-enabled rules whenever this module is evaluated.
