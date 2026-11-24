# Phase 3 Synthetic Acceptance

## Evidence and Boundaries

Phase 1 and Phase 2 browser acceptance were reported successful by the developer before this task. Phase 3 Chrome integration, real layout/visibility, quota enforcement, visual/accessibility checks, browser restart, and worker suspension are **Not run** by the coding agent. Automated results are recorded separately; mocks do not establish Chrome acceptance.

Executed automated check:

```sh
node --test tests/milestone1.test.mjs tests/phase2.test.mjs tests/popup.test.mjs tests/extraction-content.test.mjs tests/extraction-helpers.test.mjs tests/extraction-popup.test.mjs tests/extraction-cache.test.mjs
```

Final combined result: **144 passed, 0 failed, 0 skipped**. These are synthetic checks, not Chrome passes. Coverage includes blocking regressions, popup independence, search/URL rules, DOM filtering, current-document validation, cache limits, failed-opt-out recovery across worker instances, acknowledged cancellation, and delayed enabled-handshake rejection. The final focused source review found its two opt-out findings addressed with no new concrete regression; this was read-only review, not browser verification. `git diff --check` found no whitespace errors, with Git's LF-to-CRLF warnings only. `node --check tests/fixture-server.mjs` passed. A diff check confirmed blocking modules, the existing blocked page, and the original blocking popup script are unchanged. The manual fixture server was not launched.

Use a disposable Chrome profile and synthetic content only. Never inspect real private pages while debugging, paste real snapshots into Kilo/AI tools, or save personal browsing data in test artifacts. There is no side panel or extraction viewer in Phase 3.

## Load and Opt In

1. Use Chrome 112+. This covers document IDs/lifecycle and targeted messages, and avoids the 1 MB session quota used by Chrome 111 and earlier. The session budget is now 10 MB; practical quota failures are still possible.
2. Open `chrome://extensions`, enable Developer mode, and reload the existing unpacked extension at `apps/chrome-extension/`. Keep the same path/identity to preserve Phase 2 settings. Disable separate older test copies.
3. Review the increased site-access warning. Declared scripts intentionally cover all ordinary HTTP(S) websites; DNR host permissions remain limited to the five blocked domains. Browser restrictions and denied site access still apply. No `tabs`, `scripting`, `history`, `cookies`, or side-panel API permission was added.
4. Open the toolbar popup. Existing **Website blocking** behavior should be unchanged. New **Page extraction** defaults OFF, including on upgrade without its setting. Read its disclosure before enabling.
5. Enable Page extraction, wait for confirmation, and reload existing synthetic test tabs. Eclipse does not reload tabs or inject scripts programmatically. To stop collection, turn extraction OFF; this clears session snapshots/metadata without changing blocking.

## Synthetic Fixture

A manual-only Node loopback server is included. It was not launched by the coding agent. To run it yourself from the repository root:

```sh
node tests/fixture-server.mjs
```

Open `http://127.0.0.1:8765/` in Chrome. Stop the server with Ctrl+C when finished. The server serves only the synthetic fixture (or an empty page at `/empty`), binds loopback, performs no external requests, and logs no browsing information. Port 8765 must be available. Use `http://localhost:8765/` as a second ordinary hostname to test broad coverage across origins. A `file://` URL is deliberately unsupported.

The fixture includes article text, h1-h3 headings, hidden/CSS/aria-hidden text, form/password/hidden-field values, editable headings, an iframe, navigation/footer text, a long-content button, SPA routes, and full-document links. Excluded regions contain `SENTINEL` markers. No sentinel should appear in an accepted snapshot.

## Inspect Synthetic Data Only

From the extension's **service worker** DevTools console:

```js
await chrome.storage.local.get(["blockingEnabled", "extractionEnabled"])
await chrome.storage.session.get(null)
await chrome.declarativeNetRequest.getDynamicRules()
```

Records use `pageSnapshot:<tabId>` with trusted `tabId`, `documentId`, `frameId: 0`, opaque `generation`, and sanitized `data`. `pageNavigation:<tabId>` stores temporary generation/document metadata and an opaque route fingerprint, not a raw URL or navigation history. Session access is restricted to trusted extension contexts. Content scripts receive only consent/generation acknowledgements, never another tab's cached data.

