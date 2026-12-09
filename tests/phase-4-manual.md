# Phase 4 Native Side Panel Acceptance

## Actual Source and Scope

Inspection found two independent extension roots. **Load `apps/chrome-extension/chrome-extension/` for V3/Phase 4.** The outer `apps/chrome-extension/` is historical V2, and its existing 184-test suite still targets that copy. No source was moved, deleted, or silently copied between them. The actual nested V3 producer emits metadata only; Phase 4 leaves it and its URL/search helper unchanged.

The existing contracts are `extractionEnabled` in local storage, `extractionOptOutPending` in session storage, `pageSnapshot:<tabId>` records with `tabId/documentId/frameId/generation/data`, and `pageNavigation:<tabId>` with a SHA-256 raw-route fingerprint and generation. Reads use the existing serialized extraction queue and synchronous navigation barriers. They do not call `prepare()`, purge/migrate cache, write metadata, inject scripts, enable extraction, or force captures.

Manifest delta in this nested root:

- Extension version `0.3.0` to `0.4.0`.
- Minimum Chrome `112` to `116`; no higher existing minimum was lowered.
- Only added permission: `sidePanel`.
- Added `side_panel.default_path: "sidepanel/sidepanel.html"`.
- Existing popup/default action, broad HTTP(S) content-script matches, five DNR host permissions, and web-accessible resources remain unchanged. No `tabs`, `activeTab`, `history`, broad hosts, scripting, or storage-retention increase.

## Read API and Synthetic Example

The packaged panel sends `{type: "GET_ACTIVE_TAB_EXTRACTION", windowId: 42}`. It must have its own extension ID, exact packaged panel URL, and a runtime document context that Chrome identifies as a side panel in window 42. Popup pages, ordinary extension tabs, web pages, content scripts, foreign extensions, and requests carrying arbitrary tab IDs are rejected.

The worker selects only `{active: true, windowId: 42}`, checks consent and pending opt-out, verifies top-frame lifecycle/document identity, exact raw-route fingerprint and navigation generation, matching snapshot identity, V3 schema, and current origin access. `permissions.contains()` only checks an existing content-script host grant; it adds no permission and requests nothing. It is checked before and after cache reads. Chrome Web Store pages are explicitly unavailable. Epoch/barrier checks reject navigation, activation, movement, access changes, and opt-out during awaits.

Synthetic ready response:

```json
{
  "ok": true,
  "windowId": 42,
  "tabId": 7,
  "status": "ready",
  "data": {
    "url": "https://example.org/robotics",
    "title": "Synthetic Robotics",
    "metaDescription": "A synthetic guide to robotics and control systems.",
    "headings": ["Robotics", "Control systems", "Actuators"],
    "searchQuery": null,
    "searchProvider": null,
    "capturedAt": "2026-11-26T23:45:00.000Z"
  }
}
```

No document IDs, raw URL parameters/fragments, route hashes, arbitrary storage keys, excerpt, or wordCount are disclosed. Non-ready success responses have `data: null` and one of `disabled`, `loading`, `unavailable`, `no_snapshot`, or `no_active_tab`. Disabled may have `tabId: null` because consent is checked before tab selection. Errors are generic `VIEW_UNAVAILABLE` without private details.

## Evidence

Executed baseline: **184 historical V2 tests passed** before changes. Final combined run: **332 passed, 0 failed, 0 skipped**. This comprises the 184 historical regressions plus 148 tests targeting the current nested root: 28 V3 baseline, 75 panel reads, 15 gesture opener, 27 panel DOM/event tests, and 3 worker/manifest/fixture integrations. The new tests cover metadata schema/limits, no body reads, provider parsing, authorization, window/document/route/generation checks, consent races, site-access withholding, ignored background-tab movement, and read-only worker restarts. These use synthetic VM/API mocks and do not count as Chrome passes.

Executed combined command:

```sh
node --test tests/milestone1.test.mjs tests/phase2.test.mjs tests/popup.test.mjs tests/extraction-content.test.mjs tests/extraction-helpers.test.mjs tests/extraction-popup.test.mjs tests/extraction-cache.test.mjs tests/extraction-v2.test.mjs tests/extraction-v2-integration.test.mjs tests/v3-baseline.test.mjs tests/panel-read.test.mjs tests/panel-open.test.mjs tests/sidepanel.test.mjs tests/phase4-integration.test.mjs
```

