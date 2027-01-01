// IDs 1-5 are reserved for Eclipse's five domain redirects. Never remove other IDs.
const BLOCKED_SITES = Object.freeze([
  { id: 1, domain: "youtube.com" },
  { id: 2, domain: "instagram.com" },
  { id: 3, domain: "x.com" },
  { id: 4, domain: "tiktok.com" },
  { id: 5, domain: "facebook.com" }
]);

export function createBlockingRules() {
  return BLOCKED_SITES.map(({ id, domain }) => ({
    id,
    priority: 1,
    action: {
      type: "redirect",
      redirect: { extensionPath: "/pages/blocked.html" }
    },
    condition: {
      requestDomains: [domain],
      resourceTypes: ["main_frame"]
    }
  }));
}

// Whether other rules, those of the desktop application, block the same websites.
export async function coveredByOthers() {
  const rules = await chrome.declarativeNetRequest.getDynamicRules();
  return BLOCKED_SITES.every(({ domain }) => rules.some(({ id, condition }) => id > 5 && condition?.requestDomains?.includes(domain)));
}

// Sort object keys and set-like condition arrays, not just the outer rules array.
export function normalize(value) {
  if (Array.isArray(value)) return value.map(normalize).sort();
  if (value && typeof value === "object") {
    return Object.fromEntries(Object.keys(value).sort().map((key) => [key, normalize(value[key])]));
  }
  return value;
}

export function classifyBlockingRules(rules) {
  const expected = createBlockingRules();
  const owned = rules.filter((rule) => BLOCKED_SITES.some(({ id }) => id === rule.id));
  if (owned.length === 0) return "off";
  const sameRule = (rule, canonical) => JSON.stringify(normalize({ ...rule, priority: rule.priority ?? 1 }))
    === JSON.stringify(normalize(canonical));
  return owned.length === expected.length
    && expected.every((canonical) => owned.some((rule) => sameRule(rule, canonical)))
    ? "on" : "inconsistent";
}

export async function getBlockingRuleState() {
  return classifyBlockingRules(await chrome.declarativeNetRequest.getDynamicRules());
}

export async function setBlockingEnabled(enabled) {
  if (typeof enabled !== "boolean") {
    throw new TypeError("Blocking enabled must be a boolean.");
  }

  // DNR applies the removal and addition atomically; a failed update rejects.
  await chrome.declarativeNetRequest.updateDynamicRules({
    removeRuleIds: BLOCKED_SITES.map(({ id }) => id),
    addRules: enabled ? createBlockingRules() : []
  });

  return { ok: true, blockingEnabled: enabled };
}
