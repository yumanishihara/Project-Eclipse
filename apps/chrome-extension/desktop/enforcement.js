// Carries out the desktop application's policy: keeps the last policy, installs
// strict blocking rules, and releases them when they are no longer justified.
//
// The desktop application is the only authority. This module stores a copy, so that
// strict blocking survives a worker restart and a short interruption:
//
// - Eclipse closed normally: it first sends a policy without rules. Nothing stays blocked.
// - Connection lost: strict rules stay until the session's planned end, but at most
//   LEASE_MS after the last contact. AI decisions are dropped at once.

// IDs 1-5 belong to the manual switch in blocking/rules.js.
export const FIRST_RULE_ID = 10000;
export const MAX_RULES = 1000;
export const LEASE_MS = 30 * 60 * 1000;
const POLICY_KEY = "desktopPolicy";
const ALARM = "eclipse-desktop";
const owned = (id) => id >= FIRST_RULE_ID && id < FIRST_RULE_ID + MAX_RULES;

export function validatePolicy(value) {
  const number = (item) => Number.isSafeInteger(item) && item >= 0;
  if (!value || typeof value !== "object" || !number(value.revision) || typeof value.sessionActive !== "boolean"
    || !(value.sessionEndsAt === null || number(value.sessionEndsAt)) || typeof value.strictAlways !== "boolean"
    || !Array.isArray(value.strict) || value.strict.length > MAX_RULES
    || !value.strict.every((entry) => typeof entry === "string" && /^[a-z0-9._[\]:-]+(?:\/[\x21-\x7e]*)?$/.test(entry) && !/[*|^]/.test(entry))
    || typeof value.hasTasks !== "boolean" || typeof value.ai?.phase !== "string"
    || !["indicator", "overlay", "none"].includes(value.display)
    || !number(value.excerptChars) || value.excerptChars > 4000 || !number(value.timeoutMs) || value.timeoutMs > 120000) return null;
  return {
    revision: value.revision, sessionActive: value.sessionActive, sessionEndsAt: value.sessionEndsAt,
    strict: value.strict, strictAlways: value.strictAlways, hasTasks: value.hasTasks,
    ai: { phase: value.ai.phase, message: typeof value.ai.message === "string" ? value.ai.message : null },
    display: value.display, excerptChars: value.excerptChars, timeoutMs: value.timeoutMs
  };
}

export function createStrictRules(patterns) {
  return patterns.slice(0, MAX_RULES).map((pattern, index) => {
    const slash = pattern.indexOf("/");
    const domain = slash < 0 ? pattern : pattern.slice(0, slash);
    const condition = { resourceTypes: ["main_frame"] };
    // "^" ends the path at a separator, so "/shorts" does not match "/shortsale".
    if (slash < 0) condition.requestDomains = [domain];
    else Object.assign(condition, { urlFilter: `||${pattern}^`, isUrlFilterCaseSensitive: false });
    return {
      id: FIRST_RULE_ID + index,
      priority: 1,
      action: { type: "redirect", redirect: { extensionPath: "/pages/blocked.html" } },
      condition
    };
  });
}

// When the stored rules must be released. Null means that no strict rules apply.
export function leaseEnd(record) {
  if (!record?.policy.strict.length) return null;
  const limit = record.contactAt + LEASE_MS;
  const { sessionEndsAt, strictAlways } = record.policy;
  return sessionEndsAt === null || strictAlways ? limit : Math.min(sessionEndsAt, limit);
}

export function createEnforcement({ onChange, reconnect }) {
  let record = null; // { policy, contactAt }
  let connected = false;
  let queue = Promise.resolve();
  let loaded = null;
  let lastHeld = false;

  function load() {
    loaded ??= chrome.storage.session.get(POLICY_KEY).then((stored) => {
      const saved = stored[POLICY_KEY];
      const policy = validatePolicy(saved?.policy);
      if (!record && policy && Number.isFinite(saved.contactAt)) record = { policy, contactAt: saved.contactAt };
    }).catch(() => {});
    return loaded;
  }

  function strictNow(now = Date.now()) {
    if (!record) return [];
    if (connected) return record.policy.strict;
    const end = leaseEnd(record);
    return end !== null && now < end ? record.policy.strict : [];
  }

  async function reconcile() {
    await load();
    const wanted = createStrictRules(strictNow());
    const installed = (await chrome.declarativeNetRequest.getDynamicRules()).filter((rule) => owned(rule.id));
    const key = ({ id, condition }) => JSON.stringify([id, condition.requestDomains ?? null, condition.urlFilter ?? null]);
    const wantedKeys = new Set(wanted.map(key));
    const installedKeys = new Set(installed.map(key));
    const removeRuleIds = installed.filter((rule) => !wantedKeys.has(key(rule))).map((rule) => rule.id);
    const addRules = wanted.filter((rule) => !installedKeys.has(key(rule)));
    if (removeRuleIds.length || addRules.length) await chrome.declarativeNetRequest.updateDynamicRules({ removeRuleIds, addRules });
    // Held rules must be released even if the worker is suspended meanwhile.
    if (!connected && wanted.length) await chrome.alarms.create(ALARM, { delayInMinutes: 1, periodInMinutes: 1 });
    else await chrome.alarms.clear(ALARM);
    const held = wanted.length > 0;
    if (held !== lastHeld) {
      lastHeld = held;
      onChange();
    }
  }

  // One update at a time. A failure must not stop later ones.
  function schedule() {
    queue = queue.then(reconcile).catch(() => { console.warn("Eclipse could not update its blocking rules and will retry."); });
    return queue;
  }

  return {
    start: schedule,
    settled: () => queue,
    load,
    setPolicy(value) {
      const policy = validatePolicy(value);
      if (!policy) return;
      record = { policy, contactAt: Date.now() };
      connected = true;
      chrome.storage.session.set({ [POLICY_KEY]: record }).catch(() => {});
      onChange();
      return schedule();
    },
    setConnected(value) {
      if (connected === value) return;
      if (connected && record) {
        // The lease starts now, not when the last policy arrived.
        record = { ...record, contactAt: Date.now() };
        chrome.storage.session.set({ [POLICY_KEY]: record }).catch(() => {});
      }
      connected = value;
      onChange();
      return schedule();
    },
    async onAlarm(name) {
      if (name !== ALARM) return;
      if (!connected) reconnect();
      await schedule();
    },
    connected: () => connected,
    policy: () => record?.policy ?? null,
    strictHeld: () => strictNow().length > 0,
    sessionActive: () => Boolean(connected && record?.policy.sessionActive)
  };
}
