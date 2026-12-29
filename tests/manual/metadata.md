# Metadata Acceptance

## Evidence and Setup

**Native Chrome status: Not run by the coding agent.** Record Chrome version/profile/extension ID/date and observed outcomes separately from automated mocks. Use only synthetic pages, terms and sentinels. Never paste real snapshots/searches into AI prompts, issue reports, logs or test artifacts.

1. Load/reload `apps/chrome-extension/` in Chrome 116+ using a disposable profile. Disable duplicate Eclipse copies. Keep the same path/ID for preference tests; a root move alone does not migrate another extension identity.
2. From repository root start the existing manual loopback server:

```sh
npm run test:server
```

The command runs `tests/fixture-server.mjs`, binds `127.0.0.1:8765`, and serves synthetic content without external requests or browsing-data logs. Direct equivalent: `node tests/fixture-server.mjs`. Stop with Ctrl+C. No dependency install is needed.

3. Use only `/p4/robotics`, `/p4/astronomy`, `/p4/missing`, `/p4/hostile` and `/empty` on that server. These route names are fixture compatibility paths, not current development-stage names. The topic button performs SPA navigation between topics while sanitized `/p4/route` stays equal.
4. Fresh/absent extraction setting is OFF. Read the broad-access disclosure, enable Page extraction explicitly, then reload synthetic tabs for fresh scripts. Opening the side panel does not inject or capture.

Isolate this metadata suite by leaving desktop assessment inactive or page-reading consent OFF. Assertions about no body text, inspection or transmission below apply to the metadata lane, not separately authorized local assessment. Metadata OFF does not stop that other lane. Cross-consent checks belong to [desktop acceptance](desktop-acceptance.md); use only synthetic data there as well.

## Contract

Inspect only the relevant synthetic record in the worker console, avoiding an all-session dump:

```js
const [tab] = await chrome.tabs.query({ active: true, windowId: 42 }) // Substitute test window ID.
await chrome.storage.session.get([`pageSnapshot:${tab.id}`, `pageNavigation:${tab.id}`])
await chrome.storage.local.get(["blockingEnabled", "extractionEnabled"])
```

Snapshot data must contain exactly `url`, `title`, `metaDescription`, `headings`, `searchQuery`, `searchProvider`, `capturedAt`. No excerpt/word count/body text. Title <=200, description <=500, <=15 distinct headings each <=200, URL <=2,048, recognized query <=500 UTF-16 units. Timestamp is canonical ISO UTC. Internal snapshot tab/document/generation must agree with current navigation, not merely sanitized URL.

## Checklist

All cases below are **Not run in native Chrome**. Cases needing fixture variants should use disposable in-browser synthetic modifications followed by an existing authorized capture trigger; do not add production capture hooks or assume Refresh forces capture.

