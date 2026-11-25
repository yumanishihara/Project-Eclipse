(() => {
  if (globalThis.top !== globalThis.self || !/^https?:$/.test(location.protocol)) return;
  let timer;
  let revision = 0;
  let lastSnapshot = null;
  let selection = null;

  function fingerprint(value) {
    const serialized = JSON.stringify(value);
    let first = 2166136261;
    let second = 5381;
    for (let index = 0; index < serialized.length; index += 1) {
      const code = serialized.charCodeAt(index);
      first = Math.imul(first ^ code, 16777619);
      second = Math.imul(second, 33) ^ code;
    }
    return `${serialized.length}:${first >>> 0}:${second >>> 0}`;
  }

  function chooseCapture(sourceUrl, url) {
    const helpers = globalThis.EclipseExtraction;
    const page = helpers.collectPage(document);
    const search = helpers.parseSearchQuery(sourceUrl);
    const identity = fingerprint([sourceUrl, page.title, page.headings, search, page.words]);
    if (selection?.fingerprint !== identity) {
      selection = {
        fingerprint: identity,
        payload: { url, title: page.title, headings: page.headings,
          ...helpers.sampleExcerpt(page.words), ...search, capturedAt: new Date().toISOString() },
        pending: null
      };
    }
    // Only the bounded chosen payload survives this synchronous call, never the pool/raw URL.
    return selection;
  }

  async function capture(requestRevision) {
    const sourceUrl = location.href;
    try {
      const state = await chrome.runtime.sendMessage({ type: "GET_EXTRACTION_STATE", sourceUrl });
      if (requestRevision !== revision || location.href !== sourceUrl) return;
      if (state?.ok === true && state.extractionEnabled === false) {
        lastSnapshot = null;
        selection = null;
      }
      if (state?.ok !== true
          || state.extractionEnabled !== true || typeof state.generation !== "string" || !state.generation) return;
      const helpers = globalThis.EclipseExtraction;
      const url = helpers.sanitizeURL(sourceUrl);
      if (!url) return;
      const selected = chooseCapture(sourceUrl, url);
      if (requestRevision !== revision || location.href !== sourceUrl) return;
      const acknowledgement = fingerprint([state.generation, selected.fingerprint]);
      if (acknowledgement === lastSnapshot || selected.pending === state.generation) return;
      selected.pending = state.generation;
      try {
        const response = await chrome.runtime.sendMessage({
          type: "PAGE_EXTRACTED", sourceUrl, generation: state.generation, payload: selected.payload
        });
        if (response?.ok === true && selection === selected && selected.pending === state.generation
          && location.href === sourceUrl) lastSnapshot = acknowledgement;
      } finally {
        if (selected.pending === state.generation) selected.pending = null;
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
      selection = null;
      try { sendResponse({ ok: true }); } catch { /* The worker's response channel may have closed. */ }
      return;
    }
    // A refresh carries no authority/generation; every capture obtains its own handshake.
    scheduleCapture();
  });
  globalThis.addEventListener("pageshow", (event) => { if (event.persisted) scheduleCapture(); });
  scheduleCapture();
})();
