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
  const windowBarriers = new Map();
  const movementBarriers = new Map();
  let consentRevision = 0;
  let accessRevision = 0;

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

  async function readActiveTab(message, sender, guard) {
    const panelURL = chrome.runtime.getURL("sidepanel/sidepanel.html");
    if (!message || typeof message !== "object" || Array.isArray(message)
      || Object.keys(message).length !== 2 || !Object.hasOwn(message, "type") || !Object.hasOwn(message, "windowId")
      || !Number.isInteger(message.windowId) || message.windowId < 0
      || sender?.id !== chrome.runtime.id || sender.tab
      || (sender.documentId !== undefined && (typeof sender.documentId !== "string" || !sender.documentId || sender.documentId.length > 128))
      || (sender.documentLifecycle && sender.documentLifecycle !== "active")) {
      throw new Error("Unauthorized view.");
    }
    const windowId = message.windowId;
    const documentURL = new URL(sender.url);
    const instance = documentURL.searchParams.get("panelInstance");
    const expectedURL = new URL(panelURL);
    expectedURL.searchParams.set("windowId", String(windowId));
    expectedURL.searchParams.set("panelInstance", instance ?? "");
    if (!/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(instance ?? "")
      || documentURL.href !== expectedURL.href) throw new Error("Unbound panel document.");
    const filter = { contextTypes: ["SIDE_PANEL"], documentUrls: [documentURL.href] };
    if (sender.documentId !== undefined) filter.documentIds = [sender.documentId];
    const contexts = (await chrome.runtime.getContexts(filter)).filter((context) => context.contextType === "SIDE_PANEL"
      && context.documentUrl === documentURL.href && (sender.documentId === undefined || context.documentId === sender.documentId));
    // Native non-tab views can omit sender.documentId and report context window -1.
    // Their unique initial URL binds the trusted panel's getCurrent() result, not an arbitrary request window.
    if (contexts.length !== 1 || ![windowId, -1].includes(contexts[0].windowId)) throw new Error("Unverified panel window.");
    const view = (status, tabId = null, data = null) => ({ ok: true, windowId, tabId, status, data });
    const consent = async () => {
      const stored = await chrome.storage.local.get("extractionEnabled");
      const pending = await chrome.storage.session.get(OPT_OUT_PENDING);
      return stored.extractionEnabled === true && pending[OPT_OUT_PENDING] !== true && !failClosed
        && guard.consent === consentRevision;
    };
    const activeTab = async () => {
      const tabs = await chrome.tabs.query({ active: true, windowId });
      return tabs.length === 1 && Number.isInteger(tabs[0].id) && tabs[0].id >= 0
        && tabs[0].windowId === windowId && tabs[0].active === true ? tabs[0] : null;
    };
    if (!await consent()) return view("disabled");
    const tab = await activeTab();
    if (!tab) return view("no_active_tab");
    const tabId = tab.id;
    const barrier = guard.tabs.get(tabId);
    const unchanged = () => barriers.get(tabId) === barrier
      && windowBarriers.get(windowId) === guard.window && guard.consent === consentRevision
      && movementBarriers.get(tabId) === guard.moves.get(tabId)
      && guard.access === accessRevision;
    if (!unchanged() || barrier?.pending) return view("loading", tabId);
    let frame;
    try { frame = await chrome.webNavigation.getFrame({ tabId, frameId: 0 }); }
    catch { return view("unavailable", tabId); }
    if (!frame || frame.documentLifecycle !== "active" || !eligible(frame.url)
      || typeof frame.documentId !== "string" || !frame.documentId) return view("unavailable", tabId);
    const url = new URL(frame.url);
    if (url.hostname === "chromewebstore.google.com"
      || (url.hostname === "chrome.google.com" && /^\/webstore(?:\/|$)/.test(url.pathname))) return view("unavailable", tabId);
    // contains() includes content-script origins, requires no additional permission,
    // and does not request a grant. Host match patterns deliberately omit ports.
    const access = { origins: [`${url.protocol}//${url.hostname}/*`] };
    if (!await chrome.permissions.contains(access)) return view("unavailable", tabId);
    const fingerprint = await routeKey(frame.url);
    const keys = [NAVIGATION + tabId, SNAPSHOT + tabId, OPT_OUT_PENDING];
    const read = (stored) => {
      const meta = stored[NAVIGATION + tabId];
      const record = stored[SNAPSHOT + tabId];
      if (meta?.pending === true) return { status: "loading" };
      if (!meta || !record) return { status: "no_snapshot" };
      if (stored[OPT_OUT_PENDING] === true || meta.pending !== false
        || meta.documentId !== frame.documentId || meta.routeKey !== fingerprint
        || typeof meta.generation !== "string" || !meta.generation || meta.generation.length > 128
        || record.tabId !== tabId || record.frameId !== 0 || record.documentId !== frame.documentId
        || record.generation !== meta.generation || bytes(record) > MAX_BYTES) return { status: "no_snapshot" };
      try { return { status: "ready", generation: meta.generation, data: validateSnapshot(record.data, frame.url) }; }
      catch { return { status: "no_snapshot" }; }
    };
    const first = read(await chrome.storage.session.get(keys));
    if (!unchanged()) return view("loading", tabId);
    if (first.status !== "ready") return view(first.status, tabId);

    // Read only this active tab's keys. Never invoke prepare(): reads must not migrate,
    // purge, mutate settings, or cause extraction merely because a panel was opened.
    const selected = await activeTab();
    const current = await chrome.webNavigation.getFrame({ tabId, frameId: 0 });
    const latest = read(await chrome.storage.session.get(keys));
    if (!await consent()) return view("disabled", tabId);
    if (!await chrome.permissions.contains(access)) return view("unavailable", tabId);
    if (!unchanged() || selected?.id !== tabId || current?.documentLifecycle !== "active"
      || current.documentId !== frame.documentId || current.url !== frame.url) return view("loading", tabId);
    if (latest.status !== "ready" || latest.generation !== first.generation) return view("no_snapshot", tabId);
    return view("ready", tabId, { ...latest.data, headings: [...latest.data.headings] });
  }

  return {
    initialize: () => enqueue(async () => ({ ok: true, extractionEnabled: await prepare() })),
    handle(message, sender) {
      const barrier = barriers.get(sender?.tab?.id);
      if (message?.type === "GET_ACTIVE_TAB_EXTRACTION") {
        const guard = { tabs: new Map(barriers), moves: new Map(movementBarriers), window: windowBarriers.get(message.windowId),
          consent: consentRevision, access: accessRevision };
        return enqueue(() => readActiveTab(message, sender, guard)).then((result) => result.ok
          ? result : { ok: false, error: "VIEW_UNAVAILABLE" });
      }
      if (message?.type === "SET_EXTRACTION_ENABLED" && message.enabled === false && isPopup(sender)) {
        // Invalidate an in-flight read before the queued opt-out starts awaiting APIs.
        consentRevision += 1;
      }
      return enqueue(async () => {
        if (!message || typeof message !== "object" || Array.isArray(message)) throw new Error("Invalid message.");
        if (message.type === "PAGE_EXTRACTED") return accept(message, sender, barrier);
        if (message.type === "GET_EXTRACTION_STATE" && !isPopup(sender)) return handshake(message, sender, barrier);
        if (["GET_EXTRACTION_STATE", "SET_EXTRACTION_ENABLED"].includes(message.type)) return control(message, sender);
        throw new Error("Unsupported extraction request.");
      });
    },
    invalidateWindow(windowId) {
      if (Number.isInteger(windowId) && windowId >= 0) windowBarriers.set(windowId, {});
    },
    invalidateAccess() { accessRevision += 1; },
    invalidateTabView(tabId) {
      if (Number.isInteger(tabId) && tabId >= 0) movementBarriers.set(tabId, {});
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
