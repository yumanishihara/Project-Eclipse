// Decides when a page needs an assessment and applies the result.
//
// Every navigation, content change or policy change starts a new "run". A run that
// is no longer the newest one never changes the page.
(() => {
  if (globalThis.top !== globalThis.self || !/^https?:$/.test(location.protocol)) return;
  const { excerpt, hasPasswordField, createOverlay } = globalThis.EclipseAssessment;
  // Dynamic pages set their title after the address. Wait for it, but not for long.
  const SETTLE_MS = 700;
  const LOAD_LIMIT_MS = 4000;
  const DEBOUNCE_MS = 150;
  const MAX_CONTENT_RUNS = 5;
  const MIN_CONTENT_INTERVAL_MS = 5000;

  let run = 0;
  let timer = null;
  let stale = true;
  let lastURL = null;
  let assessedTitle = null; // Set only while the title is worth watching.
  let contentRuns = 0;
  let retries = 0;
  let lastContentRun = 0;
  let blockedBy = null;
  let revision = null; // Of the policy that the current state is based on.
  let failed = false; // The AI gave no decision. Try again when it becomes available.

  const overlay = createOverlay(document, { onDispute: dispute });
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const pageTitle = () => document.title.replace(/^\s*\(\d+\+?\)\s*/, "").trim(); // Without "(3)" counters.

  async function send(message, limit) {
    try {
      return await Promise.race([chrome.runtime.sendMessage(message), wait(limit).then(() => null)]);
    } catch {
      return null; // For example after the extension was reloaded.
    }
  }

  function schedule(delay = DEBOUNCE_MS) {
    run += 1; // Invalidates a running assessment at once.
    stale = true;
    clearTimeout(timer);
    timer = setTimeout(() => { void assess(); }, delay);
  }

  function release() {
    blockedBy = null;
    overlay.clear();
  }

  function apply(decision) {
    if (decision?.action !== "block") return release();
    blockedBy = decision.source;
    overlay.blocked({ message: decision.message, assessmentId: decision.assessmentId, strict: decision.source === "strict" });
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

  async function assess() {
    const id = ++run;
    const url = location.href;
    const current = () => id === run && location.href === url;
    if (document.visibilityState !== "visible") return; // Assessed when the tab is shown.
    stale = false;
    const routeChanged = lastURL !== null && lastURL !== url;
    if (lastURL !== url) contentRuns = retries = 0;
    lastURL = url;
    assessedTitle = null;
    failed = false;

    const first = await send({ type: "ECLIPSE_PREFLIGHT", sourceUrl: url }, 6000);
    if (!current()) return;
    revision = first?.revision ?? first?.decision?.revision ?? null;
    if (first?.ok !== true || first.outcome !== "assess") {
      if (first?.code === "superseded" && again()) return;
      failed = first?.decision?.source === "fallback";
      return apply(first?.decision);
    }

    // An existing block stays until the new decision, so that content does not flash.
    if (overlay.kind() !== "blocked") overlay.assessing(first.display);
    await contentReady(current, routeChanged);
    if (!current()) return;
    if (hasPasswordField(document)) return release();
    const page = globalThis.EclipseExtraction.extractPage(document);
    const content = {
      title: page.title, description: page.metaDescription, headings: page.headings,
      excerpt: excerpt(document, first.excerptChars)
    };
    const result = await send({ type: "ECLIPSE_ASSESS", sourceUrl: url, content }, first.timeoutMs + 3000);
    if (!current()) return;
    if (result?.ok === true) {
      apply(result.decision);
      failed = result.decision.source === "fallback";
      if (failed) overlay.note(result.decision.message, 5000);
      assessedTitle = pageTitle();
    } else if (result?.code !== "superseded" || !again()) {
      failed = true;
      release();
      overlay.note("Eclipse could not check this page, so it is allowed.", 5000);
    }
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
    const result = await send({ type: "ECLIPSE_DISPUTE", sourceUrl: location.href, assessmentId, explanation }, 130000);
    if (result?.ok !== true) return { message: result?.message ?? "Eclipse could not check your explanation. Try again." };
    if (result.result.outcome !== "rejected" && id === run) {
      release();
      overlay.note(result.result.message, 6000);
    }
    return result.result;
  }

  // Same address, new content: for example the next video in a playlist or a late title.
  function checkContent() {
    if (assessedTitle === null || pageTitle() === assessedTitle || !pageTitle()) return;
    if (contentRuns >= MAX_CONTENT_RUNS || Date.now() - lastContentRun < MIN_CONTENT_INTERVAL_MS) return;
    contentRuns += 1;
    lastContentRun = Date.now();
    schedule(SETTLE_MS);
  }

  chrome.runtime.onMessage.addListener((message, sender) => {
    if (sender?.id !== chrome.runtime.id || sender.tab) return;
    if (message?.type === "ECLIPSE_ROUTE") {
      if (location.href !== lastURL) schedule();
    } else if (message?.type === "ECLIPSE_POLICY_CHANGED") {
      if (message.active) {
        if (message.revision !== revision || failed) schedule();
        return;
      }
      // Nothing is enforced any more, or only strict rules during an interruption.
      run += 1;
      revision = null;
      stale = true;
      clearTimeout(timer);
      if (!(message.strictHeld && blockedBy === "strict")) release();
    }
  });

  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible" && stale) schedule(0);
  });
  globalThis.addEventListener("pageshow", (event) => { if (event.persisted) schedule(0); });
  globalThis.addEventListener("popstate", () => { if (location.href !== lastURL) schedule(); });
  document.addEventListener("DOMContentLoaded", () => {
    if (document.head) new MutationObserver(checkContent).observe(document.head, { childList: true, subtree: true, characterData: true });
  });
  void assess();
})();
