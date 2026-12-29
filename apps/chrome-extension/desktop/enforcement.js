// Carries out the desktop application's policy: keeps the last policy, installs
// strict blocking rules, and releases them when they are no longer justified.
//
// The desktop application is the only authority. This module stores a copy, so that
// strict blocking survives a worker restart and a short interruption:
//
// - Eclipse closed normally: it first sends a policy without rules. Nothing stays blocked.
// - Connection lost: strict rules stay until the session's planned end, but at most
//   LEASE_MS after the last contact. Used-up daily limits stay as long, but not longer than
//   the day. AI decisions and a session that waits for a task are dropped at once.
// - Chrome refuses or loses an update: it is repeated a few times and then once a minute.
//   An alarm exists before rules are installed, so that they are also released if the
//   worker or the browser stops in between.

import { normalize } from "../blocking/rules.js";

// IDs 1-5 belong to the manual switch in blocking/rules.js.
export const FIRST_RULE_ID = 10000;
export const FIRST_LIMIT_ID = 11000;
export const MAX_RULES = 1000;
export const LEASE_MS = 30 * 60 * 1000;
const POLICY_KEY = "desktopPolicy";
const ALARM = "eclipse-desktop";
const RETRY_MS = [1000, 5000, 15000];
const owned = (id) => id >= FIRST_RULE_ID && id < FIRST_LIMIT_ID + MAX_RULES;
const isPattern = (entry) => typeof entry === "string" && /^[a-z0-9._[\]:-]+(?:\/[\x21-\x7e]*)?$/.test(entry) && !/[*|^]/.test(entry);

export function validatePolicy(value) {
  const number = (item) => Number.isSafeInteger(item) && item >= 0;
  // Not sent by version 0.4 of the desktop application.
  const { gate = false, limits = [] } = value ?? {};
  if (!value || typeof value !== "object" || !number(value.revision) || typeof value.sessionActive !== "boolean"
    || !(value.sessionEndsAt === null || number(value.sessionEndsAt)) || typeof value.strictAlways !== "boolean"
    || !Array.isArray(value.strict) || value.strict.length > MAX_RULES
    || !value.strict.every(isPattern) || typeof gate !== "boolean" || !Array.isArray(limits) || limits.length > MAX_RULES
    || !limits.every((limit) => typeof limit?.id === "string" && limit.id.length <= 64 && isPattern(limit.pattern) && typeof limit.usedUp === "boolean")
    || typeof value.hasTasks !== "boolean" || typeof value.ai?.phase !== "string"
    || !["indicator", "overlay", "none"].includes(value.display)
    || !number(value.excerptChars) || value.excerptChars > 4000 || !number(value.timeoutMs) || value.timeoutMs > 120000) return null;
  return {
    revision: value.revision, sessionActive: value.sessionActive, sessionEndsAt: value.sessionEndsAt,
    strict: value.strict, strictAlways: value.strictAlways, gate,
    limits: limits.map(({ id, pattern, usedUp }) => ({ id, pattern, usedUp })), hasTasks: value.hasTasks,
    ai: { phase: value.ai.phase, message: typeof value.ai.message === "string" ? value.ai.message : null },
    display: value.display, excerptChars: value.excerptChars, timeoutMs: value.timeoutMs
  };
}

