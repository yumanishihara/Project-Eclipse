import { createBlockingController } from "./blocking/state.js";
import { createExtractionController } from "./extraction/cache.js";

const blocking = createBlockingController();
const extraction = createExtractionController();

function initialize(freshInstall = false) {
  blocking.initialize(freshInstall).then((result) => {
    if (!result.ok) console.error("Eclipse blocking reconciliation failed:", result.error, result.actualState);
  });
  extraction.initialize().then((result) => {
    if (!result.ok) console.error("Eclipse extraction initialization unavailable; retry in the popup.");
  });
}

// Register synchronously: Chrome may wake a new worker to deliver any of these events.
chrome.runtime.onInstalled.addListener(({ reason }) => initialize(reason === "install"));
chrome.runtime.onStartup.addListener(() => initialize());
chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  const blockingRequest = ["GET_BLOCKING_STATE", "SET_BLOCKING_ENABLED"].includes(message?.type);
  const extractionRequest = ["GET_EXTRACTION_STATE", "SET_EXTRACTION_ENABLED", "PAGE_EXTRACTED", "GET_ACTIVE_TAB_EXTRACTION"].includes(message?.type);
  if (!blockingRequest && !extractionRequest) return;
  const respond = (response) => {
    try { sendResponse(response); } catch { /* The popup may have closed; do not send twice. */ }
  };
  const controller = blockingRequest ? blocking : extraction;
  controller.handle(message, sender).then(respond, () => {
    respond({ ok: false, error: "Unable to process extension request." });
  });
  return true;
});

for (const [event, kind] of [
  ["onBeforeNavigate", "before"], ["onCommitted", "committed"],
  ["onHistoryStateUpdated", "route"], ["onReferenceFragmentUpdated", "route"],
  ["onErrorOccurred", "error"]
]) {
  chrome.webNavigation[event].addListener((details) => { extraction.navigate(kind, details); });
}
chrome.tabs.onRemoved.addListener((tabId) => { extraction.removeTab(tabId); });
chrome.tabs.onReplaced.addListener((addedTabId, removedTabId) => {
  extraction.removeTab(removedTabId);
  extraction.removeTab(addedTabId);
});
chrome.tabs.onActivated.addListener(({ windowId }) => { extraction.invalidateWindow(windowId); });
chrome.tabs.onAttached.addListener((tabId) => { extraction.invalidateTabView(tabId); });
chrome.tabs.onDetached.addListener((tabId) => { extraction.invalidateTabView(tabId); });
chrome.permissions.onAdded.addListener(() => { extraction.invalidateAccess(); });
chrome.permissions.onRemoved.addListener(() => { extraction.invalidateAccess(); });
