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
