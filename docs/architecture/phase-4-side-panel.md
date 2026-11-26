# Project Eclipse — Phase 4: Side Panel Integration

**Status:** Implementation specification, 2026-11-26  
**Prerequisites:** Phases 1, 2 and 3 V3 implemented; project owner reports V3 works.  
**Authority:** This document authorizes Phase 4 only. It supersedes the earlier prohibition on a side panel and authorizes the minimal permission/version changes below. The Phase 3 V3 metadata contract, consent, privacy and all unrelated prior requirements remain in force.  
**Basis:** Existing Phase 2 and Phase 3 V3 specifications, the user's reported session-storage sample, and Chrome API documentation. The actual repository/source implementation has not been inspected. Adapt to real file paths and helper names rather than assume the illustrative contracts already exist.

## 1. Goal and non-goals

Provide a read-only native Chrome side panel that automatically displays the latest valid Phase 3 V3 metadata for the currently active tab in the panel's own browser window. The panel is a debugging/inspection UI and a foundation for future classification, not a new collection system. Preserve the toolbar popup and both independent controls.

Required: open panel from popup, initial read of existing snapshot, updates on tab/navigation/cache/consent changes, clear empty states, safe rendering, and regression tests.

Not authorized: changing metadata extraction limits or provider coverage, body-text excerpts, deeper extraction, classification or AI, desktop communication, history dashboards, export, telemetry, external requests, persistent metadata, new blocking policies, auto-reloading/closing webpages, framework or dependency installation, incognito expansion. Opening the panel never implies consent or enables extraction.

## 2. Architecture

```mermaid
flowchart TD
  P[Existing popup: blocking and extraction controls] -->|User click: open panel| CP[Chrome Side Panel API]
  CP --> UI[Global side panel per browser window]
  C[Existing authorized content script] -->|PAGE_EXTRACTED| W[Existing MV3 service worker]
  N[Existing tab and navigation lifecycle] --> W
  W <-->|Latest validated snapshot and navigation state| S[chrome.storage.session]
  P -->|Existing GET/SET controls| W
  W <-->|Settings only| L[chrome.storage.local]
  W --> D[Existing DNR controller]
  UI -->|GET_ACTIVE_TAB_EXTRACTION with windowId| W
  W -->|Validated current view model| UI
  S -. Relevant storage change: invalidate and re-read .-> UI
  L -. Consent change: invalidate and re-read .-> UI
  T[Active-tab and navigation events] -. Invalidate and re-read .-> UI
```

- **Side panel:** own-window binding, subscribe to events, request a current view from worker, render only accepted responses, clear stale DOM immediately on invalidation. No direct cache mutation, extraction, enforcement, or direct reads of all tabs' snapshots.
- **Worker:** authoritative read endpoint; uses existing settings, cache validators, route identity, and serialization/lifecycle helpers. No assumption of an always-running worker. Reuse existing message dispatch conventions.
- **Popup:** existing switches and controls remain; add one button to open the global panel for this window. Keep existing toggle error handling and DNR semantics.
- **Storage, content script, DNR:** existing behavior remains; add only the minimal notifications or access helpers needed to read current state safely. Do not change collection triggers just to make panel opening work.

## 3. Repository structure (illustrative)

```text
project-eclipse/
  AGENTS.md
  README.md                              # update prototype instructions
  docs/architecture/
    chrome-extension-prototype.md
    phase-2-blocking-control.md
    phase-3-content-extraction.md
    phase-3-v2-randomized-extraction.md
    phase-3-v3-metadata-extraction.md
    phase-4-side-panel.md                 # this document
  apps/chrome-extension/
    manifest.json                        # sidePanel permission and default path
    background.js                        # current-view endpoint
    content.js                           # unchanged unless narrowly justified
    extraction/                          # preserve V3; reuse cache/freshness helpers
    blocking/                            # unchanged
    pages/                               # unchanged
    popup/
      popup.html                         # open button
      popup.js                          # user-gesture open handler
      popup.css                         # minimal styling
    sidepanel/
      sidepanel.html                     # accessible semantic markup
      sidepanel.js                       # window binding, event controller, safe rendering
      sidepanel.css                      # responsive, light/dark UI
      view-model.js                      # optional pure helpers, if helpful for tests
  tests/
    phase-4-manual.md
    ...                                  # focused tests using existing conventions
```