export function createStrictRules(patterns, firstId = FIRST_RULE_ID) {
  return patterns.slice(0, MAX_RULES).map((pattern, index) => {
    const slash = pattern.indexOf("/");
    const domain = slash < 0 ? pattern : pattern.slice(0, slash);
    const condition = { resourceTypes: ["main_frame"] };
    // "^" ends the path at a separator, so "/shorts" does not match "/shortsale". Chrome cannot
    // express "any port" for a path. Pages on an unusual port are covered after loading instead.
    if (slash < 0) condition.requestDomains = [domain];
    else Object.assign(condition, { urlFilter: `||${pattern}^`, isUrlFilterCaseSensitive: false });
    return {
      id: firstId + index,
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

// Limits count for one day of the computer's clock.
export function limitLeaseEnd(record) {
  if (!usedUp(record).length) return null;
  const midnight = new Date(record.contactAt);
  midnight.setHours(24, 0, 0, 0);
  return Math.min(midnight.getTime(), record.contactAt + LEASE_MS);
}

const usedUp = (record) => (record?.policy.limits ?? []).filter((limit) => limit.usedUp).map(({ pattern }) => pattern);

const canonical = (rules) => JSON.stringify(rules.map((rule) => JSON.stringify(normalize({ priority: 1, ...rule }))).sort());

export function createEnforcement({ onChange, reconnect }) {
  let record = null; // { policy, contactAt }
  let connected = false;
  let queue = Promise.resolve();
  let loaded = null;
  let lastHeld = "false false"; // Strict rules and limits.
  let failed = false; // The installed rules do not match the policy.
  let saved = true; // The stored copy is current.
  let attempt = 0;
  let timer = null;

  function load() {
    loaded ??= chrome.storage.session.get(POLICY_KEY).then((stored) => {
      const copy = stored[POLICY_KEY];
      const policy = validatePolicy(copy?.policy);
      if (!record && policy && Number.isFinite(copy.contactAt)) record = { policy, contactAt: copy.contactAt };
    }).catch(() => {});
    return loaded;
  }

  function store() {
    const copy = record;
    saved = false;
    return chrome.storage.session.set({ [POLICY_KEY]: copy }).then(() => { if (copy === record) saved = true; }, () => {});
  }

  function strictNow(now = Date.now()) {
    if (!record) return [];
    if (connected) return record.policy.strict;
    const end = leaseEnd(record);
    return end !== null && now < end ? record.policy.strict : [];
  }

  function limitsNow(now = Date.now()) {
    if (connected) return usedUp(record);
    const end = limitLeaseEnd(record);
    return end !== null && now < end ? usedUp(record) : [];
  }

  const installedRules = async () => (await chrome.declarativeNetRequest.getDynamicRules()).filter((rule) => owned(rule.id));

  async function reconcile() {
    await load();
    if (record && !saved) await store();
    const strict = strictNow();
    const limits = limitsNow();
    const wanted = [...createStrictRules(strict), ...createStrictRules(limits, FIRST_LIMIT_ID)];
    // Before the first change: whatever happens next, the alarm checks the rules again.
    if (wanted.length) await chrome.alarms.create(ALARM, { delayInMinutes: 1, periodInMinutes: 1 });
    const installed = await installedRules();
    if (canonical(installed) !== canonical(wanted)) {
      if (!wanted.length) await chrome.alarms.create(ALARM, { delayInMinutes: 1, periodInMinutes: 1 });
      const same = new Set(wanted.map((rule) => canonical([rule])));
      const keep = new Set(installed.filter((rule) => same.has(canonical([rule]))).map(({ id }) => id));
      await chrome.declarativeNetRequest.updateDynamicRules({
        removeRuleIds: installed.filter(({ id }) => !keep.has(id)).map(({ id }) => id),
        addRules: wanted.filter(({ id }) => !keep.has(id))
      });
      if (canonical(await installedRules()) !== canonical(wanted)) throw new Error("The rules were not installed.");
    }
    if (!wanted.length) await chrome.alarms.clear(ALARM);
    const held = `${strict.length > 0} ${limits.length > 0}`;
    if (held !== lastHeld) {
      lastHeld = held;
      onChange();
    }
  }

  // One update at a time. A failure must not stop later ones.
  function schedule() {
    clearTimeout(timer);
    timer = null;
    queue = queue.then(reconcile).then(() => { attempt = 0; setFailed(false); }, () => {
      console.warn("Eclipse could not update its blocking rules and will retry.");
      setFailed(true);
      // Without the alarm, for example if creating it failed, only the worker itself can retry.
      chrome.alarms.create(ALARM, { delayInMinutes: 1, periodInMinutes: 1 }).catch(() => {});
      if (attempt < RETRY_MS.length) timer = setTimeout(schedule, RETRY_MS[attempt++]);
    });
    return queue;
  }

  function setFailed(value) {
    if (failed === value) return;
    failed = value;
    onChange();
  }

  return {
    start: schedule,
    settled: () => queue,
    load,
    // Returns false if the policy is not valid. The previous one then stays in force.
    setPolicy(value) {
      const policy = validatePolicy(value);
      if (!policy) return false;
      // Revisions only increase while the desktop application runs.
      if (connected && policy.revision < record.policy.revision) return true;
      record = { policy, contactAt: Date.now() };
      connected = true;
      void store();
      onChange();
      return schedule();
    },
    setConnected(value) {
      if (connected === value) return;
      if (connected && record) {
        // The lease starts now, not when the last policy arrived.
        record = { ...record, contactAt: Date.now() };
        void store();
      }
      connected = value;
      onChange();
      return schedule();
    },
    async onAlarm(name) {
      if (name !== ALARM) return;
      if (!connected) reconnect();
      attempt = 0;
      await schedule();
    },
    connected: () => connected,
    policy: () => record?.policy ?? null,
    strictHeld: () => strictNow().length > 0,
    limitHeld: () => limitsNow().length > 0,
    // False while the browser does not enforce what the policy says.
    healthy: () => !failed,
    // The connection was lost during a session. Closing Eclipse ends it properly instead.
    interrupted: () => !connected && Boolean(record?.policy.sessionActive) && Date.now() < Math.min(record.policy.sessionEndsAt ?? Infinity, record.contactAt + LEASE_MS),
    sessionActive: () => Boolean(connected && record?.policy.sessionActive)
  };
}
