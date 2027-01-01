# Blocking Acceptance

## Evidence and Setup

**Native Chrome status: Not run by the coding agent.** This is a procedure, not a pass report. Record date, Chrome version, disposable profile, extension ID, case ID, expected/observed results and pass/fail/not-run when executed. Do not attach private browsing data. The historical 332-test mock baseline is not native DNR evidence or a final consolidated result.

1. Use Chrome 116+ and a disposable profile. Disable duplicate Eclipse extensions to prevent competing redirects.
2. At `chrome://extensions`, enable Developer mode and load `apps/chrome-extension/`. Reload the same installation for persistence/migration tests; do not uninstall. A changed unpacked path can create a new identity with separate settings/rules, so consolidation is not automatic cross-ID migration.
3. Grant appropriate site access, open the toolbar popup. The switch appears only while it is on; to test it on a new installation, run `chrome.runtime.sendMessage({ type: "SET_BLOCKING_ENABLED", enabled: true })` in the console of the popup and reopen it. There is no supported worker-console toggle.
   For this standalone suite, quit the desktop application and verify desktop-owned IDs 10000-11999 (blocklist and limits) have been released; do not clear unrelated rules. Otherwise record desktop policy separately because turning OFF manual IDs 1-5 does not disable desktop blocking. BLK-13 deliberately reconnects the desktop for its consent-independence check. Desktop release/recovery is covered by [desktop acceptance](desktop-acceptance.md), not inferred from this suite.
4. For read-only inspection use the extension service worker console:

```js
await chrome.storage.local.get("blockingEnabled")
await chrome.declarativeNetRequest.getDynamicRules()
```

## Checklist

All cases below are **Not run in native Chrome**.

| ID | Steps and expected result |
| --- | --- |
| BLK-01 | Fresh installation: saved false, no owned IDs 1-5, legacy blocking section hidden. Confirm OFF through the saved preference and rule inspection, not a visible OFF switch. |
| BLK-02 | Legacy installation with no preference and complete canonical owned rules: ON preserved/saved. With no rules: OFF. With partial/mismatched rules or invalid preference (for example string false): correct OFF with bounded warning. Save migration before repair; unrelated keys/rules survive. Use a disposable legacy installation/harness with the same identity, not a new path. |
| BLK-03 | Prepare ON through the disposable popup-console setup above, then reopen the popup: saved true and canonical IDs 1-5 appear, and the legacy switch is visible ON. Navigate separately to youtube.com, instagram.com, x.com, tiktok.com and facebook.com, including representative www/subdomains and HTTP navigation. Eligible new main-frame requests show the local styled blocking page. Refresh it without a loop. |
| BLK-04 | Visit example.com and example.org/?site=youtube.com: no Eclipse redirect. Similar-looking unrelated hostnames must not match. |
| BLK-05 | Turn OFF: confirm saved false, removal of only IDs 1-5 and disappearance of the legacy switch. Enter each original site URL again: no Eclipse redirect. Site/network errors alone are not evidence of Eclipse blocking. |
| BLK-06 | Close/reopen and focus popup; test both states across extension reload and browser restart. Use the disposable popup-console setup to re-establish ON after OFF hides the switch. Confirm preference/rules and actual new navigations, not UI alone. |
| BLK-07 | Close worker DevTools and allow suspension or stop through supported tooling. Reopen popup: worker wakes/reconciles without polling and ON redirects still work. |
| BLK-08 | Rapid/concurrent interactions: controls disable while pending; final preference/rules agree. Closing popup during SET does not cancel it; reopening queries actual outcome. |
| BLK-09 | In disposable tooling remove owned rule 1 while saved ON, then open popup. GET restores canonical rules. Add an unused unrelated rule ID, toggle ON/OFF and verify it is preserved; remove only that test rule afterward. |
| BLK-10 | With separately prepared disposable instrumentation reject DNR update, then separately fail storage after DNR success, verification, and rollback. Never show false success. Prior preference/rules are restored best effort; failure remains visible; later GET recovers toward durable preference. Unknown state disables switch and Retry queries again without a loop. No shipped fault-injection mechanism exists. |
| BLK-11 | Send malformed SET with non-Boolean enabled from popup DevTools, and a control request from a non-popup context. Expect rejection/no mutation. Automated mocks are required for forged webpage/extension identities that cannot legitimately be produced manually. |
| BLK-12 | Load a configured site while OFF, then enable: existing document need not disappear, next eligible navigation redirects. Disable on block page: no automatic original-URL restoration; enter destination again. |
| BLK-13 | Reconnect Eclipse using synthetic tasks/pages and record its policy separately. Changing the legacy blocking switch must not change desktop page-reading consent; withdrawing that consent must not remove independently enabled blocking rules. There is no separate extraction switch or metadata side panel. A redirected document never shows cached original-page metadata. |
| BLK-14 | Check popup/worker/extension Errors: no normal-path unhandled rejection or runaway messaging. Check keyboard Tab/Space, focus, labels/status/error announcements and light/dark presentation. |

## Disposable Rule Fixtures

Run only in a disposable extension worker console. Inspect IDs first; never overwrite an existing unrelated rule or clear all rules/storage.

```js
// With saved ON, remove one rule and reopen popup to reconcile.
await chrome.declarativeNetRequest.updateDynamicRules({ removeRuleIds: [1] })

// Only if 999 is unused, install an unrelated synthetic rule.
await chrome.declarativeNetRequest.updateDynamicRules({
  addRules: [{ id: 999, priority: 1, action: { type: "block" },
    condition: { requestDomains: ["eclipse-fixture.invalid"], resourceTypes: ["main_frame"] } }]
})
// After preservation checks, remove only this fixture.
await chrome.declarativeNetRequest.updateDynamicRules({ removeRuleIds: [999] })
```

From the actual popup's DevTools console:

```js
await chrome.runtime.sendMessage({ type: "SET_BLOCKING_ENABLED", enabled: "true" })
```

## Limits and Provenance

Configured ON is not guaranteed enforcement under withheld access, competing extensions, caching or website service-worker paths. DNR/storage have no shared transaction; rollback is best effort. Blocking is voluntary, not system-level or retroactive DOM removal. Incognito acceptance is out of scope.

The current block page names both the desktop blocklist and popup switch (ECL-034); there is no supported developer-only toggle. This checklist adapts historical persistent-toggle and blocking regression scenarios preserved in Git `73f44f0`; previous results are not relabeled as current Chrome passes. Stage 1 corrected this procedure only and did not execute it.
