import { createBlockingController } from "./blocking/state.js";

const blocking = createBlockingController();

function initialize(freshInstall = false) {
  blocking.initialize(freshInstall).then((result) => {
    if (!result.ok) console.error("Eclipse blocking reconciliation failed:", result.error, result.actualState);
  });
}

// Register synchronously: Chrome may wake a new worker to deliver any of these events.
chrome.runtime.onInstalled.addListener(({ reason }) => initialize(reason === "install"));
chrome.runtime.onStartup.addListener(() => initialize());
chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (!message || !["GET_BLOCKING_STATE", "SET_BLOCKING_ENABLED"].includes(message.type)) return;
  const respond = (response) => {
    try { sendResponse(response); } catch { /* The popup may have closed; do not send twice. */ }
  };
  blocking.handle(message, sender).then(respond, () => {
    respond({ ok: false, error: "Unable to process website blocking request.", actualState: "unknown" });
  });
  return true;
});