Use vanilla JS, HTML and CSS, local packaged scripts/styles only. Reuse existing structure; do not reorganize working modules. No new build system. Keep MV3 CSP and existing content-script loading order.

## 4. Manifest and opening the side panel

Add `sidePanel` to the existing permissions array, preserving all prior permissions. Add `side_panel.default_path` pointing to the packaged panel page. Illustrative partial fragment (merge; do not replace the manifest):

```json
{
  "permissions": ["sidePanel"],
  "side_panel": { "default_path": "sidepanel/sidepanel.html" }
}
```

Native Side Panel API is available on Chrome 114+; `chrome.sidePanel.open()` requires Chrome 116+. For the popup-button design use Chrome 116 or newer; if an existing `minimum_chrome_version` is higher retain it. If lower/absent, document the requirement and set at least 116 as needed. Do not use APIs requiring a newer version without checking compatibility; do not raise the minimum beyond what is needed without explanation. No new `tabs`, `activeTab`, `scripting`, `history`, `webRequest`, `unlimitedStorage` or host permissions: basic tab/window identity queries and activation events do not require broad tabs metadata access, and existing V3 permissions cover the freshness checks. If actual code needs more permission, stop and explain instead of silently granting it. Do not expose the side panel via web_accessible_resources.

- Retain `action.default_popup`. Do not set `openPanelOnActionClick: true` (it would conflict with the intended popup UX). No auto-opening on navigation or install.
- In the popup, resolve its containing window ID in advance using the appropriate Chrome API (`chrome.windows.getCurrent()` or equivalent); disable the button until a valid ID is known. On a trusted click, call `chrome.sidePanel.open({windowId})` directly in the user-gesture handler, before unrelated awaits or messaging. Handle API rejection with a generic accessible message. Use the global panel, not per-tab panel paths. Native Chrome side-panel selection is also a valid way to open it.
- In the panel context, bind to its actual containing browser window, using `chrome.windows.getCurrent()` in the panel context (or verified equivalent). Keep that ID for the instance; do not use last-focused window as a substitute. If window identity cannot be determined reliably, clear and show unavailable. Validate on initialization and reactivation; explicitly test multiple windows. The worker must query by the explicit window ID, never its own `currentWindow`/last-focused fallback.

## 5. Existing storage contract and view model

Phase 3 V3's existing payload is authoritative:

| Field | Type / maximum |
|---|---|
| url | sanitized HTTP(S) string; 2,048 characters |
| title | string; 200 characters; empty allowed |
| metaDescription | string or null; 500 characters |
| headings | array of at most 15 distinct strings, each up to 200 characters |
| searchQuery | string or null; 500 characters |
| searchProvider | supported provider enum or null; consistent with query |
| capturedAt | valid ISO timestamp |

Do not re-extract, reconstruct raw URL from metadata or change any limits. `excerpt` and `wordCount` remain absent. No arbitrary additional fields displayed.

Observed storage sample from the user's synthetic page (illustrative IDs):

```text
pageNavigation:<tabId> = {documentId, generation, pending, routeKey, updatedAt}
pageSnapshot:<tabId> = {tabId, documentId, frameId, generation, data: V3Metadata}
```

The sample had different document IDs/generations for two tabs at the same URL, and matching IDs between each navigation record and snapshot. The route keys matched across tabs. The exact route-key algorithm has not been verified; reuse the actual Phase 3 helper, including raw-route handling, rather than compare only sanitized URLs or assume a particular hashing algorithm.

Only latest-per-tab records are retained. `chrome.storage.session` remains the sole page-data cache; `chrome.storage.local` holds settings only. No panel-specific duplicate storage, history, sync, clipboard automation, or increased quotas. Keep panel metadata in ephemeral DOM/memory and release it on invalidation/closure. Do not change session storage access level to expose it to content scripts.

