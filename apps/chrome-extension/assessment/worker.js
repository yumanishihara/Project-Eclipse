// The worker side of assessments: checks who asks, adds a trustworthy page identity,
// forwards the request and drops answers that no longer fit the page or the policy.
import "../extraction/search-query.js";
import { matchesPattern } from "../desktop/matching.js";

const REQUESTS = ["ECLIPSE_PREFLIGHT", "ECLIPSE_ASSESS", "ECLIPSE_DISPUTE", "ECLIPSE_CANCEL", "ECLIPSE_OPEN"];
const EXTENSION_PAGES = ["GET_DESKTOP_STATUS", "OPEN_DESKTOP"];
// The same reason for not checking pages is shown again only after this time.
const ANNOUNCE_MS = 10 * 60 * 1000;
const TRACKING = /^(?:utm_\w+|fbclid|gclid|msclkid|mc_[ce]id|igshid|si|feature|t)$/i;

// Identifies a page without sending its raw address: a digest of the address without
// tracking parameters and without a fragment that only scrolls.
export async function pageKey(raw) {
  const url = new URL(raw);
  for (const name of [...url.searchParams.keys()]) if (TRACKING.test(name)) url.searchParams.delete(name);
  url.searchParams.sort();
  url.username = url.password = "";
  if (!/^#!?\//.test(url.hash)) url.hash = "";
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(url.href));
  return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export function validContent(value) {
  const text = (item, limit) => typeof item === "string" && item.length <= limit;
  return Boolean(value) && typeof value === "object" && Object.keys(value).length === 4
    && text(value.title, 200) && (value.description === null || text(value.description, 500))
    && Array.isArray(value.headings) && value.headings.length <= 15 && value.headings.every((item) => text(item, 200))
    && text(value.excerpt, 4000);
}

export function createAssessmentController({ connection, enforcement }) {
  const failure = (code, message) => ({ ok: false, code, message });
  const allow = (source) => ({ ok: true, outcome: "decided", decision: { action: "allow", source, message: "" } });

  function fromPage(sender) {
    return sender?.id === chrome.runtime.id && sender.frameId === 0 && Number.isInteger(sender.tab?.id)
      && typeof sender.documentId === "string" && sender.documentLifecycle === "active";
  }

  // The address Chrome reports, not the one the page claims.
  async function isCurrent(sender, sourceUrl) {
    const frame = await chrome.webNavigation.getFrame({ tabId: sender.tab.id, frameId: 0 }).catch(() => null);
    return frame?.documentId === sender.documentId && frame.url === sourceUrl;
  }

  // The tab the user works with: selected, in a normal window that has the focus.
  async function isInUse(sender) {
    try {
      const tab = await chrome.tabs.get(sender.tab.id);
      if (!tab.active) return false;
      const window = await chrome.windows.get(tab.windowId);
      return window.focused && window.state !== "minimized";
    } catch {
      return false; // Closed meanwhile.
    }
  }

  const contexts = new Map(); // Requests in progress: context -> tab ID

  function cancel(context) {
    if (!contexts.delete(context) || !enforcement.connected()) return;
    connection.request("cancel", { context }).catch(() => {});
  }

  async function tracked(context, tabId, work) {
    contexts.set(context, tabId);
    try { return await work(); }
    finally { contexts.delete(context); }
  }

  let announced = { message: null, at: 0 };

  function announce(message) {
    if (message === announced.message && Date.now() - announced.at < ANNOUNCE_MS) return false;
    announced = { message, at: Date.now() };
    return true;
  }

  async function pageRequest(message, sender) {
    const { sanitizeURL, parseSearchQuery } = globalThis.EclipseExtraction;
    const { sourceUrl } = message;
    if (!fromPage(sender)) return failure("invalid", "Invalid request.");
    const context = `${sender.tab.id}:${sender.documentId}`.slice(0, 60);
    if (message.type === "ECLIPSE_CANCEL") {
      cancel(context);
      return { ok: true };
    }
    if (message.type === "ECLIPSE_OPEN") {
      // Offered only while a scheduled session waits for a task.
      if (!enforcement.connected() || !enforcement.policy().gate) return failure("invalid", "Invalid request.");
      await connection.request("open_app");
      return { ok: true };
    }
    if (typeof sourceUrl !== "string" || sourceUrl.length > 32768) return failure("invalid", "Invalid request.");
    await enforcement.load();
    // Pages in private windows are never read or reported. The user's own rules are known here.
    if (sender.tab.incognito) {
      const source = enforcement.heldBy((pattern) => matchesPattern(pattern, sourceUrl));
      const text = source === "strict" ? "This website is on your blocklist." : "Your time for this website is used up for today.";
      return source ? { ok: true, outcome: "decided", decision: { action: "block", source, message: text } } : allow("private");
    }
    connection.connect(); // Does nothing while a connection exists.
    if (!enforcement.connected()) return failure("desktop_unavailable", "Eclipse is not running.");
    const policy = enforcement.policy();
    if (!enforcementActive()) return allow("inactive");
    const url = sanitizeURL(sourceUrl);
    if (!url || !await isCurrent(sender, sourceUrl)) return failure("superseded", "The page changed.");
    const page = { url, pageKey: await pageKey(sourceUrl) };

    if (message.type === "ECLIPSE_PREFLIGHT") {
      const answer = await connection.request("preflight", { page });
      if (!await fits(answer.revision ?? answer.decision?.revision)) return failure("superseded", "The policy changed.");
      // Rules apply to every visible page. Only the page in use is read.
      if (answer.outcome === "assess" && !await isInUse(sender)) return failure("inactive", "The tab is not in use.");
      const { display, excerptChars, timeoutMs } = enforcement.policy();
      const result = { ok: true, ...answer, display, excerptChars, timeoutMs };
      if (answer.decision?.source === "fallback") result.announce = announce(answer.decision.message);
      return result;
    }
    if (message.type === "ECLIPSE_ASSESS") {
      if (!validContent(message.content)) return failure("invalid", "Invalid content.");
      if (!await isInUse(sender)) return failure("inactive", "The tab is not in use.");
      const { searchQuery } = parseSearchQuery(sourceUrl);
      const decision = await tracked(context, sender.tab.id, () => connection.request("assess",
        { context, page, content: { ...message.content, searchQuery } }, policy.timeoutMs + 2000));
      if (!await fits(decision.revision)) return failure("superseded", "The page or policy changed.");
      return await isInUse(sender) ? { ok: true, decision } : failure("inactive", "The tab is not in use.");
    }
    if (typeof message.assessmentId !== "string" || typeof message.explanation !== "string" || message.explanation.length > 500) {
      return failure("invalid", "Invalid explanation.");
    }
    if (!policy.sessionActive) return failure("superseded", "The session ended.");
    // Not cancelled when the user looks at another tab: the answer belongs to this page only.
    const own = `${context}:d`;
    const result = await tracked(own, sender.tab.id, () => connection.request("dispute",
      { context: own, assessmentId: message.assessmentId, explanation: message.explanation }, policy.timeoutMs + 2000));
    return await fits(result.revision) ? { ok: true, result } : failure("superseded", "The page or policy changed.");

    // The page and the policy may have changed while the desktop application worked.
    async function fits(revision) {
      return revision === enforcement.policy()?.revision && enforcement.connected() && await isCurrent(sender, sourceUrl);
    }
  }

  function status() {
    const policy = enforcement.policy();
    const connected = enforcement.connected();
    return {
      ok: true, connection: connection.status(), strictHeld: enforcement.strictHeld(), limitHeld: enforcement.limitHeld(), rulesOk: enforcement.healthy(),
      sessionActive: connected && policy.sessionActive, sessionEndsAt: connected ? policy.sessionEndsAt : null,
      gate: connected && policy.gate, hasTasks: connected && policy.hasTasks, ai: connected ? policy.ai : null
    };
  }

  // What the page in the current tab knows about its assessment. Contains no page content.
  async function pageState() {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true }).catch(() => []);
    // Chrome tells the address only for websites this extension may access.
    if (!Number.isInteger(tab?.id) || !/^https?:/.test(tab.url ?? "")) return { state: "unsupported" };
    if (tab.incognito) return { state: "private-window" };
    const answer = await chrome.tabs.sendMessage(tab.id, { type: "ECLIPSE_PAGE_STATE" }, { frameId: 0 }).catch(() => null);
    return typeof answer?.state === "string" ? { state: answer.state, blocked: answer.blocked === true, message: String(answer.message ?? "") } : { state: "unreachable" };
  }

  const privateAccess = async () => await chrome.extension?.isAllowedIncognitoAccess?.().catch(() => null) ?? null;

  async function handle(message, sender) {
    try {
      if (REQUESTS.includes(message.type)) return await pageRequest(message, sender);
      // The popup and the block page. Both belong to the extension, and a web page that
      // embeds the block page is not its top frame.
      const own = sender?.id === chrome.runtime.id && sender.url?.startsWith(chrome.runtime.getURL("")) && !(sender.frameId > 0);
      if (!own) return failure("invalid", "Unauthorized request.");
      await enforcement.load();
      connection.connect();
      if (message.type === "OPEN_DESKTOP") await connection.request("open_app");
      return { ...status(), page: await pageState(), privateAccess: await privateAccess() };
    } catch (error) {
      return failure(error?.code ?? "failed", error?.code === "rejected" || error?.code === "not_installed" ? error.message : "Eclipse could not answer.");
    }
  }

  let last = {};

  // Tells all tabs about changes that can affect their decision. Progress reports of
  // the AI (for example "loading") are not such a change.
  async function changed() {
    const policy = enforcement.policy();
    const now = {
      active: enforcementActive(), revision: policy?.revision ?? null,
      strictHeld: enforcement.strictHeld(), limitHeld: enforcement.limitHeld(), usable: ["idle", "loading", "ready"].includes(policy?.ai.phase)
    };
    const relevant = now.active !== last.active || now.revision !== last.revision
      || now.strictHeld !== last.strictHeld || now.limitHeld !== last.limitHeld || (now.usable && !last.usable);
    // A lost connection is not the end of the session, so the user should know about it.
    const interrupted = last.session && !enforcement.connected();
    last = { ...now, session: enforcement.sessionActive() };
    if (!relevant) return;
    const message = { type: "ECLIPSE_POLICY_CHANGED", active: now.active, revision: now.revision, strictHeld: now.strictHeld, limitHeld: now.limitHeld };
    if (interrupted) message.notice = "The connection to Eclipse was interrupted. Pages are not checked until it is back.";
    const tabs = await chrome.tabs.query({}).catch(() => []);
    for (const tab of tabs) {
      // Tabs without the content script reject the message. That is expected.
      if (Number.isInteger(tab.id)) chrome.tabs.sendMessage(tab.id, message, { frameId: 0 }).catch(() => {});
    }
  }

  function enforcementActive() {
    const policy = enforcement.policy();
    return enforcement.connected() && Boolean(policy?.sessionActive || policy?.strictAlways || policy?.gate || enforcement.limitHeld());
  }

  // Tells the tab that is now in use, and the one that was. Several events arrive for one
  // change, and between two windows no window has the focus for a moment.
  let inUse = null;
  let focusTimer = null;

  function focusChanged() {
    clearTimeout(focusTimer);
    focusTimer = setTimeout(() => { void updateFocus(); }, 100);
  }

  async function updateFocus() {
    await enforcement.load();
    const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true }).catch(() => []);
    const window = tab && await chrome.windows.get(tab.windowId).catch(() => null);
    const now = window?.focused ? tab.id : null;
    // Quick changes skip steps, so every tab with a running check is told, not only the last one.
    const left = new Set([...contexts.values(), inUse].filter((id) => id !== null && id !== now));
    for (const id of left) chrome.tabs.sendMessage(id, { type: "ECLIPSE_INACTIVE" }, { frameId: 0 }).catch(() => {});
    inUse = now;
    if (now === null) return;
    const message = { type: "ECLIPSE_ACTIVE", active: enforcementActive(), revision: enforcement.policy()?.revision ?? null };
    chrome.tabs.sendMessage(now, message, { frameId: 0 }).catch(() => {});
  }

  return {
    focusChanged,
    updateFocus,
    // A closed tab or a new document does not need its answers any more. After a navigation
    // the tab is still the one in use.
    leaveTab(tabId) {
      for (const [context, tab] of [...contexts]) if (tab === tabId) cancel(context);
    },
    handles: (type) => REQUESTS.includes(type) || EXTENSION_PAGES.includes(type),
    handle,
    changed,
    route({ tabId, frameId, documentId }) {
      if (frameId !== 0 || !enforcementActive()) return;
      chrome.tabs.sendMessage(tabId, { type: "ECLIPSE_ROUTE" }, { documentId, frameId: 0 }).catch(() => {});
    }
  };
}