During a failed/in-progress opt-out, the session may also contain `extractionOptOutPending: true`. This is a control-only recovery flag, not page content. It prevents a fresh worker from resuming a prior ON setting when the OFF write failed, and is removed after settings, cancellation, and cleanup succeed. OFF enumerates tab IDs only (no tab URLs/titles and no extra permission), awaits control-only STOP acknowledgements, then confirms cleanup. Missing/unloaded receivers are expected; a reachable script that does not acknowledge yields an error.

Do not paste actual session records into an agent or issue report. A synthetic PAGE_EXTRACTED example is:

```json
{
  "type": "PAGE_EXTRACTED",
  "sourceUrl": "https://www.google.com/search?q=robotics&token=SYNTHETIC_TOKEN#example",
  "generation": "opaque-worker-issued-generation",
  "payload": {
    "url": "https://www.google.com/search",
    "title": "robotics - Synthetic Search",
    "headings": ["Search results"],
    "excerpt": "Example search result text for testing.",
    "wordCount": 6,
    "searchQuery": "robotics",
    "searchProvider": "Google",
    "capturedAt": "2026-11-24T04:00:00.000Z"
  }
}
```

`sourceUrl` is transient validation input and is not cached. The worker derives identity from Chrome; it does not accept tab/document IDs in the payload. Search fields are both null on ordinary/unsupported routes.

## Acceptance Checklist

All real-browser scenarios below are **Not run** by the coding agent. Record Chrome version/profile/extension ID/date and actual observations when executed.

| ID | Steps and expected result |
| --- | --- |
| T01 | Repeat Phase 2 ON/OFF, reopen, reload, and restart checks. Five canonical IDs 1-5 and original redirect target/page remain unchanged. |
| T02 | Fresh install/upgrade without extraction preference: extraction confirmed OFF, no snapshot; blocking preference untouched. |
| T03 | Enable extraction, grant site access, and load both fixture hostnames or unrelated public non-sensitive pages. Eligible HTTP(S) sites are not domain-allowlisted. |
| T04 | Leave extraction ON and toggle blocking ON/OFF. Ordinary fixture snapshots continue; blocking state is independent. |
| T05 | Leave blocking ON and turn extraction OFF. Both extraction key prefixes disappear; later navigation produces no snapshot. DNR rules remain ON. |
| T06 | Load fixture. Verify normalized title/headings/body, no form/chrome/hidden text. |
| T07 | Click Make long content, or load `/long`. After the route refresh, excerpt has at most 1,000 words and 12,000 characters; wordCount equals final excerpt. |
| T08 | Load `/empty`; expect an accepted empty excerpt and wordCount 0, not an exception. |
| T09 | Search synthetic snapshot data for `SENTINEL`. No hidden/form/password/editable marker or heading should be present. Do not test with real secrets. |
| T10 | Confirm iframe markers are absent and no iframe document snapshot exists. |
| T11 | With synthetic search terms only, load `https://www.google.com/search?q=eclipse+synthetic+robotics`, `https://www.bing.com/search?q=eclipse+synthetic+robotics`, `https://duckduckgo.com/?q=eclipse+synthetic+robotics`, and `https://search.yahoo.com/search?p=eclipse+synthetic+robotics`. If accessible actual results load, provider/query match decoded terms. Provider/network restrictions are not extension failures. |
| T12 | With blocking OFF, load `https://www.youtube.com/results?search_query=eclipse+synthetic+robotics`; expect YouTube/query only if the actual page loads and site access allows capture. With blocking ON, a new eligible navigation redirects and has no original-page snapshot. |
| T13 | Load fixture `/?q=not-a-supported-search`, wrong provider routes, and empty queries. Query/provider must be null. Spoof hosts and exact aliases are covered by synthetic unit tests; do not depend on unrelated hosts existing. |
| T14 | Load fixture `/article?token=SYNTHETIC_TOKEN#SYNTHETIC_FRAGMENT` and `/password/reset/SYNTHETIC_SECRET`. Cached URL has no arbitrary parameters/fragment/credentials and obvious sensitive route remainder is redacted. Recognized submitted query remains separate. |
| T15 | Open two synthetic tabs with distinct routes. Snapshot keys, trusted tab IDs, document IDs, and data must remain distinct. |
| T16 | Use Full document navigation, then reload the same URL. Old snapshot is removed; new document ID is distinct even at the same URL. No previous-page content should remain pending capture. |
| T17 | In the same tab navigate to an enabled blocked domain, then to `chrome://extensions`, or close the tab. Old snapshot/metadata is invalidated; no unsupported/blocked original document is extracted. |
| T18 | Rapidly change routes/navigate while capture is pending. Delayed old messages must not overwrite current data. Generations/document/route rejection is also exercised by mocks. |
| T19 | Click Change SPA route several times, use Back/Forward, and change fragment. Prior snapshot clears, then one bounded refresh captures the latest route when the script is available. No blanket MutationObserver or polling. |
| T20 | Close worker DevTools and let Chrome suspend it (or stop through supported tooling), then reopen. Latest valid snapshots survive suspension; first extraction operation revalidates current frame identity. DevTools itself can prevent suspension. |
| T21 | Reload extension/restart Chrome. Settings survive, session data clears; reload synthetic test pages for fresh injection/capture. |
| T22 | In a disposable test harness, submit malformed/oversized/wrong-sender/wrong-generation data. Expect generic rejection and no sensitive logs. Automated mocks cover these failure paths; no production fault-injection flag is shipped. |
| T23 | Turn extraction OFF while a capture is pending. After confirmed OFF no snapshots may remain or be accepted. If clearing fails, error appears and collection stays disabled; retry/next worker activation clears when APIs recover. |
| T24 | Deny site access on a synthetic origin, or visit a Chrome-restricted page. Expect no receiver/no snapshot, not an injection/error loop. |
| T25 | Repeated explicit refreshes on identical generation/content should not create repeated PAGE_EXTRACTED messages or cache writes. Route changes intentionally issue new generations. |
| T26 | Inspect extension storage/network with synthetic data: only settings in local storage, none in sync, current snapshots in private session storage, no external calls from extension code, no page-data console logging. |