## 6. Worker read API and freshness

Add `GET_ACTIVE_TAB_EXTRACTION` to the existing dispatch mechanism (anticipated by the original Phase 3 spec). Example request from a trusted panel context:

```json
{"type":"GET_ACTIVE_TAB_EXTRACTION","windowId":42}
```

Example success with synthetic data:

```json
{
  "ok": true,
  "windowId": 42,
  "tabId": 123,
  "status": "ready",
  "data": {
    "url": "https://example.com/robotics",
    "title": "Introduction to Robotics",
    "metaDescription": "A guide to robot design and control.",
    "headings": ["Robotics", "Actuators", "Control systems"],
    "searchQuery": null,
    "searchProvider": null,
    "capturedAt": "2026-11-26T23:04:58.818Z"
  }
}
```

Other successful view states: `disabled`, `loading`, `unavailable`, `no_snapshot`, `no_active_tab`. Each carries `data: null`; tabId may be null if unavailable. `loading` covers known pending navigation or a bounded in-flight state, not indefinite waiting. Error: `{ "ok": false, "error": "VIEW_UNAVAILABLE" }` (or existing bounded generic error convention), no data. No internal route key, document ID, generation, full raw URL, or arbitrary storage dump need be returned to the UI. Internal identity remains mandatory for worker validation.

### Read sequence

1. Accept requests only from this extension's own packaged side panel document (check trusted Chrome message sender ID and exact expected extension-page URL; reject content scripts, webpages, unexpected paths, external messages, malformed requests). Use the panel-provided concrete window ID only after type/validity checks; never accept a request for arbitrary cached tab IDs. If runtime context identity is available, verify window association as well. No new externally_connectable API. Keep privileged control message authorization unchanged.
2. Check current extraction setting using the existing authoritative setting path/serialization. If not explicitly enabled, return `disabled` without metadata. Respect current browser/profile access restrictions.
3. Resolve active tab using `chrome.tabs.query({active:true, windowId})`. Require a valid tab ID, matching window and an eligible top-level document, or return an appropriate no-data state. Verify current frame/document/route using existing Phase 3 freshness checks (e.g. `webNavigation.getFrame` plus current route identity). Restricted pages, extension/block pages, denied site access or unverified documents must not receive cached data. Do not add a raw URL/title fallback from tabs API when extraction is off or access is denied. For an already-open blocked-domain page, preserve Phase 2 behavior; do not infer that the DNR redirect occurred from a hostname or blocking preference alone.
4. Within the existing bounded serialized lifecycle/read path, read only the current tab's navigation and snapshot keys. If navigation is pending, return `loading`. If there is no valid snapshot, return `no_snapshot`. Reject legacy/malformed records and any non-top-frame snapshot. Require matching tab ID, document ID, generation and verified current route/navigation state. A new document at the same URL is not the old document; a same-document SPA route change is not equivalent to a previous route with the same sanitized URL.
5. Recheck consent, selected tab/window and authoritative current document/route/generation as close to return as practical (including after awaited reads). Coordinate with existing invalidation/opt-out serialization. If state changed during read, return no data or bounded retry; never return the previous snapshot as a fallback. Use the existing V3 schema validator and construct a whitelisted view object. Do not log metadata or raw URLs.
6. Return only the current view. No new snapshot writes on ordinary reads. If the existing worker already exposes an equivalent validated read helper, reuse it. Missing cache after reload, eviction, or old un-injected tabs is a valid state, not a reason to bypass consent or start polling. Manual page reload can be suggested, not performed automatically.

Register worker message listeners synchronously as in previous phases; use the existing MV3 asynchronous response mechanism (e.g. return literal true if using sendResponse). Avoid competing listeners. Handle wake-up, storage failure, tab close and API errors safely; do not hold the worker alive with a long-lived port or timers.

## 7. Live UI refresh and race handling

Use an event-driven pull-on-invalidation model. Storage events are notifications, not authority to render their payload. Do not broadcast all page metadata or read all session keys from the UI.

### Events

