# Side Panel Acceptance

## Evidence and Setup

**Native Chrome status: Not run by the coding agent.** Actual gesture activation, SIDE_PANEL runtime/window association, site-access revocation, event ordering, suspension/restart, visual/keyboard/accessibility behavior need native verification. Record browser version, disposable profile, extension ID, date and each expected/observed result. Mock passes do not establish these behaviors.

1. Load `apps/chrome-extension/` in Chrome 116+. Reload an existing installation rather than remove/reinstall when testing persistence. Different unpacked paths can create different IDs/storage; disable duplicate Eclipse copies.
2. Start `npm run test:server` from repository root (equivalent `node tests/fixture-server.mjs`). It is the existing manual-only `127.0.0.1:8765` synthetic server; stop with Ctrl+C. No dependencies/external service are needed.
3. Use `http://127.0.0.1:8765/p4/robotics`, `/p4/astronomy`, `/p4/missing`, `/p4/hostile`; `/p4/route` is produced by the topic button. Keep these fixture compatibility paths. Do not use historical body-excerpt fixtures or real private pages to assess current metadata behavior.
4. Open popup: both switches remain. Open Side Panel waits for its own window ID, then uses a direct user click to open the native global panel there. Toolbar still opens popup; Chrome native side-panel selector may also select Eclipse.
5. Start with extraction OFF: panel shows disabled and changes neither setting. Enable explicitly in popup and reload eligible fixture tabs. Opening/Refresh does not force capture or grant access.
6. For the `0.4.1` patch, reload the extension, then close/reopen its panel. First opening performs one local query navigation before reading metadata; expect one bound document, not repeated reloads. No website navigation or new capture is forced by this bootstrap.

For standalone expectations keep desktop assessment inactive and desktop-owned blocking released; record any intentionally enabled desktop policy separately. The panel's metadata consent is not desktop page-reading consent. No panel read authorizes assessment or future desktop monitoring.

## Current Read Contract

The panel sends `{type:"GET_ACTIVE_TAB_EXTRACTION",windowId}`. Its initial packaged URL has exactly `windowId` and `panelInstance` query fields, bound by trusted panel code to `windows.getCurrent()` before reading. Worker verifies exactly one matching native SIDE_PANEL context for the full Chrome-attached sender URL; supplied document IDs and concrete context window IDs must agree. Chrome may omit non-tab sender document ID and report context window `-1`; then the trusted document binding supplies ownership, not independent worker attestation. The instance UUID is a discriminator, not an authorization secret. Unbound/ambiguous/other-window contexts fail closed.

Worker selects `{active:true,windowId}`, validates current frame/document/route/generation, consent and site access, and returns seven-field current metadata only. No arbitrary-tab API, internal cache identity, raw webpage query-bearing URL or storage dump is exposed. The panel's local control query is not captured browsing metadata.

Reads are side-effect free even after worker suspension: no capture initialization, purge/migration/write, consent mutation, injection, permission request or recollection. No-data statuses are disabled/loading/unavailable/no_snapshot/no_active_tab with null data; generic error contains no page details. A valid missing-field snapshot can still be ready.

## Checklist

All cases below are **Not run in native Chrome**.