| ID | Steps and expected result |
| --- | --- |
| META-01 | With extraction OFF and assessment inactive, load fixtures/open panel: no metadata-lane inspection/search collection or accepted snapshots. Blocking remains independent. Enable/reload: current metadata captured. Separately consented assessment is not disabled by this switch. |
| META-02 | Robotics/astronomy: matching normalized title, standard description and three relevant headings. NAV/FORM/INPUT/HIDDEN/SIDEBAR sentinels and body prose absent. No iframe/form/editable/password values ever read. |
| META-03 | In a disposable synthetic variant blank/remove standard description: OG fallback. Remove both: null, even with long body/footer prose. Multiple mixed-case tags: first nonempty standard wins over earlier OG. Only the specific permitted head description attributes are the non-rendered-content exception. |
| META-04 | `/p4/missing` and `/empty`: valid empty title/headings, null description/search; no invented title, summary or body fallback. Publisher misleading description remains bounded supplied text, not corrected/generated prose. |
| META-05 | Synthetic oversized title/description/headings: exact caps, whitespace normalization, distinct-after-truncation headings, no split surrogate pair. Many/deep candidates stop at documented work budgets rather than scanning unlimited content. A huge body without headings is not collected. |
| META-06 | Synthetic main/article/body headings, meaningful article header, hidden/editable descendants, ancillary chrome and frame content: retain only eligible H1-H3 in expected preference/order. Eligible below-viewport headings may remain. |
| META-07 | Navigate fixture with `?q=synthetic&token=not-a-real-secret#synthetic`: sanitized URL has neither query nor fragment; arbitrary q is not a recognized search. Synthetic obvious sensitive path redacts remainder; overlong path uses valid origin. Heuristics are not exhaustive secret detection. |
| META-08 | With synthetic terms only, visit supported Google/Bing `/search?q=`, DuckDuckGo `/?q=`, Yahoo `/search?p=`, and YouTube `/results?search_query=` when blocking OFF and access allows. Provider/query accurate; decoded once, <=500. Wrong/spoof host/path, repeated/empty/oversized parameter returns both null. Do not use real private searches or bypass certificate/host restrictions to fabricate providers. Pure parser tests cover URLs unsafe/impractical to navigate. |
| META-09 | Two different tabs and two same-URL documents: independent trusted records. Reload/full navigation/rapid topic SPA changes/query/fragment/Back/Forward: previous snapshot invalidated; delayed old generation cannot overwrite current. Same sanitized URL is insufficient identity. |
| META-10 | Navigate to unsupported/internal page, DNR block page, navigation error, then close/replace tab: obsolete record removed or unavailable; no original blocked-page fetch or stale panel fallback. Subframe events do not retarget top-frame data. |
| META-11 | Repeated same-generation notifications/retries: no uncontrolled writes/new timestamp. Panel read/Refresh/worker wake does not recollect. New authorized document/route permits a new capture even if bounded metadata matches. |
| META-12 | Disable extraction while a capture/handshake/navigation is pending: reachable scripts stop, snapshots/navigation purge, no accepted late data. Blocking/unrelated keys survive. Re-enable explicitly and reload for fresh capture. |
| META-13 | Separately prepared disposable fault instrumentation: failed OFF save/cancellation/purge reports error, collection remains fail-closed, pending stop marker permits retry after worker restart. Cleanup attempted even after save failure. No production fault flag is provided. |
| META-14 | Close worker DevTools and allow suspension: current valid session data survives/revalidates. Reload extension/restart browser: settings survive, snapshots clear; reload synthetic tabs if needed. |
| META-15 | In mock/disposable harness test malformed/legacy/oversized/foreign/stale message and old body-bearing record: reject/no data, no legacy copy into description; settings unchanged. Cache quota/write failure recovers with no stale fallback. Record/count caps are not a promise of available Chrome quota. |
| META-16 | Withhold site access and test restricted Chrome Web Store page: no unauthorized capture or repeated receiver loop. Revoke access after capture: panel read cannot disclose it. Regrant and reload eligible fixture; no automatic permission request. |
| META-17 | Verify extension-owned durable settings are only blockingEnabled/extractionEnabled; metadata snapshots/identity are trusted session-only. desktopPolicy may also occupy trusted session storage, independently. With assessment inactive, no metadata-lane capture transmission, analytics or content logs. Authorized local native assessment is a separate flow, never external transmission. Site traffic is not extension transmission. |
| META-18 | Exercise all five blocking domains with both switches independently. New redirected requests yield no original-page capture; already-open pages follow actual loaded document, not a blanket assumption that enabling blocking removed them. |

## Limits and Provenance

Broad HTTP(S) metadata may still reveal sensitive information. Descriptions are publisher signals, not summaries/accuracy guarantees. Same-URL asynchronous updates, late loading, shadow DOM and inaccessible browser surfaces are best effort/unsupported; no continuous observation is promised.

This procedure adapts the historical metadata-only acceptance contract and surviving consent/cache/privacy regressions at Git `73f44f0`. Earlier excerpt/random-window assertions are intentionally not acceptance criteria for current source. The historical 332-test baseline was mocked and predates consolidation; final automated evidence belongs to the integration report, not an invented count here.