`node --check tests/fixture-server.mjs` passed without starting the server. The synthetic fixture script compiled in the integration test without executing it. `git diff --check` found no whitespace errors, with Git's configured LF-to-CRLF warnings only. A diff check confirmed historical extension code and current V3 content producer, metadata/search helpers, blocking/page files, and existing popup toggle scripts are unchanged. No data-bearing browser test was executed.

A final focused read-only review found the access-revocation issue resolved, with no new concrete privacy/freshness regression in current access checks, per-tab movement guards, or explicit panel reconciliation. This was source review only, not an independent test rerun or Chrome acceptance.

The coding agent did **not** launch Chrome or the loopback fixture server. Native panel opening/user-activation, actual multi-window runtime context binding, Chrome event ordering, site-access revocation, real rendering/accessibility, browser restart, and worker suspension are **Not run**. The developer reported earlier phases successful; this document does not re-label those reports as newly executed tests.

## Setup and Native Opening

1. Use Chrome 116 or newer and a disposable test profile. Keep any real private pages out of the test profile.
2. Open `chrome://extensions`, enable Developer mode, and load the **nested** `apps/chrome-extension/chrome-extension/` folder. If this exact V3 path is already loaded, click Reload rather than remove/reinstall. Loading a different root/path may create a distinct extension ID and does not migrate preferences.
3. Disable any separate older Eclipse copy so DNR redirects cannot interfere. Review the existing broad HTTP(S) access disclosure. V4 adds no broad site access.
4. Pin Eclipse if useful, click its toolbar icon, and verify both switches remain. The Open Side Panel button initially waits for its owning window ID; then clicking calls `sidePanel.open({windowId})` directly within the user gesture, without a preceding awaited call.
5. With extraction OFF, open the panel. It must show disabled with no metadata, not enable extraction or open automatically on navigation. Toolbar clicks must continue opening the popup.
6. Enable extraction explicitly in the popup and reload eligible synthetic tabs. Opening/Refresh does not start capture on uninjected existing pages. Chrome's native side-panel selector can also choose Eclipse; it is a browser panel, not a page overlay/new tab.

## Synthetic Fixtures

Run manually from the repository root if desired:

```sh
node tests/fixture-server.mjs
```

This existing manual-only server binds `127.0.0.1:8765`, logs only its fixed startup message, and makes no external requests. Stop with Ctrl+C. It now serves:

- `http://127.0.0.1:8765/p4/robotics`: title, description, three robotics headings.
- `http://127.0.0.1:8765/p4/astronomy`: distinct title/description/headings.
- `http://127.0.0.1:8765/p4/missing`: empty title, no descriptions or headings; no prose fallback.
- `http://127.0.0.1:8765/p4/hostile`: literal HTML-/instruction-looking metadata that must remain inert text.
- The SPA topic button changes metadata and route, including query state, without changing the sanitized `/p4/route` URL between topics.

Only title/meta/headings are captured; paragraph and form sentinel text must never become an excerpt. Do not inspect or paste real browsing snapshots into Kilo, AI tools, issues, or logs.

## Two-Window Verification

1. In window A, open robotics and astronomy tabs; select robotics. Open Eclipse's panel and verify robotics metadata, stored capture time in UTC, and the no-search placeholder.
2. In window B, open astronomy and open its own Eclipse panel. Verify B shows astronomy while A remains robotics. Focusing B must never retarget A's panel.
3. Change B's selection and navigate its background tab while observing A. A must retain only its own valid active-tab metadata, not clear/render B's data from unrelated events.
4. Switch A rapidly robotics -> astronomy -> robotics. The old fields must clear as soon as the selection changes. Delayed responses must not flash another tab or old document's values/time.
5. Duplicate the robotics tab and reload the original at the exact same URL. Each document remains distinct despite equal URLs. No previous document's record may be used while a new capture is pending.
6. Drag the selected tab from A to B and back; test attaching, detaching and replacing a current tab when Chrome supports it. Each panel resolves its own active tab again. Close A's selected tab and verify the next active tab or an honest empty state; close B and verify no orphan updates/errors.
7. Use the SPA topic button repeatedly and Back/Forward, including quick route changes. The panel must clear promptly and then show only the current topic, even though sanitized URLs can match. Never show data from the old route/generation.
8. Turn extraction OFF while quickly switching tabs/refreshing. All panels immediately clear metadata and pending reads are invalidated. OFF clears session snapshots via existing V3 behavior. Re-enable explicitly and reload fixtures for fresh data.
9. Refresh/reopen/resume the panel after hiding it. It must revalidate its own window and consent, including when it was inactive during a settings change; no polling or worker keep-alive.

## Acceptance Checklist