- On panel initialization, register listeners first, then get owning window/current active tab and request a fresh view. This works even if the panel was closed during capture.
- `tabs.onActivated` for owning window: invalidate the old view immediately, remember the new tab ID if available, refresh.
- `tabs.onUpdated` for current tab on meaningful navigation/loading/completion changes (do not refresh for every irrelevant property); relevant top-frame `webNavigation` events, including same-document history/fragment routes if handled by Phase 3, may also invalidate promptly. Filter to current tab and top frame; do not use event URLs for display or logging. Reuse existing navigation invalidation flow.
- `chrome.storage.onChanged`: filter session keys `pageNavigation:<currentTabId>` and `pageSnapshot:<currentTabId>` and actual local extraction preference key. Clear stale display when identity/pending/snapshot removal or consent changes; re-read authoritative view, not event.newValue as rendered content. Ignore unrelated tabs/settings. On metadata-only update of the same valid route, refresh. When disabled, immediately clear displayed metadata and invalidate outstanding responses.
- `tabs.onRemoved`, `onReplaced`, `onAttached`, `onDetached` when relevant: resolve the active tab for the same owning window again and invalidate. `windows.onRemoved` for owning window: clear and stop. Reconcile on panel visibility/focus/resume, and optional Refresh button (read only). Do not switch to a different window simply because it gained focus.

### Concurrency

Maintain a monotonically increasing UI request epoch (or equivalent), separate from Phase 3 navigation generation. At invalidation, increment epoch immediately; clear old metadata before starting asynchronous work when tab/route/consent is uncertain. Coalesce bursts of notifications (e.g. 50–100 ms), without delaying invalidation. Each request captures epoch/window/expected tab; on completion discard responses if superseded, mismatched, panel closed, or returned tab no longer matches the active tab in that window. If rechecking active tab involves await, recheck epoch afterward too. Clear on errors. Only a latest validated ready response can populate DOM. No old-data flash when an A→B→A sequence occurs or a late response arrives after opt-out. Never use timestamp alone as a freshness test.

Do not rely on exact event order across Chrome APIs; snapshot acceptance and UI checks are complementary. If a pending navigation state persists without valid capture, display an honest waiting/no-data message and allow manual read refresh; no tight retry loops, frequent timers or artificial worker keep-alive. Any bounded one-off recovery retry must be documented and canceled when epoch changes. Remove listeners/cancel scheduled work on teardown where appropriate; reopening a panel must not accumulate subscriptions.

## 8. UI specification

Keep a compact, accessible layout suitable for a narrow native side panel. Use system fonts, light/dark support, semantic HTML and readable wrapping of long values; no remote fonts/icons/images. Suggested sections:

```text
Project Eclipse
Current page metadata                   [Refresh]
Status: Ready

PAGE
Title              Introduction to Robotics
URL                https://example.com/robotics
Description        A guide to robot design and control.

HEADINGS
• Robotics
• Actuators
• Control systems

SEARCH
Provider           Not a recognized search
Query              Not available

Captured           Local time (with timezone)
Metadata stays on this device for this session.
```

- Default display: seven V3 fields only. Missing descriptions show "Not provided"; missing title "Untitled"; empty headings "No relevant headings found"; both null search fields "No recognized search query". These are valid ready snapshots, not failures. Display capture time with explicit timezone (local formatted or ISO UTC), clearly distinct from current time. No live clock needed. The URL is sanitized and shown as non-clickable text; no restoration of removed parameters, no auto-navigation.
- Use a persistent polite status region (`role=status` or appropriate aria-live), keyboard-accessible button, clear labels and sufficient contrast; avoid announcing all long content repeatedly. Refresh button reads cache/current state only; never forces collection or modifies DNR/settings. No additional settings controls in panel; direct user to toolbar popup when disabled.
- `loading`: "Waiting for current page metadata…"; `disabled`: "Page extraction is off. Enable it in the Eclipse popup."; `unavailable`: "Metadata unavailable on this page." (may mention restricted or redirected pages as examples without guessing cause); `no_snapshot`: "No current metadata yet. If needed, reload this eligible page or check site access."; `no_active_tab`: "No active tab in this window."; error: "Could not read current metadata. Try Refresh." Every non-ready state removes all old fields and captured time from the visible DOM, not just hides them under a status banner.
- Treat all publisher/user metadata as untrusted. Build DOM with `textContent`/`createTextNode`, not `innerHTML`, `insertAdjacentHTML`, eval, inline handlers or dynamic URLs derived from payload. No Markdown/HTML rendering, no remote assets or auto-linking. A heading containing `<script>` or instruction-like content is inert text. Do not copy data automatically, log it, or transmit it anywhere. User can close the panel using native Chrome controls.

