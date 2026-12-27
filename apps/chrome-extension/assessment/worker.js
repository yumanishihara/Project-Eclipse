// The worker side of assessments: checks who asks, adds a trustworthy page identity,
// forwards the request and drops answers that no longer fit the page or the policy.
import "../extraction/search-query.js";

const REQUESTS = ["ECLIPSE_PREFLIGHT", "ECLIPSE_ASSESS", "ECLIPSE_DISPUTE"];
const EXTENSION_PAGES = ["GET_DESKTOP_STATUS", "OPEN_DESKTOP"];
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

  async function pageRequest(message, sender) {
    const { sanitizeURL, parseSearchQuery } = globalThis.EclipseExtraction;
    const { sourceUrl } = message;
    if (!fromPage(sender) || typeof sourceUrl !== "string" || sourceUrl.length > 32768) return failure("invalid", "Invalid request.");
    // Pages in private windows are never read or reported.
    if (sender.tab.incognito) return allow("private");
    await enforcement.load();
    connection.connect(); // Does nothing while a connection exists.
    if (!enforcement.connected()) return failure("desktop_unavailable", "Eclipse is not running.");
    const policy = enforcement.policy();
    if (!policy.sessionActive && !policy.strictAlways) return allow("inactive");
    const url = sanitizeURL(sourceUrl);
    if (!url || !await isCurrent(sender, sourceUrl)) return failure("superseded", "The page changed.");
    const context = `${sender.tab.id}:${sender.documentId}`.slice(0, 64);
    const page = { url, pageKey: await pageKey(sourceUrl) };

    if (message.type === "ECLIPSE_PREFLIGHT") {
      const answer = await connection.request("preflight", { page });
      if (!await fits(answer.revision ?? answer.decision?.revision)) return failure("superseded", "The policy changed.");
      const { display, excerptChars, timeoutMs } = enforcement.policy();
      return { ok: true, ...answer, display, excerptChars, timeoutMs };
    }
    if (message.type === "ECLIPSE_ASSESS") {
      if (!validContent(message.content)) return failure("invalid", "Invalid content.");
      const { searchQuery } = parseSearchQuery(sourceUrl);
      const decision = await connection.request("assess",
        { context, page, content: { ...message.content, searchQuery } }, policy.timeoutMs + 2000);
      return await fits(decision.revision) ? { ok: true, decision } : failure("superseded", "The page or policy changed.");
    }
    if (typeof message.assessmentId !== "string" || typeof message.explanation !== "string" || message.explanation.length > 500) {
      return failure("invalid", "Invalid explanation.");
    }
    const result = await connection.request("dispute",
      { context, assessmentId: message.assessmentId, explanation: message.explanation }, policy.timeoutMs + 2000);
    return { ok: true, result };

    // The page and the policy may have changed while the desktop application worked.
    async function fits(revision) {
      return revision === enforcement.policy()?.revision && enforcement.connected() && await isCurrent(sender, sourceUrl);
    }
  }

  function status() {
    const policy = enforcement.policy();
    const connected = enforcement.connected();
    return {
      ok: true, connection: connection.status(), strictHeld: enforcement.strictHeld(),
      sessionActive: connected && policy.sessionActive, sessionEndsAt: connected ? policy.sessionEndsAt : null,
      hasTasks: connected && policy.hasTasks, ai: connected ? policy.ai : null
    };
  }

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
      return status();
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
      strictHeld: enforcement.strictHeld(), usable: ["idle", "loading", "ready"].includes(policy?.ai.phase)
    };
    const relevant = now.active !== last.active || now.revision !== last.revision
      || now.strictHeld !== last.strictHeld || (now.usable && !last.usable);
    last = now;
    if (!relevant) return;
    const message = { type: "ECLIPSE_POLICY_CHANGED", active: now.active, revision: now.revision, strictHeld: now.strictHeld };
    const tabs = await chrome.tabs.query({}).catch(() => []);
    for (const tab of tabs) {
      // Tabs without the content script reject the message. That is expected.
      if (Number.isInteger(tab.id)) chrome.tabs.sendMessage(tab.id, message, { frameId: 0 }).catch(() => {});
    }
  }

  function enforcementActive() {
    const policy = enforcement.policy();
    return enforcement.connected() && Boolean(policy?.sessionActive || policy?.strictAlways);
  }

  return {
    handles: (type) => REQUESTS.includes(type) || EXTENSION_PAGES.includes(type),
    handle,
    changed,
    route({ tabId, frameId, documentId }) {
      if (frameId !== 0 || !enforcementActive()) return;
      chrome.tabs.sendMessage(tabId, { type: "ECLIPSE_ROUTE" }, { documentId, frameId: 0 }).catch(() => {});
    }
  };
}
