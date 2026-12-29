import { createBlockingController } from "./blocking/state.js";
import { createExtractionController } from "./extraction/cache.js";
import { createConnection } from "./desktop/connection.js";
import { createEnforcement } from "./desktop/enforcement.js";
import { createActivity } from "./desktop/activity.js";
import { createAssessmentController } from "./assessment/worker.js";

const blocking = createBlockingController();
const extraction = createExtractionController();

// The desktop application decides; this worker only forwards requests and enforces.
const connection = createConnection({
  onPolicy: (policy) => enforcement.setPolicy(policy),
  onStatus: (status) => {
    if (status !== "connected") enforcement.setConnected(false);
    else void assessment.reportAccess();
  }
});
const enforcement = createEnforcement({
  onChange: () => { void assessment.changed(); activity.changed(); },
  reconnect: () => connection.connect()
});
const assessment = createAssessmentController({ connection, enforcement });
const activity = createActivity({ connection, enforcement });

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
  const assessmentRequest = assessment.handles(message?.type);
  if (!blockingRequest && !extractionRequest && !assessmentRequest) return;
  const respond = (response) => {
    try { sendResponse(response); } catch { /* The popup may have closed; do not send twice. */ }
  };
  const controller = blockingRequest ? blocking : extractionRequest ? extraction : assessment;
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
  chrome.webNavigation[event].addListener((details) => {
    extraction.navigate(kind, details);
    if (kind === "route") assessment.route(details);
    if (kind === "committed" && details.frameId === 0) assessment.leaveTab(details.tabId);
    if (["route", "committed"].includes(kind) && details.frameId === 0) activity.changed();
  });
}
chrome.tabs.onRemoved.addListener((tabId) => { extraction.removeTab(tabId); assessment.leaveTab(tabId); activity.changed(); });
chrome.tabs.onReplaced.addListener((addedTabId, removedTabId) => {
  assessment.leaveTab(removedTabId);
  assessment.focusChanged();
  extraction.removeTab(removedTabId);
  extraction.removeTab(addedTabId);
});
chrome.tabs.onActivated.addListener(({ windowId }) => { extraction.invalidateWindow(windowId); assessment.focusChanged(); activity.changed(); });
chrome.windows.onFocusChanged.addListener(() => { assessment.focusChanged(); activity.changed(); });
chrome.tabs.onAttached.addListener((tabId) => { extraction.invalidateTabView(tabId); });
chrome.tabs.onDetached.addListener((tabId) => { extraction.invalidateTabView(tabId); });
chrome.permissions.onAdded.addListener(() => { extraction.invalidateAccess(); });
chrome.permissions.onRemoved.addListener(() => { extraction.invalidateAccess(); });
chrome.alarms.onAlarm.addListener(({ name }) => { void enforcement.onAlarm(name); });

// Every start of the worker: release outdated strict rules, then connect.
void enforcement.start();
connection.connect();
