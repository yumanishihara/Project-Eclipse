(() => {
  "use strict";

  const status = document.getElementById("status");
  const metadata = document.getElementById("metadata");
  const refresh = document.getElementById("refresh");
  const messages = {
    ready: "Ready",
    loading: "Waiting for current page metadata...",
    disabled: "Page extraction is off. Enable it in the Eclipse popup.",
    unavailable: "Metadata unavailable on this page.",
    no_snapshot: "No current metadata yet. If needed, reload this eligible page or check site access.",
    no_active_tab: "No active tab in this window.",
    error: "Could not read current metadata. Try Refresh."
  };
  const id = (value) => Number.isInteger(value) && value >= 0;
  let windowId = null;
  let expectedTab = null;
  let epoch = 0;
  let timer = null;
  let stopped = false;
  let suspended = false;
  let initialized = false;
  let validateWindow = true;
  let consentBlocked = false;
  let optOutPending = false;
  let newConsent = false;
  let recoveryUsed = false;
  const removers = [];

  function clear(state) {
    metadata.replaceChildren();
    status.textContent = messages[state];
  }

  function invalidate(state = consentBlocked ? "disabled" : "loading", reconcile = false) {
    epoch += 1;
    recoveryUsed = false;
    clear(state);
    if (timer !== null) clearTimeout(timer);
    timer = null;
    if (!stopped && !suspended && initialized) {
      timer = setTimeout(() => {
        timer = null;
        void read(reconcile);
      }, 75);
    }
  }

  function selectionChanged(tabId, reconcile) {
    // One coalesced recovery read for a silently changed selection, never a polling loop.
    const retry = !recoveryUsed;
    expectedTab = tabId;
    invalidate(undefined, reconcile);
    recoveryUsed = true;
    if (!retry && timer !== null) { clearTimeout(timer); timer = null; }
  }

  function validData(data) {
    const fields = ["url", "title", "metaDescription", "headings", "searchQuery", "searchProvider", "capturedAt"];
    const text = (value, max) => typeof value === "string" && value.length <= max
      && value === value.replace(/\s+/g, " ").trim();
    if (!data || typeof data !== "object" || Array.isArray(data)
      || Object.keys(data).length !== fields.length || !fields.every((key) => Object.hasOwn(data, key))
      || !text(data.url, 2048) || !text(data.title, 200)
      || (data.metaDescription !== null && (!text(data.metaDescription, 500) || !data.metaDescription))
      || !Array.isArray(data.headings) || data.headings.length > 15
      || data.headings.some((heading) => !text(heading, 200) || !heading)
      || new Set(data.headings).size !== data.headings.length
      || typeof data.capturedAt !== "string" || data.capturedAt.length !== 24
      || !Number.isFinite(Date.parse(data.capturedAt))
      || new Date(data.capturedAt).toISOString() !== data.capturedAt) return false;
    try {
      const url = new URL(data.url);
      if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.search || url.hash) return false;
    } catch { return false; }
    return (data.searchQuery === null && data.searchProvider === null)
      || (text(data.searchQuery, 500) && Boolean(data.searchQuery)
        && ["Google", "Bing", "DuckDuckGo", "Yahoo", "YouTube"].includes(data.searchProvider));
  }

  function element(tag, text) {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function render(data) {
    const page = element("dl");
    const pair = (list, label, value) => list.append(element("dt", label), element("dd", value));
    pair(page, "Title", data.title || "Untitled");
    pair(page, "URL", data.url);
    pair(page, "Description", data.metaDescription ?? "Not provided");
    const headings = element("ul");
    for (const heading of data.headings) headings.append(element("li", heading));
    const search = element("dl");
    if (data.searchProvider === null) {
      pair(search, "Provider / Query", "No recognized search query");
    } else {
      pair(search, "Provider", data.searchProvider);
      pair(search, "Query", data.searchQuery);
    }
    const capture = element("dl");
    pair(capture, "Captured (UTC)", data.capturedAt);
    metadata.replaceChildren(element("h2", "Page"), page, element("h2", "Headings"),
      data.headings.length ? headings : element("p", "No relevant headings found"),
      element("h2", "Search"), search, capture);
    status.textContent = messages.ready;
  }

  async function activeTab(boundWindow) {
    const tabs = await chrome.tabs.query({ active: true, windowId: boundWindow });
    if (!Array.isArray(tabs) || tabs.length > 1) throw new Error("Unavailable selection.");
    if (!tabs.length) return null;
    if (!id(tabs[0].id) || tabs[0].windowId !== boundWindow) throw new Error("Unavailable selection.");
    return tabs[0].id;
  }

  async function read(reconcile = false) {
    const requestEpoch = epoch;
    const boundWindow = windowId;
    const current = () => !stopped && !suspended && epoch === requestEpoch && windowId === boundWindow;
    if (!id(boundWindow)) { clear("unavailable"); return; }
    try {
      if (validateWindow) {
        const own = await chrome.windows.getCurrent();
        if (!current()) return;
        if (own?.id !== boundWindow) { clear("unavailable"); return; }
        validateWindow = false;
      }
      const tabId = await activeTab(boundWindow);
      if (!current()) return;
      if (expectedTab !== null && tabId !== expectedTab) {
        selectionChanged(tabId, reconcile);
        return;
      }
      expectedTab = tabId;
      // Explicit reconciliation can recover a missed consent notification, never enable collection.
      if ((consentBlocked || optOutPending) && !reconcile) { clear("disabled"); return; }
      const response = await chrome.runtime.sendMessage({ type: "GET_ACTIVE_TAB_EXTRACTION", windowId: boundWindow });
      if (!current()) return;
      // The post-response query is awaited too: an activation during it invalidates this epoch.
      const selected = await activeTab(boundWindow);
      if (!current()) return;
      if (selected !== tabId) {
        selectionChanged(selected, reconcile);
        return;
      }
      if (!response || response.ok !== true || response.windowId !== boundWindow
        || (response.tabId !== tabId && !(response.status === "disabled" && response.tabId === null))
        || !Object.hasOwn(messages, response.status) || response.status === "error"
        || (response.status === "ready" ? !validData(response.data) : response.data !== null)
        || (response.status === "ready" && tabId === null)) {
        clear("error");
        return;
      }
      if (optOutPending && !reconcile) { clear("disabled"); return; }
      if (response.status === "disabled") consentBlocked = true;
      else if (reconcile) {
        // A fresh authoritative read also reconciles a missed pending-marker removal.
        consentBlocked = false;
        optOutPending = false;
      }
      if (response.status === "ready") render(response.data);
      else clear(response.status);
    } catch {
      if (current()) clear("error");
    }
  }

  function listen(event, callback) {
    event.addListener(callback);
    removers.push(() => event.removeListener(callback));
  }

  function domListen(target, type, callback) {
    target.addEventListener(type, callback);
    removers.push(() => target.removeEventListener(type, callback));
  }

  function relevantMovement(tabId) {
    // A newly selected attached tab is handled by onActivated. Background tab-list
    // changes must not clear an unrelated current view or trigger metadata reads.
    if (tabId === expectedTab) {
      expectedTab = null;
      invalidate();
    }
  }

  function resume() {
    if (stopped) return;
    suspended = false;
    validateWindow = true;
    expectedTab = null;
    invalidate(undefined, true);
  }

  function stop() {
    stopped = true;
    invalidate("unavailable");
    for (const remove of removers.splice(0)) remove();
    refresh.disabled = true;
  }

  // Register everything before the first awaited API, including consent barriers.
  listen(chrome.tabs.onActivated, (info) => {
    if (info.windowId !== windowId) return;
    expectedTab = id(info.tabId) ? info.tabId : null;
    invalidate();
  });
  listen(chrome.tabs.onUpdated, (tabId, change, tab) => {
    if (tabId === expectedTab && (tab?.windowId === undefined || tab.windowId === windowId)
      && (Object.hasOwn(change, "url") || ["loading", "complete"].includes(change.status))) invalidate();
  });
  for (const name of ["onBeforeNavigate", "onCommitted", "onHistoryStateUpdated", "onReferenceFragmentUpdated", "onErrorOccurred"]) {
    listen(chrome.webNavigation[name], (details) => {
      if (details.tabId === expectedTab && details.frameId === 0) invalidate();
    });
  }
  for (const name of ["onAdded", "onRemoved"]) {
    listen(chrome.permissions[name], (change) => {
      if (Array.isArray(change?.origins) && change.origins.length) invalidate(undefined, true);
    });
  }
  listen(chrome.storage.onChanged, (changes, area) => {
    if (area === "local" && Object.hasOwn(changes, "extractionEnabled")) {
      newConsent = changes.extractionEnabled.newValue === true;
      consentBlocked = !newConsent || optOutPending;
      invalidate();
    } else if (area === "session" && Object.hasOwn(changes, "extractionOptOutPending")) {
      optOutPending = changes.extractionOptOutPending.newValue === true;
      if (optOutPending) { consentBlocked = true; newConsent = false; }
      else if (newConsent) consentBlocked = false;
      invalidate();
    } else if (area === "session" && expectedTab !== null
      && ["pageSnapshot:", "pageNavigation:"].some((prefix) => Object.hasOwn(changes, prefix + expectedTab))) invalidate();
  });
  listen(chrome.tabs.onRemoved, relevantMovement);
  listen(chrome.tabs.onReplaced, (added, removed) => {
    if (removed === expectedTab || added === expectedTab) { expectedTab = null; invalidate(); }
  });
  listen(chrome.tabs.onAttached, relevantMovement);
  listen(chrome.tabs.onDetached, relevantMovement);
  listen(chrome.windows.onRemoved, (removed) => { if (removed === windowId) stop(); });
  domListen(refresh, "click", () => { validateWindow = true; invalidate(undefined, true); });
  domListen(window, "focus", resume);
  domListen(document, "visibilitychange", () => {
    if (document.visibilityState === "visible") resume();
    else { suspended = true; invalidate(); }
  });
  domListen(window, "pageshow", resume);
  domListen(window, "pagehide", (event) => {
    if (!event.persisted) stop();
    else { suspended = true; invalidate(); }
  });

  void (async () => {
    try {
      const bindingEpoch = epoch;
      const own = await chrome.windows.getCurrent();
      if (stopped) return;
      if (!id(own?.id)) { stop(); return; }
      const loaded = new URL(location.href);
      const instance = loaded.searchParams.get("panelInstance");
      const bound = new URL(chrome.runtime.getURL("sidepanel/sidepanel.html"));
      bound.searchParams.set("windowId", String(own.id));
      bound.searchParams.set("panelInstance", instance ?? "");
      if (!/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(instance ?? "") || loaded.href !== bound.href) {
        bound.searchParams.set("panelInstance", crypto.randomUUID());
        // A query navigation creates a new document: Chrome may retain the initial
        // sender URL across same-document history changes. Bootstrap never reads metadata.
        stop();
        clear("loading");
        try { location.replace(bound.href); } catch { clear("unavailable"); }
        return;
      }
      windowId = own.id;
      validateWindow = epoch !== bindingEpoch;
      initialized = true;
      invalidate();
    } catch { if (!stopped) stop(); }
  })();
})();
