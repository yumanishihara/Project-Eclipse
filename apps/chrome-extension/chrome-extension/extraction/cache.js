import "./search-query.js";

const SNAPSHOT = "pageSnapshot:";
const NAVIGATION = "pageNavigation:";
const OPT_OUT_PENDING = "extractionOptOutPending";
const MAX_RECORDS = 100;
const MAX_BYTES = 48 * 1024;
const text = (value) => typeof value === "string" && value === value.replace(/\s+/g, " ").trim();
const eligible = (value) => typeof value === "string" && value.length <= 32768 && /^https?:\/\//.test(value);
const bytes = (value) => new TextEncoder().encode(JSON.stringify(value)).length;

async function routeKey(url) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(url));
  return Array.from(new Uint8Array(digest), (part) => part.toString(16).padStart(2, "0")).join("");
}

export function validateSnapshot(payload, sourceUrl) {
  const { sanitizeURL, parseSearchQuery } = globalThis.EclipseExtraction;
  const fields = ["url", "title", "metaDescription", "headings", "searchQuery", "searchProvider", "capturedAt"];
  if (!payload || typeof payload !== "object" || Array.isArray(payload)
    || Object.keys(payload).length !== fields.length || !fields.every((key) => Object.hasOwn(payload, key))
    || bytes(payload) > MAX_BYTES || !sanitizeURL(sourceUrl) || payload.url !== sanitizeURL(sourceUrl)
    || typeof payload.url !== "string" || payload.url.length > 2048
    || !text(payload.title) || payload.title.length > 200
    || (payload.metaDescription !== null && (!text(payload.metaDescription) || !payload.metaDescription || payload.metaDescription.length > 500))
    || !Array.isArray(payload.headings) || payload.headings.length > 15
    || payload.headings.some((heading) => !text(heading) || !heading || heading.length > 200)
    || new Set(payload.headings).size !== payload.headings.length
    || typeof payload.capturedAt !== "string" || payload.capturedAt.length !== 24
    || !Number.isFinite(Date.parse(payload.capturedAt))
    || new Date(payload.capturedAt).toISOString() !== payload.capturedAt) {
    throw new Error("Invalid extraction.");
  }
  const search = parseSearchQuery(sourceUrl);
  if (payload.searchQuery !== search.searchQuery || payload.searchProvider !== search.searchProvider) {
    throw new Error("Invalid submitted search.");
  }
  return Object.fromEntries(fields.map((key) => [key, payload[key]]));
}