Also check popup keyboard Tab/Space behavior, visible focus, independent loading/error states, sticky errors, screen-reader disclosure/status announcements, light/dark appearance, and fit in Chrome's popup viewport. These checks are **Not run** by the agent.

## Limits and Recovery

- Extraction defaults OFF but manifest site access remains broad. Visible content may still contain personal information; heuristic filtering is not complete privacy protection.
- Up to 100 tab snapshots, 48 KiB per record, 30 headings, 1,000 words/12,000 excerpt characters; large pages may be partially traversed. Whitespace words are approximate for multilingual text.
- Search detection supports only specified exact host aliases/routes. Unsupported search variants get ordinary page extraction with null search fields.
- Content-script deduplication retains only a bounded numeric hint, not readable page content. It is not an anonymization or authorization mechanism; hash collisions could theoretically suppress a changed capture. Worker identity/generation validation remains authoritative.
- No form values/keystrokes, arbitrary frames, shadow-root traversal, background fetch, input listeners, screenshots, or external processing.
- SPA refresh waits 350 ms after a control trigger. Same-URL content changes and content arriving later than capture may be missed. There is no continuous rescan, keep-alive, or polling. Reload to refresh when necessary.
- Browser API validation and cache updates are not atomic with Chrome navigation. Synchronous barriers, serialized invalidation, final frame checks, and post-write invalidation prevent stale acceptance where observable; denied/unverifiable state fails closed instead of fabricating data.
- Session/API failures yield generic errors/no data, with later operations retrying initialization/cleanup. No unbounded retry loop is used.
- A failed settings write does not confirm opt-out. Its pending session flag preserves the stop intent across worker suspension, but a full browser restart clears session storage. If OFF could not be saved durably (or both storage areas are unavailable), the prior durable preference can survive a full restart. Retry and obtain confirmed OFF before relying on it. A saved OFF whose cache purge fails remains OFF while cleanup is retried.
- Already-loaded pages can remain visible/extractable after blocking is enabled until a real matching navigation occurs. OFF does not restore an original URL from the block page. DNR remains voluntary and browser-level.
- No side panel, active-tab extraction getter, AI classification, desktop integration, or later-phase implementation is included.
