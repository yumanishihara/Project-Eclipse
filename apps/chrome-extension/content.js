(() => {
  if (globalThis.top !== globalThis.self || !/^https?:$/.test(location.protocol)) return;
  let timer;
  let revision = 0;
  let lastSnapshot = null;

  async function capture(requestRevision) {
    const sourceUrl = location.href;
    try {
      const state = await chrome.runtime.sendMessage({ type: "GET_EXTRACTION_STATE", sourceUrl });
      if (state?.ok === true && state.extractionEnabled === false) lastSnapshot = null;
      if (requestRevision !== revision || location.href !== sourceUrl || state?.ok !== true
          || state.extractionEnabled !== true || typeof state.generation !== "string" || !state.generation) return;
      const helpers = globalThis.EclipseExtraction;
      const url = helpers.sanitizeURL(sourceUrl);
      if (!url) return;
      const payload = { url, ...helpers.extractPage(document), ...helpers.parseSearchQuery(sourceUrl) };
      if (requestRevision !== revision || location.href !== sourceUrl) return;
      // A non-security dedupe hint only: retain no readable page content, even before the next OFF handshake.
      const serialized = JSON.stringify([state.generation, payload]);
      let first = 2166136261;
      let second = 5381;
      for (let index = 0; index < serialized.length; index += 1) {
        const code = serialized.charCodeAt(index);
        first = Math.imul(first ^ code, 16777619);
        second = Math.imul(second, 33) ^ code;
      }
      const fingerprint = `${serialized.length}:${first >>> 0}:${second >>> 0}`;
      if (fingerprint === lastSnapshot) return;
      const response = await chrome.runtime.sendMessage({
        type: "PAGE_EXTRACTED", sourceUrl, generation: state.generation,
        payload: { ...payload, capturedAt: new Date().toISOString() }
      });
      if (response?.ok === true && requestRevision === revision && location.href === sourceUrl) lastSnapshot = fingerprint;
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
      try { sendResponse({ ok: true }); } catch { /* The worker's response channel may have closed. */ }
      return;
    }
    // A refresh carries no authority/generation; every capture obtains its own handshake.
    scheduleCapture();
  });
  globalThis.addEventListener("pageshow", (event) => { if (event.persisted) scheduleCapture(); });
  scheduleCapture();
})();
