# Phase 2 Manual Acceptance

## Evidence

Phase 1 was manually verified by the developer before this task. Phase 2 real-browser checks below are **Not run** by the coding agent. Automated mocks are separate evidence, not Chrome integration passes. Record Chrome version, profile, extension ID, date, and observed results when running this checklist.

Automated evidence from this implementation session: `node --test tests/milestone1.test.mjs tests/phase2.test.mjs tests/popup.test.mjs` completed with **41 passed, 0 failed, 0 skipped**. This covers rule/manifest regressions, migration, lifecycle dispatch, serialization, tampering repair, malformed/unauthorized requests, DNR/storage/verification/rollback failures, and mocked popup confirmation/recovery. `git diff --check` found no whitespace errors; Git reported only its configured LF-to-CRLF conversion warnings.

## Setup

1. Use Chrome 101+ and a disposable profile for migration, rule tampering, or fault tests. Disable any separate old Eclipse extension copy.
2. Open `chrome://extensions`, enable Developer mode, and load `apps/chrome-extension/`. For a true Phase 1 upgrade, update/reload the existing unpacked extension at the same path and identity; do not uninstall it. A different path may have separate storage and rules.
3. Grant the requested site access, pin the toolbar action if desired, and open the popup. Use its Website blocking switch. The Phase 1 console toggle no longer exists.
4. Read storage/rules through the extension service worker DevTools console if needed:

```js
await chrome.storage.local.get("blockingEnabled")
await chrome.declarativeNetRequest.getDynamicRules()
```

## Acceptance Checklist

All statuses below: **Not run in Chrome**.

| ID | Steps and expected result |
| --- | --- |
| P2-01 | In a fresh profile, install. Popup confirms disabled, stored preference is false, no IDs 1-5 exist. |
| P2-02 | Upgrade Phase 1 with all five canonical rules and no saved preference. Popup confirms enabled, saves true, preserves rules. |
| P2-03 | Separately test an upgrade with no rules, partial/mismatched owned rules, or invalid saved value such as `"false"`. Expect OFF, only owned rules cleared, warning for invalid/partial migration. |
| P2-04 | Turn ON. Wait for confirmed enabled status; inspect saved true and exactly five owned IDs 1-5. |
| P2-05 | Navigate separately to each of `https://youtube.com/`, `https://instagram.com/`, `https://x.com/`, `https://tiktok.com/`, `https://facebook.com/`. Repeat with `www` subdomains and an HTTP URL. Expect Eclipse's existing block page. Refresh it; no loop or broken styling. |
| P2-06 | Navigate to `https://example.com/` and `https://example.org/?site=youtube.com`. Neither redirects. If an unrelated similar-looking hostname is available, verify it is not blocked by Eclipse. |
| P2-07 | Turn OFF. Confirm stored false and no owned rules. Enter each original site URL again; Eclipse should not redirect. Network/site failures are not proof of Eclipse blocking. |
| P2-08 | Close/reopen popup in both ON and OFF. Wait for verified matching state. |
| P2-09 | Restart Chrome in both ON and OFF; check popup, storage, rules, and actual navigation. |
| P2-10 | Close worker DevTools and allow suspension (or stop via supported Chrome tooling). Reopen popup. Expect verified matching state and working redirects when ON. |
| P2-11 | Reload extension in both ON and OFF; valid preferences survive, no unconditional installation. |
| P2-12 | Try rapid clicks; popup disables while working. Concurrent mock requests are also covered by automated tests. Final state must have consistent rules/preference. |
| P2-13 | In a disposable profile, save ON, remove owned rule 1 using the fixture below, then open popup (GET). Expect all five rules restored. |
| P2-14 | Add unrelated rule 999 using fixture below. Toggle ON/OFF and verify 999 remains unchanged. Remove only that fixture afterward. |
| P2-15 | Use disposable-profile test instrumentation to reject DNR updates. Toggle must show an error, not success; requested preference must not be saved. Restore API behavior and retry. No production fault-injection flag is provided. |
| P2-16 | Instrument storage to fail after successful DNR mutation. Expect rule rollback, an error, and subsequent reconciliation recovery when API behavior is restored. Automated mocks cover this path. |
| P2-17 | Instrument verification/rollback failure. Expect explicit error and actual/unknown status, a disabled switch if unconfirmed, and Retry. Close popup immediately after a normal SET too; reopen to query completed outcome. No endless retries. |
| P2-18 | In popup DevTools console, send malformed SET below; expect `ok: false` and no mutation. Send from a non-popup extension context too; expect rejection. Automated mocks cover forged/website senders. |
| P2-19 | Load a configured site while OFF, then turn ON. Existing page remains; next matching navigation redirects. |
| P2-20 | While on the block page turn OFF. Page is not automatically restored; entering original site URL works. |
| P2-21 | Inspect extension Errors area, worker console, and popup console. No unexpected errors/unhandled rejections/loops. Expected fault/migration warnings are not normal-path failures. |

Also test Tab/Space keyboard operation, visible focus, screen-reader label/status/error announcements, loading/working disabled control, sticky errors after recovery, focus refresh between two windows, and light/dark themes. These accessibility/visual checks are **Not run** by the agent.

## Disposable Fixtures

These are manual test-only commands, not production controls. Run rule commands in the **extension worker** console only in a disposable profile. Do not overwrite a real unrelated rule with ID 999; inspect existing IDs first.

```js
// With saved ON, remove one owned rule, then reopen popup to repair it.
await chrome.declarativeNetRequest.updateDynamicRules({ removeRuleIds: [1] })

// Only if ID 999 is unused:
await chrome.declarativeNetRequest.updateDynamicRules({
  addRules: [{ id: 999, priority: 1, action: { type: "block" },
    condition: { requestDomains: ["eclipse-fixture.invalid"], resourceTypes: ["main_frame"] } }]
})
// After verifying unrelated-rule preservation, remove only the fixture:
await chrome.declarativeNetRequest.updateDynamicRules({ removeRuleIds: [999] })
```

From the **popup's** DevTools console, while inspecting that popup:

```js
await chrome.runtime.sendMessage({ type: "SET_BLOCKING_ENABLED", enabled: "true" })
```

Migration fixtures can be prepared in a disposable Phase 1 profile using the existing Phase 1 developer control before upgrading. Do not reset production preferences or clear all storage/rules merely to test migration. API fault injection requires separate disposable test instrumentation; the shipped extension deliberately exposes no test flags or bypass controls.

## Known Limitations

- DNR and storage are not transactional together. Interrupted operations reconcile toward the last durable preference; rollback is best effort and can fail while Chrome APIs are unavailable.
- Canonical installed rules do not guarantee redirects when site access is withheld, other extensions interfere, or website service workers serve responses outside the network stack.
- Blocking is voluntary, not system-level enforcement; already-open tabs are not automatically changed, and OFF does not restore the original blocked URL.
- Original blocked HTML/CSS are preserved, including the legacy Phase 1 developer-control note. Phase 2 uses the popup instead.
- No content extraction, search-query detection, side panel, AI, Incognito enhancement, or later phase is implemented.