| ID | Steps and expected result |
| --- | --- |
| PANEL-01 | Popup click opens native global panel in the same window, not a page overlay/tab. No auto-open on navigation/install or toolbar override. Error/uncertain window context fails closed, not last-focused fallback. |
| PANEL-02 | Open after fixture capture: display existing seven-field snapshot. Compare timestamp/session record before/after opening and Refresh: no recapture/cache/settings changes. Open before capture: honest waiting/no-snapshot, then current data when captured. |
| PANEL-03 | `/p4/missing`: ready placeholders Untitled, Not provided, No relevant headings found, No recognized search query. Capture time is stored UTC, not a running clock. |
| PANEL-04 | In window A select robotics, in window B select astronomy, open panels in both. Focus/select/navigate B: A must remain bound to its own active tab. Repeat with same-URL tabs having different document IDs/generations. |
| PANEL-05 | Rapid A-B-A tab switches: old fields/time clear immediately; no late prior A/B response flashes stale data. Use mock deferred-response checks for deterministic race evidence; visual observation alone cannot establish every interleaving. |
| PANEL-06 | Reload at identical URL/full navigate/quick SPA topic changes/Back/Forward/query/fragment: invalidate promptly and show only valid new document/route or honest no-data. Sanitized `/p4/route` can remain equal between topics; no old-generation reuse. |
| PANEL-07 | Move selected tab between windows and back; close/replace active tab where Chrome supports it; close one window. Each panel resolves own active tab, no orphan updates. Background-tab movement/cache/navigation and other-window events do not retarget unrelated panel. |
| PANEL-08 | Disable extraction during read/navigation/switching: immediately remove every field/time and ignore late ready response. Session cleanup remains intact. Re-enable explicitly and reload fixture: fresh data only; opening never enables consent. |
| PANEL-09 | Hide/show, focus, close/reopen and resume panel after consent changes: revalidate owning window and authority, including missed notifications. Refresh is read retry, not polling or capture; repeated opening does not accumulate listeners. |
| PANEL-10 | Navigate to chrome://extensions, Eclipse block page and known Chrome Web Store routes: no original/prior metadata. Withhold site access: unavailable/no data without tab-title/raw-URL fallback. |
| PANEL-11 | After valid capture revoke site access without navigating, then Refresh. Old snapshot must not disclose. Restore access and reload for fresh eligible capture. Current-origin contains check is read-only; no grant/request UI or added permission. |
| PANEL-12 | Close worker DevTools, allow/stop worker using supported tooling, then Refresh/reopen. Verify valid session snapshot without recollection or permanent worker. Reload extension/restart Chrome: settings persist, session clears, honest no-data until new eligible capture. |
| PANEL-13 | Missing/evicted/malformed/legacy record or storage/API failure in disposable harness: generic error/no-data, cleared DOM/time, no stale fallback/unbounded retries. Pending navigation shows loading only as an honest state, not invented content. |
| PANEL-14 | Send read request from popup, ordinary extension tab, webpage/content script or foreign sender in authorized mock/disposable tooling; include arbitrary tabId, forged window/context and malformed shape. Reject with no data. No production debug getter is exposed. |
| PANEL-15 | `/p4/hostile`: literal HTML/script/instruction-like metadata remains text, no image/script/link/event execution. URL non-clickable, no automatic copy/export/navigation or external fetch. Long Unicode wraps and remains bounded. |
| PANEL-16 | Test all five blocking domains/subdomains and independent popup switches. Redirect page has no original metadata; OFF permits new eligible loads subject to consent/access, not automatic restoration. Existing loaded pages need not be retroactively removed. |
| PANEL-17 | Narrow panel, light/dark, Tab/Enter/Space, visible focus, status/error announcements, long text wrapping/scrolling: readable and operable without horizontal overflow or repeated full-content announcements. |
| PANEL-18 | Inspect manifest/network/storage with synthetic tabs: six API permissions (DNR-with-host-access, storage, webNavigation, sidePanel, nativeMessaging, alarms), broad HTTP(S) host access and top-frame script matches; five domains describe manual rules, not manifest host scope. Panel is not web-accessible, adds no duplicate cache/keep-alive/permission request and exposes no arbitrary-tab reads. No remote content transmission or durable page content. Desktop integration may hold a Native Messaging port and session policy independently. |
| PANEL-19 | With synthetic metadata already captured, open the panel on Chrome 116+ and the current Chrome build. Verify its bound initial query, sender/context URL agreement and metadata display. Inspect property presence/IDs only if diagnosing contexts; do not log real page payloads. Test absent sender document ID/unassociated context window where the browser exhibits them. |
| PANEL-20 | Repeat two-window, close/reopen, reload and worker-suspension checks. The local instance query can be reused after reload only with actual own-window/current-context revalidation; a base-path restoration safely bootstraps once. No base-path reload loop or same-document replaceState binding is acceptable. |

## Limits and Provenance

Chrome provides no atomic transaction across selection/navigation/consent/access/storage. Worker barriers/final checks and UI epochs reject observable changes, not every theoretical interleaving. Unverified runtime context/access fails closed. Same-URL metadata not recollected by existing capture triggers can remain unchanged; Refresh cannot fix that by force capture.

This checklist adapts historical native side-panel procedures and metadata/DNR regressions preserved in Git `73f44f0`. The historical 332-test mocked baseline is not native-browser evidence and is not the final consolidation count. Earlier developer reports are historical reports, not newly executed acceptance.