## 9. Privacy and scope invariants

Extraction remains explicitly opt-in and independent of DNR. Panel opening/refresh must not change consent, grant site access, inject scripts, or broaden coverage. Maintain session-only retention, cleanup on tab close/navigation/opt-out, and strict validation of current document. Show no metadata from background tabs in the panel. No new incognito support; respect existing Chrome restrictions and profile/window isolation; don't display another profile/window's data. Metadata can still be sensitive even without body text, so keep diagnostics synthetic and avoid actual browsing data in logs or Kilo prompts. No external requests or AI. Do not treat page metadata as trusted instructions.

## 10. Implementation order

1. Inspect AGENTS.md, original architecture, Phase 2 and all Phase 3 revisions, current manifest, worker, popup, cache/navigation utilities, tests. Confirm V3 baseline and actual storage/setting/message names. Identify any differences from the sample; document mapping without rewriting working components.
2. Implement/test the worker current-view endpoint using existing validation/serialization, explicit window scoping and no-data states. Add focused tests for stale records, pending navigation and opt-out races.
3. Add manifest registration and popup open button with direct user activation; verify version and permission delta.
4. Implement side panel event controller and safe rendering, including request epochs, initialization, teardown, empty/error states and optional read-refresh button.
5. Add tests, update README/manual guide, execute approved checks. Verify actual browser behavior manually or report browser tests not run. Stop after Phase 4.

## 11. Acceptance tests

Use existing test infrastructure, synthetic URLs/pages and mocked event timing where useful. Run existing regressions; don't claim browser coverage from mocks. No dependencies without approval.

| ID | Scenario | Expected |
|---|---|---|
| P4-01 | Existing Phase 2 popup opens | Two independent switches work; new open button works |
| P4-02 | Open side panel after metadata already captured | Immediate valid current snapshot after initial read, without new extraction |
| P4-03 | Panel open before first capture | No stale data; loading/no snapshot, then ready automatically |
| P4-04 | Page with all seven V3 fields | Values correct, bounded, no excerpt/wordCount |
| P4-05 | Missing description/title/headings/search | Honest placeholders; still ready for valid snapshot |
| P4-06 | Two tabs with different metadata, switch A/B | Only active tab shown; automatic update |
| P4-07 | Two tabs with same URL, distinct document IDs/generations | Correct independent records; no cross-tab confusion |
| P4-08 | Two windows with open panels; focus switches | Each panel stays bound to its own active tab |
| P4-09 | Rapid A→B→A, delay response from first A/B | Only newest epoch rendered; no stale flash |
| P4-10 | Full navigation or reload to identical URL | Clear old view; accept only current document/generation |
| P4-11 | Same-document SPA route change, sanitized URL equal | Old route data never reused as current; update valid snapshot |
| P4-12 | Pending navigation or mismatched document/generation/frame | No data; never show invalid snapshot |
| P4-13 | Close/replace/move active tab between windows | Re-resolve own active tab, clear old fields |
| P4-14 | Background tab's snapshot updates | No cross-tab render or unnecessary active refresh |
| P4-15 | Toggle extraction OFF while request pending | All old data cleared; late response ignored; cache cleanup preserved |
| P4-16 | Enable extraction again | Only fresh authorized snapshot displayed; no implicit capture on open |
| P4-17 | Navigate to Chrome internal/extension/restricted page or denied access | No data; no old snapshot/fallback |
| P4-18 | Strict blocked-domain redirect; blocking disabled case | Redirect page no metadata; permitted loaded page follows V3 consent |
| P4-19 | Worker suspension then reopen/refresh | Current valid snapshot accessible, no permanent worker required |
| P4-20 | Extension reload/browser restart; cache empty | Honest no-data state; preferences remain |
| P4-21 | Storage/API error, absent/evicted/malformed/legacy snapshot | Generic error/no data; no stale content, bounded retries |
| P4-22 | Untrusted webpage/content-script sends panel read request | Rejected; no data disclosed |
| P4-23 | Synthetic title/heading with HTML, script, long Unicode | Inert text, no execution or overflow; limits retained |
| P4-24 | Open/close/reopen repeatedly; refresh button | No listener accumulation, no cache writes/forced extraction on read |
| P4-25 | Inspect manifest/network/storage | Only authorized sidePanel permission/version/path change; no remote calls or durable history |
| P4-26 | Narrow panel, keyboard navigation, dark/light themes | Readable, accessible, no horizontal overflow |
| P4-27 | All five DNR domains and both switches; recognized query/description tests | Prior Phase 1–3 V3 behavior unchanged |

