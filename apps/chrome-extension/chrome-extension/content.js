(() => {
  if (globalThis.top !== globalThis.self || !/^https?:$/.test(location.protocol)) return;
  let timer;
  let revision = 0;
  let lastSnapshot = null;
  let currentCapture = null;

  function prepareCapture(sourceUrl, url, generation) {
    const helpers = globalThis.EclipseExtraction;
    const page = helpers.extractPage(document);
    const search = helpers.parseSearchQuery(sourceUrl);
    const metadata = { url, title: page.title, metaDescription: page.metaDescription,
      headings: page.headings, searchQuery: search.searchQuery, searchProvider: search.searchProvider };
    const comparison = JSON.stringify(metadata);
    if (currentCapture?.generation !== generation
        || currentCapture?.comparison !== comparison) {
      currentCapture = {
        generation, comparison,
        payload: { ...metadata, capturedAt: new Date().toISOString() },
        pending: false
      };
      lastSnapshot = null;
    }
    // The authorized generation identifies the current document/route without retaining its raw URL.
    // Compare exact bounded metadata, excluding time; retries retain the original payload and time.
    return currentCapture;
  }

  async function capture(requestRevision) {
    const sourceUrl = location.href;
    try {
      const state = await chrome.runtime.sendMessage({ type: "GET_EXTRACTION_STATE", sourceUrl });
      if (requestRevision !== revision || location.href !== sourceUrl) return;
      if (state?.ok === true && state.extractionEnabled === false) {
        lastSnapshot = null;
        currentCapture = null;
      }
      if (state?.ok !== true
          || state.extractionEnabled !== true || typeof state.generation !== "string" || !state.generation) return;
      const helpers = globalThis.EclipseExtraction;
      const url = helpers.sanitizeURL(sourceUrl);
      if (!url) return;
      const selected = prepareCapture(sourceUrl, url, state.generation);
      if (requestRevision !== revision || location.href !== sourceUrl) return;
      if (selected === lastSnapshot || selected.pending) return;
      selected.pending = true;
      try {
        const response = await chrome.runtime.sendMessage({
          type: "PAGE_EXTRACTED", sourceUrl, generation: state.generation, payload: selected.payload
        });
        if (response?.ok === true && currentCapture === selected && selected.pending
          && location.href === sourceUrl) lastSnapshot = selected;
      } finally {
        selected.pending = false;
      }
    } catch { /* Unavailable worker or document: wait for the next explicit trigger. */ }
  }

  function scheduleCapture() {
    revision += 1;
    clearTimeout(timer);
    const requestRevision = revision;
    timer = setTimeout(() => { timer = undefined; void capture(requestRevision); }, 350);
  }

  chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
    if (!["REFRESH_EXTRACTION", "STOP_EXTRACTION"].includes(message?.type) || sender?.id !== chrome.runtime.id) return;
    if (sender.url !== undefined && sender.url !== chrome.runtime.getURL("background.js")) return;
    if (message.type === "STOP_EXTRACTION") {
      revision += 1;
      clearTimeout(timer);
      timer = undefined;
      lastSnapshot = null;
      currentCapture = null;
      try { sendResponse({ ok: true }); } catch { /* The worker's response channel may have closed. */ }
      return;
    }
    // A refresh carries no authority/generation; every capture obtains its own handshake.
    scheduleCapture();
  });
  globalThis.addEventListener("pageshow", (event) => { if (event.persisted) scheduleCapture(); });
  scheduleCapture();
})();
