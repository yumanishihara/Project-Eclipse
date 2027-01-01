// Decides when a page needs an assessment and applies the result.
//
// Every navigation, content change or policy change starts a new "run". A run that
// is no longer the newest one never changes the page. Leaving the tab or the window
// also ends a run, and the desktop application stops working on it.
//
// After an assessment the page is watched: changes of the document are only counted, and
// the page is read again at limited intervals, each time after asking the desktop
// application whether that is still allowed.
//
// A decision about an Incognito page ends as soon as the page is not in use. A cover that is
// visible at that moment stays, but says nothing about the page, and the next visit starts with
// a new check.
(() => {
  if (globalThis.top !== globalThis.self || !/^https?:$/.test(location.protocol)) return;
  const { excerpt, visible, hasPasswordField, stableTitle, changed, createOverlay } = globalThis.EclipseAssessment;
  // Dynamic pages set their title after the address. Wait for it, but not for long.
  const SETTLE_MS = 700;
  const LOAD_LIMIT_MS = 4000;
  const DEBOUNCE_MS = 150;
  // Between two looks at the same address. The interval grows while nothing important
  // changes and on pages that never stop changing.
  const MIN_CHECK_MS = 5000;
  const MAX_CHECK_MS = 60000;
  const IDLE_CHECK_MS = 30000;
  const QUICK_CHANGES = 5;
  // A page without a decision is tried again by itself, each time after a longer pause.
  const RETRY_MS = 15000;
  const MAX_RETRY_MS = 240000;
  const FAILED = "Eclipse could not check this page, so it is allowed.";

  // Unknown counts as Incognito.
  const incognito = chrome.extension?.inIncognitoContext !== false;

  let run = 0;
  let timer = null;
  let stale = true;
  let inactive = false; // Another tab or window is in use.
  let waiting = false; // The desktop application works on a request of this page.
  let lastURL = null;
  let revision = null; // Of the policy that the current state is based on.
  let failed = false; // The AI gave no decision. Try again when it becomes available.
  let retries = 0;
  let failures = 0; // In a row, for this address.
  let retryAt = 0; // Independent of the looks at the content, which would postpone it again and again.
  let explained = null; // The reason that was shown last for this address.
  let blockedBy = null;
  let state = { state: "none", message: "" }; // For the popup.

  let sample = null; // What the last decision was based on. Set only while the page is watched.
  let dirty = false;
  let quiet = 0;
  let changes = 0;
  let lastCheck = 0;

  const overlay = createOverlay(document, { onDispute: dispute, onOpen: () => send({ type: "ECLIPSE_OPEN" }, 6000) });
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const pageTitle = () => stableTitle(document.title);
  const inView = () => document.visibilityState === "visible" && !inactive;

  // For browsers that do not identify documents themselves, see browser.js.
  const name = Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, "0")).join("");

  async function send(message, limit) {
    try {
      return await Promise.race([chrome.runtime.sendMessage({ ...message, document: name }), wait(limit).then(() => null)]);
    } catch {
      return null; // For example after the extension was reloaded.
    }
  }

  // Ends the current run. Its answer would be ignored, so nobody needs to work on it.
  function invalidate() {
    run += 1;
    stale = true;
    clearTimeout(timer);
    if (!waiting) return;
    waiting = false;
    void send({ type: "ECLIPSE_CANCEL" }, 1000);
  }

  function schedule(delay = DEBOUNCE_MS) {
    invalidate();
    timer = setTimeout(() => { void assess(); }, delay);
  }

  function release() {
    blockedBy = null;
    overlay.clear();
  }

  function apply(decision) {
    failures = 0;
    explained = null;
    const source = decision?.source ?? "none";
    const blocked = decision?.action === "block";
    state = { state: source === "ai" || source === "cache" ? "checked" : source === "fallback" ? "unchecked" : source, blocked, message: decision?.message ?? "" };
    if (!blocked) return release();
    blockedBy = source;
    overlay.blocked({ message: decision.message, assessmentId: decision.assessmentId, source });
  }

  // The page stays open, and the user learns that it was not checked.
  function unchecked(message, kind = "failed", show = true) {
    release();
    failed = true;
    failures += 1;
    retryAt = Date.now() + Math.min(RETRY_MS * 2 ** (failures - 1), MAX_RETRY_MS);
    state = { state: kind, blocked: false, message };
    if (!show || !message || message === explained) return;
    explained = message;
    overlay.note(message, 5000);
  }

  // Resolves when the document is parsed and its title stopped changing.
  async function contentReady(current, routeChanged) {
    const limit = Date.now() + LOAD_LIMIT_MS;
    while (document.readyState === "loading" && Date.now() < limit && current()) await wait(50);
    const before = pageTitle();
    if (!routeChanged && before && document.readyState === "complete") return;
    const settled = Date.now() + SETTLE_MS;
    while (Date.now() < Math.min(settled, limit) && current()) await wait(100);
    // A new route with an empty title needs a little longer.
    while (!pageTitle() && Date.now() < limit && current()) await wait(100);
  }

  function read(excerptChars) {
    const page = globalThis.EclipseExtraction.extractPage(document, visible);
    return { title: page.title, description: page.metaDescription, headings: page.headings, excerpt: excerpt(document, excerptChars) };
  }

  // With `previous`, the page is assessed only if its content differs from it.
  async function assess(previous = null) {
    clearTimeout(timer);
    const id = ++run;
    const url = location.href;
    const current = () => id === run && location.href === url && inView();
    // If the tab was left meanwhile, the page still needs a decision when it is used again.
    const ended = () => {
      if (current()) return false;
      if (id === run) stale = true;
      return true;
    };
    if (!inView()) { // Assessed when the tab is used.
      stale = true;
      if (document.visibilityState === "visible") void applyRules(id, url);
      return;
    }
    stale = false;
    const routeChanged = lastURL !== null && lastURL !== url;
    if (lastURL !== url) {
      retries = quiet = changes = failures = 0;
      explained = null;
    }
    lastURL = url;
    lastCheck = Date.now();
    dirty = false;
    if (!previous) {
      sample = null;
      failed = false;
      state = { state: "pending", message: "" };
    }

    const first = await send({ type: "ECLIPSE_PREFLIGHT", sourceUrl: url }, 6000);
    if (ended()) return;
    if (first?.code === "inactive") { stale = true; return; }
    if (previous && first?.ok !== true) return; // The earlier decision stays until there is a new one.
    revision = first?.revision ?? first?.decision?.revision ?? null;
    if (first?.ok !== true) {
      if (first?.code === "superseded" && again()) return;
      // Without a session nobody expects a check.
      if (first?.code === "desktop_unavailable") return unchecked(first.message, "failed", false);
      return unchecked(first?.code === "interrupted" ? first.message : FAILED);
    }
    if (first.outcome !== "assess") {
      sample = null;
      if (first.decision?.source !== "fallback") return apply(first.decision);
      return unchecked(first.decision.message, "unchecked", first.announce === true);
    }

    // An existing block stays until the new decision, so that content does not flash.
    if (!previous && overlay.kind() !== "blocked") overlay.assessing(first.display);
    if (!previous) await contentReady(current, routeChanged);
    if (ended()) return;
    if (hasPasswordField(document)) {
      sample = { title: "", description: null, headings: [], excerpt: "" };
      state = { state: "private", blocked: false, message: "" };
      return release();
    }
    const content = read(first.excerptChars);
    if (previous) {
      if (!changed(previous, content)) { quiet += 1; return; }
      quiet = 0;
      changes += 1;
      failed = false;
      if (overlay.kind() !== "blocked") overlay.assessing(first.display);
    }
    waiting = true;
    const result = await send({ type: "ECLIPSE_ASSESS", sourceUrl: url, content }, first.timeoutMs + 3000);
    if (id === run) waiting = false;
    if (ended()) return;
    if (result === null) void send({ type: "ECLIPSE_CANCEL" }, 1000);
    if (result?.ok === true) {
      sample = content;
      if (result.decision.source === "fallback") unchecked(result.decision.message, "failed");
      else apply(result.decision);
      if (result.notice && !blockedBy) overlay.note(result.notice, 10000);
    } else if (result?.code === "inactive") {
      stale = true;
    } else if (result?.code !== "superseded" || !again()) {
      unchecked(FAILED);
    }
  }

  // A visible page in a window that is not in use, for example a video next to another window.
  // The rules of the user apply there too, but the page is not read.
  async function applyRules(id, url) {
    const answer = await send({ type: "ECLIPSE_PREFLIGHT", sourceUrl: url }, 6000);
    if (id !== run || location.href !== url || inView()) return;
    const byRule = ["strict", "limit", "gate"];
    if (answer?.ok === true && byRule.includes(answer.decision?.source)) apply(answer.decision);
    else if (answer !== null && byRule.includes(blockedBy)) release();
  }

  // This page is visible, but another window was in use. If the browser did not report the return,
  // the page would stay without a check.
  async function confirmInactive() {
    lastCheck = Date.now();
    const answer = await send({ type: "ECLIPSE_PREFLIGHT", sourceUrl: location.href }, 6000);
    if (!inactive || answer?.outcome !== "assess") return;
    inactive = false;
    schedule(0);
  }

  // Something changed while Eclipse checked the page: ask again, with a limit.
  function again() {
    if (retries >= 5) return false;
    retries += 1;
    schedule(DEBOUNCE_MS * 2 ** retries);
    return true;
  }

  async function dispute(assessmentId, explanation) {
    const id = run;
    const url = location.href;
    const result = await send({ type: "ECLIPSE_DISPUTE", sourceUrl: url, assessmentId, explanation }, 130000);
    if (result?.ok !== true) {
      return { message: result?.code === "superseded" ? "The page, your tasks or the session changed meanwhile. Reload the page."
        : result?.message ?? "Eclipse could not check your explanation. Try again." };
    }
    if (result.result.outcome !== "rejected" && location.href === url) {
      if (id === run) {
        release();
        state = { state: "override", blocked: false, message: result.result.message };
        sample = null;
        overlay.note(result.result.message, 6000);
      } else schedule(); // The page is allowed now, but another run is in charge.
    }
    return result.result;
  }

  // Same address, new content: for example the next video in a playlist or a late title.
  function watch() {
    if (!chrome.runtime?.id) return retire();
    const elapsed = Date.now() - lastCheck;
    if (inactive && elapsed >= IDLE_CHECK_MS && document.visibilityState === "visible") return void confirmInactive();
    if (waiting || !inView()) return;
    // The first check did not take place, or it had no result.
    if ((stale && elapsed >= RETRY_MS) || (failed && Date.now() >= retryAt)) return void assess();
    if (!sample || stale) return;
    const interval = Math.min(MIN_CHECK_MS * 2 ** Math.max(quiet, changes - QUICK_CHANGES, 0), MAX_CHECK_MS);
    if (pageTitle() && pageTitle() !== stableTitle(sample.title) && changes < QUICK_CHANGES && elapsed >= MIN_CHECK_MS) {
      // The other parts of the page follow the title.
      const previous = sample;
      lastCheck = Date.now();
      clearTimeout(timer);
      timer = setTimeout(() => { if (sample === previous) void assess(previous); }, SETTLE_MS);
    } else if ((dirty && elapsed >= interval) || elapsed >= Math.max(interval, IDLE_CHECK_MS)) {
      void assess(sample);
    }
  }

  // The extension was restarted, turned off or removed, for example because the permission for
  // Incognito windows changed. Nobody can lift a block of this script any more.
  function retire() {
    clearInterval(watching);
    observer.disconnect();
    invalidate();
    sample = null;
    release();
  }

  function leave() {
    if (incognito && ["ai", "cache"].includes(blockedBy)) {
      invalidate();
      sample = null;
      state = { state: "none", blocked: true, message: "" };
      overlay.blocked({ message: "Eclipse checks this page again when you use it.", assessmentId: null, source: "waiting" });
      return;
    }
    if (incognito && !blockedBy) {
      invalidate();
      sample = null;
      state = { state: "none", message: "" };
    }
    if (waiting || state.state === "pending") {
      invalidate();
      if (overlay.kind() === "assessing" || overlay.kind() === "note") overlay.clear();
    }
  }

  chrome.runtime.onMessage.addListener((message, sender, respond) => {
    if (sender?.id !== chrome.runtime.id || sender.tab) return;
    if (message?.type === "ECLIPSE_PAGE_STATE") {
      respond(state);
    } else if (message?.type === "ECLIPSE_ROUTE") {
      if (location.href !== lastURL) schedule();
    } else if (message?.type === "ECLIPSE_INACTIVE") {
      inactive = true;
      leave();
    } else if (message?.type === "ECLIPSE_ACTIVE") {
      inactive = false;
      if (!message.active) return;
      if (stale || failed || message.revision !== revision || location.href !== lastURL) schedule(0);
      else if (dirty && sample && !waiting) void assess(sample); // It may have changed in the background.
    } else if (message?.type === "ECLIPSE_POLICY_CHANGED") {
      if (message.active) {
        if (message.revision !== revision || failed) schedule();
        return;
      }
      // Nothing is enforced any more, or only the user's own rules during an interruption.
      invalidate();
      revision = null;
      sample = null;
      state = { state: "none", message: "" };
      if (!(message.strictHeld && blockedBy === "strict") && !(message.limitHeld && blockedBy === "limit")) release();
      if (message.notice && inView() && overlay.kind() === "none") overlay.note(message.notice, 8000);
    }
  });

  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState !== "visible") leave();
    else if (stale) schedule(0);
  });
  globalThis.addEventListener("pageshow", (event) => { if (event.persisted) schedule(0); });
  globalThis.addEventListener("pagehide", leave);
  globalThis.addEventListener("popstate", () => { if (location.href !== lastURL) schedule(); });
  const observer = new MutationObserver(() => { dirty = true; });
  observer.observe(document, { childList: true, subtree: true, characterData: true });
  const watching = setInterval(watch, 1000);
  void assess();
})();
