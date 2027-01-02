import { createBlockingController } from "./blocking/state.js";
import { coveredByOthers } from "./blocking/rules.js";
import { createConnection } from "./desktop/connection.js";
import { createEnforcement } from "./desktop/enforcement.js";
import { renew } from "./desktop/renewal.js";
import { createActivity } from "./desktop/activity.js";
import { createAssessmentController } from "./assessment/worker.js";

const blocking = createBlockingController();

// The desktop application decides; this worker only forwards requests and enforces.
const connection = createConnection({
  onPolicy: (policy) => enforcement.setPolicy(policy),
  onStatus: (status) => {
    if (status !== "connected") enforcement.setConnected(false);
    else {
      void assessment.reportAccess();
      void renew(); // An update ends Eclipse, so a new connection is the moment to look.
    }
  }
});
const enforcement = createEnforcement({
  onChange: () => { void assessment.changed(); activity.changed(); },
  reconnect: () => connection.connect()
});
const assessment = createAssessmentController({ connection, enforcement });
const activity = createActivity({ connection, enforcement });
// Shows Eclipse that this extension still works. The open connection keeps the worker alive.
setInterval(() => { if (connection.status() === "connected") void assessment.reportAccess(); }, 15000);

function initialize(freshInstall = false) {
  blocking.initialize(freshInstall).then((result) => {
    if (!result.ok) console.error("Eclipse blocking reconciliation failed:", result.error, result.actualState);
  });
  // Left behind by versions with a side panel.
  chrome.storage.local.remove("extractionEnabled").catch(() => {});
}

// Hands the five websites of the older switch to the desktop application. The older rules end
// only after the new ones are in force, so there is no moment without protection.
async function moveBlocking(sender) {
  const before = await blocking.handle({ type: "GET_BLOCKING_STATE" }, sender);
  if (!before.ok || !before.blockingEnabled) return before;
  const failed = (error) => ({ ok: false, error });
  try { await connection.request("take_over_blocking"); }
  catch (error) { return failed(error?.code === "rejected" ? error.message : "Eclipse is not available. Start it and try again."); }
  for (let attempt = 0; !(enforcement.strictHeld() && await coveredByOthers()); attempt += 1) {
    if (attempt === 50) return failed("The new rules are not in force yet, so the older ones stay. Try again.");
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  return blocking.handle({ type: "SET_BLOCKING_ENABLED", enabled: false }, sender);
}

// Register synchronously: Chrome may wake a new worker to deliver any of these events.
chrome.runtime.onInstalled.addListener(({ reason }) => initialize(reason === "install"));
chrome.runtime.onStartup.addListener(() => initialize());
chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  const blockingRequest = ["GET_BLOCKING_STATE", "SET_BLOCKING_ENABLED"].includes(message?.type);
  const moveRequest = message?.type === "MOVE_BLOCKING";
  if (!blockingRequest && !moveRequest && !assessment.handles(message?.type)) return;
  const respond = (response) => {
    try { sendResponse(response); } catch { /* The popup may have closed; do not send twice. */ }
  };
  const work = moveRequest ? moveBlocking(sender) : (blockingRequest ? blocking : assessment).handle(message, sender);
  work.then(respond, () => {
    respond({ ok: false, error: "Unable to process extension request." });
  });
  return true;
});

for (const event of ["onHistoryStateUpdated", "onReferenceFragmentUpdated"]) {
  chrome.webNavigation[event].addListener((details) => {
    assessment.route(details);
    if (details.frameId === 0) activity.changed();
  });
}
chrome.webNavigation.onCommitted.addListener(({ tabId, frameId }) => {
  if (frameId !== 0) return;
  assessment.leaveTab(tabId);
  activity.changed();
});
chrome.tabs.onRemoved.addListener((tabId) => { assessment.leaveTab(tabId); activity.changed(); });
chrome.tabs.onReplaced.addListener((addedTabId, removedTabId) => {
  assessment.leaveTab(removedTabId);
  assessment.focusChanged();
});
chrome.tabs.onActivated.addListener(() => { assessment.focusChanged(); activity.changed(); });
chrome.windows.onFocusChanged.addListener(() => { assessment.focusChanged(); activity.changed(); });
chrome.alarms.onAlarm.addListener(({ name }) => { void enforcement.onAlarm(name); });

// Every start of the worker: release outdated strict rules, then connect.
void enforcement.start();
connection.connect();