All Chrome statuses below: **Not run by the coding agent**. Record Chrome version/profile/extension ID/date, expected versus observed state, and only synthetic evidence.

| ID | Expected verification |
| --- | --- |
| P4-01 | Popup click opens native global panel in the same window; no overlay/tab imitation or toolbar override. |
| P4-02 | OFF shows disabled; opening/Refresh never enables extraction or forces capture. |
| P4-03 | Enabling through popup plus fixture reload eventually shows the seven validated fields. |
| P4-04 | Data is the existing stored snapshot; reads do not change capture time/settings/cache or recollect metadata. |
| P4-05 | A-B-A switching immediately clears old metadata; only newest active-tab response renders. |
| P4-06 | Two windows remain independent even when another becomes focused. |
| P4-07 | Background-tab navigation, subframes, irrelevant tab properties and other-window cache changes do not retarget the panel. |
| P4-08 | Full navigation/reload at the same URL clears old document data, including when sanitization matches. |
| P4-09 | SPA/query/fragment changes invalidate route/generation and show new capture or honest no-snapshot. |
| P4-10 | OFF during a pending read immediately clears fields and capture time; stale ready responses cannot revive them. |
| P4-11 | Re-enable uses fresh valid data; Refresh/resume revalidates authority, not a stale cached disabled state. |
| P4-12 | Missing description/title/headings/search uses Not provided/Untitled/No relevant headings found/No recognized search query. |
| P4-13 | A recognized synthetic submitted provider/query displays correctly; arbitrary query parameters on fixture URLs remain null. Use synthetic terms only for actual search-result URLs. |
| P4-14 | `/p4/hostile` markup-looking content renders literally, creates no image/script/link, and triggers no instruction execution. |
| P4-15 | No metadata on denied/unverified/current restricted page or while no eligible snapshot exists. |
| P4-16 | Restricted `chrome://` pages and the Eclipse block page never inherit previous original-site metadata. |
| P4-17 | Revoke site access after a valid capture while keeping the document open; panel clears and cannot disclose the old record on Refresh. Restore access and reload for a fresh capture. Test Chrome Web Store too. |
| P4-18 | Close worker DevTools and allow/stop the worker using supported tooling, then Refresh. Valid session snapshots are verified without recollection; no keep-alive. |
| P4-19 | Reload extension/restart Chrome: preferences survive; session metadata clears, then fixture reload allows a fresh capture. |
| P4-20 | Close/reopen panel, hide/show, change focus, and resume: revalidate owning window and current view, not the last-focused global window. |
| P4-21 | DNR five IDs/domains/redirect and both popup switches retain behavior and persistence. |
| P4-22 | Keyboard Tab/Enter/Space and visible focus work; narrow panel scrolls/wraps; status announcements and light/dark styles remain readable. |
| P4-23 | Panel uses only own-window active reads, no arbitrary-tab getter, global cache dump, automatic links, exports, permanent history, or external transmission. |
| P4-24 | No normal-path worker/popup/panel errors; inaccessible receiver/page failures produce bounded empty/error states without retry loops. |
| P4-25 | Older Chrome is rejected by minimum 116; runtime context uncertainty fails closed rather than choosing another window. |

## Known Limits

- Native opening, Chrome runtime `SIDE_PANEL` document/window association, permissions-change events, real CSS/accessibility, and asynchronous event ordering require actual Chrome verification. If Chrome cannot verify a panel context, the read fails closed with no metadata.
- Chrome provides no atomic transaction combining tab selection, navigation, consent, permissions, and storage. Worker guards/final checks plus panel epochs and post-response selection queries reject observable changes, not an impossible browser-wide lock.
- Current-origin permission checks are read-only and include content-script origins. They do not bypass browser restrictions or obtain a grant; denied/uncertain access yields unavailable/error. Enterprise or browser-specific restrictions still need real-browser testing.
- Same-URL dynamic metadata that V3 has not captured can remain absent/old within the same current document. Phase 4 does not add observation, resampling, body extraction, or on-demand capture.
- Publisher metadata may be absent, generic or sensitive. The panel is not a summary, classifier, factual verifier or secret detector. V3 limits and existing session retention remain unchanged.
- Popup gesture opening pre-resolves its own window once; reopening the popup retries a failed lookup/open. It does not fall back to a last-focused window.
- The duplicate source roots remain intentionally in place. Use the nested V3 path and do not treat the historical V2 test suite as coverage of the metadata-only viewer by itself.
- No AI, later phase, incognito enhancements, desktop integration, framework, dependency, permission request UI, or permanent browsing history was added.