export function createExtractionController() {
  let queue = Promise.resolve();
  let initialized = false;
  let failClosed = false;
  // Synchronous barriers close the gap while queued API writes are in progress.
  const barriers = new Map();

  function enqueue(operation) {
    const result = queue.then(operation).catch(() => ({
      ok: false,
      error: "Unable to verify page extraction or clear temporary data. Retry; collection is unavailable until confirmed."
    }));
    queue = result.then(() => {}, () => {});
    return result;
  }

  async function purge() {
    const all = await chrome.storage.session.get(null);
    const keys = Object.keys(all).filter((key) => key.startsWith(SNAPSHOT) || key.startsWith(NAVIGATION));
    if (keys.length) await chrome.storage.session.remove(keys);
  }

  async function cancelCaptures() {
    // Query IDs only; reading tab URLs/titles would require unnecessary tabs access.
    const tabs = await chrome.tabs.query({});
    const all = await chrome.storage.session.get(null);
    const targets = tabs.filter((tab) => Number.isInteger(tab.id))
      .map((tab) => ({ tabId: tab.id, options: { frameId: 0 } }));
    for (const [key, meta] of Object.entries(all)) {
      if (key.startsWith(NAVIGATION) && typeof meta.documentId === "string") {
        targets.push({ tabId: Number(key.slice(NAVIGATION.length)), options: { documentId: meta.documentId, frameId: 0 } });
      }
    }
    await Promise.all(targets.map(async ({ tabId, options }) => {
      let response;
      try {
        response = await chrome.tabs.sendMessage(tabId, { type: "STOP_EXTRACTION" }, options);
      } catch { return; } // No receiver/unloaded document: there is no reachable script to stop.
      if (response?.ok !== true) throw new Error("Capture cancellation unconfirmed.");
    }));
  }

  async function finishOptOut() {
    failClosed = true;
    let failed = false;
    // A session-only intent survives worker suspension even when local.set rejects.
    try { await chrome.storage.session.set({ [OPT_OUT_PENDING]: true }); } catch { failed = true; }
    try { await chrome.storage.local.set({ extractionEnabled: false }); } catch { failed = true; }
    try { await cancelCaptures(); } catch { failed = true; }
    // Always try clearing, independently of preference or cancellation failures.
    try { await purge(); } catch { failed = true; }
    if (failed) throw new Error("Opt-out recovery pending.");
    await chrome.storage.session.remove(OPT_OUT_PENDING);
    failClosed = false;
    return false;
  }

  async function setting() {
    const stored = await chrome.storage.local.get("extractionEnabled");
    if (typeof stored.extractionEnabled !== "boolean") {
      await chrome.storage.local.set({ extractionEnabled: false });
      return false;
    }
    return stored.extractionEnabled;
  }

  async function trimCache() {
    const all = await chrome.storage.session.get(null);
    const navigation = Object.entries(all).filter(([key]) => key.startsWith(NAVIGATION))
      .sort((a, b) => (a[1].updatedAt ?? 0) - (b[1].updatedAt ?? 0));
    const remove = navigation.slice(0, Math.max(0, navigation.length - MAX_RECORDS))
      .flatMap(([key]) => [key, SNAPSHOT + key.slice(NAVIGATION.length)]);
    if (remove.length) await chrome.storage.session.remove(remove);
  }

  async function validateCache() {
    const all = await chrome.storage.session.get(null);
    for (const [key, record] of Object.entries(all)) {
      if (!key.startsWith(SNAPSHOT)) continue;
      const tabId = Number(key.slice(SNAPSHOT.length));
      const meta = all[NAVIGATION + tabId];
      let valid = false;
      try {
        const frame = await chrome.webNavigation.getFrame({ tabId, frameId: 0 });
        valid = frame?.documentLifecycle === "active" && eligible(frame.url)
          && record.tabId === tabId && record.frameId === 0 && record.documentId === frame.documentId
          && meta && !meta.pending && meta.documentId === frame.documentId
          && meta.generation === record.generation && meta.routeKey === await routeKey(frame.url)
          && bytes(record) <= MAX_BYTES;
        if (valid) {
          try { validateSnapshot(record.data, frame.url); }
          catch {
            // Schema upgrades discard content only, retaining verified navigation identity.
            await chrome.storage.session.remove(key);
            continue;
          }
        }
      } catch { valid = false; }
      if (!valid) await chrome.storage.session.remove([key, NAVIGATION + tabId]);
    }
    await trimCache();
  }

  async function prepare() {
    if (!initialized) await chrome.storage.session.setAccessLevel({ accessLevel: "TRUSTED_CONTEXTS" });
    if ((await chrome.storage.session.get(OPT_OUT_PENDING))[OPT_OUT_PENDING] === true) {
      await finishOptOut();
    }
    const enabled = await setting();
    if (!enabled || failClosed) {
      await purge();
      if (!enabled) failClosed = false;
    }
    else if (!initialized) await validateCache();
    initialized = true;
    if (failClosed) throw new Error("Extraction is disabled pending recovery.");
    return enabled;
  }

  function isPopup(sender) {
    return sender?.id === chrome.runtime.id && !sender.tab
      && sender.url === chrome.runtime.getURL("popup/popup.html");
  }

  function isContent(sender) {
    return sender?.id === chrome.runtime.id && sender.frameId === 0
      && Number.isInteger(sender.tab?.id) && sender.tab.id >= 0
      && typeof sender.documentId === "string" && sender.documentId.length <= 128
      && sender.documentLifecycle === "active" && eligible(sender.url);
  }

  async function currentFrame(sender, sourceUrl, barrier) {
    if (!isContent(sender) || !eligible(sourceUrl) || barriers.get(sender.tab.id) !== barrier || barrier?.pending) {
      throw new Error("Unavailable document.");
    }
    const frame = await chrome.webNavigation.getFrame({ tabId: sender.tab.id, frameId: 0 });
    if (!frame || frame.documentId !== sender.documentId || frame.documentLifecycle !== "active"
      || frame.url !== sourceUrl || new URL(sender.url).origin !== new URL(frame.url).origin
      || barriers.get(sender.tab.id) !== barrier) {
      throw new Error("Obsolete document.");
    }
    return frame;
  }

  async function handshake(message, sender, barrier) {
    if (!isContent(sender)) throw new Error("Unauthorized handshake.");
    if (!await prepare()) return { ok: true, extractionEnabled: false };
    const tabId = sender.tab.id;
    const frame = await currentFrame(sender, message.sourceUrl, barrier);
    const fingerprint = await routeKey(frame.url);
    const key = NAVIGATION + tabId;
    let meta = (await chrome.storage.session.get(key))[key];
    if (meta?.pending) throw new Error("Navigation pending.");
    if (!meta || meta.documentId !== frame.documentId || meta.routeKey !== fingerprint) {
      await chrome.storage.session.remove(SNAPSHOT + tabId);
      meta = { documentId: frame.documentId, routeKey: fingerprint,
        generation: crypto.randomUUID(), pending: false, updatedAt: Date.now() };
      await currentFrame(sender, message.sourceUrl, barrier);
      await chrome.storage.session.set({ [key]: meta });
      await trimCache();
    }
    if (barriers.get(tabId) !== barrier) throw new Error("Navigation changed.");
    return { ok: true, extractionEnabled: true, generation: meta.generation };
  }

  async function accept(message, sender, barrier) {
    if (!isContent(sender) || typeof message.generation !== "string" || message.generation.length > 128
      || !await prepare()) throw new Error("Collection unavailable.");
    const tabId = sender.tab.id;
    const frame = await currentFrame(sender, message.sourceUrl, barrier);
    const metaKey = NAVIGATION + tabId;
    const meta = (await chrome.storage.session.get(metaKey))[metaKey];
    if (!meta || meta.pending || meta.documentId !== frame.documentId
      || meta.routeKey !== await routeKey(frame.url) || meta.generation !== message.generation) {
      throw new Error("Obsolete capture generation.");
    }
    const data = validateSnapshot(message.payload, frame.url);
    const record = { tabId, documentId: frame.documentId, frameId: 0, generation: meta.generation, data };
    if (bytes(record) > MAX_BYTES) throw new Error("Extraction exceeds cache budget.");
    const key = SNAPSHOT + tabId;
    const previous = (await chrome.storage.session.get(key))[key];
    const signature = (value) => JSON.stringify({ ...value, capturedAt: null });
    if (previous?.generation === record.generation && signature(previous.data) === signature(data)) {
      await currentFrame(sender, message.sourceUrl, barrier);
      return { ok: true };
    }
    // Verify the authoritative route and opt-in again immediately before storing.
    await currentFrame(sender, message.sourceUrl, barrier);
    if (!await setting() || failClosed || barriers.get(tabId) !== barrier) throw new Error("Capture invalidated.");
    try {
      await chrome.storage.session.set({ [key]: record, [metaKey]: { ...meta, updatedAt: Date.now() } });
      if (barriers.get(tabId) !== barrier) {
        await chrome.storage.session.remove(key);
        throw new Error("Capture invalidated while storing.");
      }
    } catch {
      // Do not leave a previous snapshot looking like the failed current capture.
      await chrome.storage.session.remove(key);
      throw new Error("Temporary extraction storage unavailable.");
    }
    return { ok: true };
  }

  async function control(message, sender) {
    if (!isPopup(sender)) throw new Error("Unauthorized control.");
    if (message.type === "GET_EXTRACTION_STATE") {
      return { ok: true, extractionEnabled: await prepare() };
    }
    if (typeof message.enabled !== "boolean") throw new Error("Invalid extraction setting.");
    if (!message.enabled) {
      await finishOptOut();
      return { ok: true, extractionEnabled: false };
    }
    // An explicit new opt-in first clears any incomplete opt-out and stale records.
    const enabled = await prepare();
    if (!enabled || failClosed) await purge();
    await chrome.storage.local.set({ extractionEnabled: true });
    failClosed = false;
    return { ok: true, extractionEnabled: await prepare() };
  }

  return {
    initialize: () => enqueue(async () => ({ ok: true, extractionEnabled: await prepare() })),
    handle(message, sender) {
      const barrier = barriers.get(sender?.tab?.id);
      return enqueue(async () => {
        if (!message || typeof message !== "object" || Array.isArray(message)) throw new Error("Invalid message.");
        if (message.type === "PAGE_EXTRACTED") return accept(message, sender, barrier);
        if (message.type === "GET_EXTRACTION_STATE" && !isPopup(sender)) return handshake(message, sender, barrier);
        if (["GET_EXTRACTION_STATE", "SET_EXTRACTION_ENABLED"].includes(message.type)) return control(message, sender);
        throw new Error("Unsupported extraction request.");
      });
    },
    navigate(kind, details) {
      if (details.frameId !== 0 || !Number.isInteger(details.tabId) || details.tabId < 0) return Promise.resolve();
      const marker = { pending: kind === "before" || kind === "error" };
      barriers.set(details.tabId, marker);
      return enqueue(async () => {
        if (barriers.get(details.tabId) !== marker) return { ok: true };
        const tabId = details.tabId;
        await chrome.storage.session.remove([SNAPSHOT + tabId, NAVIGATION + tabId]);
        if (!await prepare()) return { ok: true };
        if (marker.pending) {
          await chrome.storage.session.set({ [NAVIGATION + tabId]: {
            pending: true, generation: crypto.randomUUID(), updatedAt: Date.now()
          } });
          await trimCache();
        } else if (typeof details.documentId === "string" && eligible(details.url)) {
          // Missing receivers are normal on restricted pages and before document_idle.
          chrome.tabs.sendMessage(tabId, { type: "REFRESH_EXTRACTION" }, { documentId: details.documentId, frameId: 0 })
            .catch(() => {});
        }
        return { ok: true };
      });
    },
    removeTab(tabId) {
      barriers.set(tabId, { pending: true });
      return enqueue(async () => {
        await chrome.storage.session.remove([SNAPSHOT + tabId, NAVIGATION + tabId]);
        barriers.delete(tabId);
        return { ok: true };
      });
    }
  };
}