## 12. Manual Chrome verification

1. Ensure V3 has been integrated into the branch used by Kilo. After implementation, load the manifest-containing worktree folder via chrome://extensions (Developer mode → Load unpacked). Disable duplicate earlier Eclipse copies to avoid conflicting DNR rules. For tests of preference persistence, use the same extension ID/path in a disposable profile; different unpacked paths can produce distinct IDs. Reload extension and eligible test tabs as needed.
2. With extraction OFF, open popup, click Open Side Panel. Verify no metadata appears and neither switch changes. Enable extraction explicitly. Visit synthetic public test page with known title, description and headings; panel shows matching data when capture completes. Test a supported Google query with non-sensitive synthetic terms and a page without description.
3. Switch between two different pages and two same-URL tabs; navigate/reload/rapidly switch and test a synthetic SPA route. Open a second normal Chrome window with its own panel and distinct test content. Change focus and move/close tabs; verify both panels never show another window's active tab.
4. Disable extraction during navigation; confirm immediate clearing and no stale restoration. Navigate to chrome://extensions and each blocked domain with blocking ON; confirm no old data. Disable blocking independently and verify accessible pages can capture only when extraction is enabled. Do not assume DNR removes already-loaded pages.
5. Close panel, navigate, reopen; verify correct current view. Close worker DevTools before testing suspension. Reload/restart and verify empty cache/settings behavior. Use Refresh to retry a read, not force extraction. Test long/synthetic hostile metadata as literal text.
6. Inspect session storage only with synthetic tabs if needed, verify old keys removed as in V3 and no persistent duplicate history. Check existing blocking/extraction regression tests. Report actual browser version, cases run, pass/fail/not run and limitations.

## 13. Completion and boundaries

Report files changed, design and actual message/storage contract, manifest changes, opening behavior and minimum supported Chrome version, event/race handling, multi-window behavior, synthetic example, all actual test results (unit/syntax vs real browser), manual guide, known limitations, and any deviations from this specification. No Git commits/pushes, destructive commands, new dependencies, external directory access, or unapproved commands without permission. If a mismatch requires a substantive architectural change, report rather than silently broaden scope.

Phase 4 completes the initial test extension prototype when accepted. Future AI classification and progressive extraction are separate tasks requiring explicit approval. No classification accuracy claim is made in this phase.

## Official Chrome references

- https://developer.chrome.com/docs/extensions/reference/api/sidePanel — permission, manifest path, global panel and user-gesture open API.
- https://developer.chrome.com/docs/extensions/reference/api/tabs — basic tab query and lifecycle events.
- https://developer.chrome.com/docs/extensions/reference/api/windows — current-window semantics.
- https://developer.chrome.com/docs/extensions/reference/api/storage — session storage and onChanged.
- https://developer.chrome.com/docs/extensions/reference/api/webNavigation — frame/document/navigation lifecycle.
- https://developer.chrome.com/docs/extensions/develop/concepts/messaging — sender and asynchronous response.
- https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle — worker lifecycle.
