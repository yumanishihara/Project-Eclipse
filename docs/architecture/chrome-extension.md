# Chrome Extension Architecture

This document describes the extension in `apps/chrome-extension/`. Standalone blocking, metadata capture and the panel work without the desktop application; assessment and desktop policy enforcement require it. Application package version is `0.4.1`, Chrome manifest schema is `3`, and minimum Chrome is `116`. Intended behavior, status, defects and decisions are authoritative in [requirements](../requirements.md), not inferred from historical instructions or source alone.

## Manifest and Boundaries

| Configuration | Current value and purpose |
| --- | --- |
| `manifest_version` | `3` |
| `background` | Module service worker `background.js` |
| `action.default_popup` | `popup/popup.html`; toolbar action remains a popup |
| `side_panel.default_path` | `sidepanel/sidepanel.html`; global panel per window |
| API permissions | `declarativeNetRequestWithHostAccess`, `storage`, `webNavigation`, `sidePanel`, `nativeMessaging`, `alarms` |
| Host permissions | `http://*/*`, `https://*/*`; Chrome requires them to redirect any website on the user's blocklist |
| Content matches | `http://*/*`, `https://*/*`, top frame only, isolated world |
| Scripts at `document_start` | `extraction/page-text.js`, `extraction/search-query.js`, `assessment/page-content.js`, `assessment/overlay.js`, `assessment/content.js` |
| Scripts at `document_idle` | `extraction/page-text.js`, `extraction/search-query.js`, `content.js` |
| Web-accessible resources | Only `pages/blocked.html`, `pages/blocked.css` and `pages/blocked.js`, because rules redirect to them |

There is no broad `tabs`, `activeTab`, `scripting`, `history`, `cookies`, `webRequest` or `unlimitedStorage` permission, or externally connectable API. `incognito` is `spanning`: one worker for both kinds of windows, see [Incognito windows](desktop.md#incognito-windows). Basic tab IDs/events and window selection do not require broad tab metadata access. The panel is not web-accessible. Chrome 116 supports the direct `sidePanel.open()` and runtime context verification used here.

## Ownership and Queues

`background.js` registers runtime, navigation, tab and permission listeners synchronously. Its asynchronous recognized-message handler returns literal `true` and responds once. Unknown message types are not consumed. The worker is restartable, not a daemon.

`blocking/state.js` serializes blocking reads, writes and reconciliation. `extraction/cache.js` uses a separate serialized queue for extraction settings, captures, lifecycle changes and panel reads. Rejected work does not poison subsequent operations. Synchronous tab/navigation, selection, movement, consent and access barriers invalidate already queued/in-flight reads before awaited operations finish. There is no polling or browser-wide transaction. The port to the desktop application is separate from these queues.

## Blocking and Recovery

`blocking/rules.js` owns exactly IDs `1` YouTube, `2` Instagram, `3` X, `4` TikTok and `5` Facebook. Each priority-1 rule redirects `main_frame` requests using `requestDomains` (domain and subdomains) to `/pages/blocked.html`. Only these exact IDs may be replaced/removed; unrelated dynamic rules, including the desktop rules, remain intact.

The durable Boolean `blockingEnabled` is desired state. Installed canonical rules are actual configured state, classified as on/off/inconsistent with normalized ordering/default priority. Install, startup and popup GET reconcile the two through the same queue; correct rules are not rewritten.

Fresh install defaults OFF. For a legacy installation without a preference, a complete canonical owned rule set migrates ON; no owned rules migrates OFF. Partial/mismatched rules or an invalid preference correct to OFF with a bounded console warning. Migration saves the preference before repairing rules. Valid preferences are preserved, as are unrelated storage keys.

SET first reconciles the baseline, atomically updates owned DNR rules, verifies them, then saves and verifies the Boolean. Success requires both. On post-mutation failure, rollback independently attempts prior canonical rules and prior preference; failure remains an error even if rollback succeeds. A later GET/startup repairs toward the durable choice. Interruption before persistence therefore recovers toward the last saved choice. Popup closure does not cancel queued work.

The popup disables controls during requests, never displays a tentative change as confirmed, performs one recovery query after failure, preserves the error after recovery, and offers Retry when state is unknown. Reopening/focusing queries authority again.

## Desktop Integration

`desktop/connection.js` keeps one Native Messaging port open and reconnects with growing delays. `desktop/enforcement.js` validates the policy, keeps `desktopPolicy: {policy, contactAt}` in session storage and manages two ranges of rules, independently of the manual IDs 1-5: 10000-10999 for the blocklist and 11000-11999 for used-up daily limits. An alarm is created before the first rule. Each change is read back and compared completely; failures are repeated after 1, 5 and 15 seconds and then once a minute, and shown in the popup. Without a connection, rules are kept for a limited time, see [desktop architecture](desktop.md#loss-of-the-connection). Chrome controls when alarms run, so this is not a hard guarantee.

`desktop/activity.js` reports every five seconds, and after a change of tab, window or address, which limited websites are in use. It sends only the identifiers of limits and does nothing while no website has a limit. Incognito windows count like others, and the report does not say which kind it was.

`assessment/worker.js` takes tab, document and address identity from Chrome, refuses other frames, sanitizes the address and creates a digest of the normalized address. Each request says whether the page is in an Incognito window, as Chrome reports it; if that is unknown, it counts as one. The page is read only in the tab in use of a focused normal window, and this is checked again before each answer is passed on. Leaving the tab or page cancels the request in the desktop application. An answer is dropped if the document, address, policy revision or connection changed, also for disputes.

`assessment/content.js` asks for a preflight before it reads anything. An `assess` answer follows the session, task, permission and rule checks of the application, independently of `extractionEnabled`. The page is then read once its title has settled. Text counts only if it is visible, not editable and not part of a form; a page with any password field is not read. After a check, the page is watched: changes are only counted, and it is read again after at least 5 and at most 60 seconds, less often if nothing important changes.

`assessment/overlay.js` shows the notice and the overlay in a closed shadow root. While a scheduled session waits for a task, the overlay offers **Open Eclipse**. Keys typed there do not reach the page. The protocol and the rules are in [desktop architecture](desktop.md).

## Metadata Contract

This contract covers only metadata capture for the side panel. An accepted `payload` has exactly these seven fields; no arbitrary extras, `excerpt` or `wordCount` are accepted. ECL-043 separately permits necessary consented local assessment content; it does not add fields or body-text processing to this lane.

| Field | Type and bound |
| --- | --- |
| `url` | Sanitized valid HTTP(S) string, at most 2,048 UTF-16 units |
| `title` | Normalized string, at most 200 units; empty permitted |
| `metaDescription` | Nonempty normalized string at most 500 units, or null |
| `headings` | At most 15 distinct nonempty normalized strings, each at most 200 units |
| `searchQuery` | Recognized submitted query at most 500 units, or null |
| `searchProvider` | `Google`, `Bing`, `DuckDuckGo`, `Yahoo`, `YouTube`, or null consistent with query |
| `capturedAt` | Valid canonical 24-character ISO UTC timestamp |

Whitespace is collapsed and trimmed. Metadata truncation avoids cutting a surrogate pair. The worker reconstructs a whitelisted object, recomputes URL/search expectations from the verified current raw route and checks field and serialized-byte ceilings.

The helper reads `document.title`, specifically permitted description tags in `document.head`, and eligible H1-H3 descendant text. First nonempty standard `name=description` wins (case-insensitive attribute value); otherwise first usable `property=og:description`; otherwise null. These specific head description attributes are an explicit exception to the exclusion of hidden/non-rendered content. There is no body paragraph, full body `innerText`/`textContent`, JSON-LD, script or network fallback.

Heading discovery prefers all heading-bearing main/role-main regions, then article regions, then eligible body headings, in DOM order. It excludes hidden/inert/aria-hidden/editable/form/frame content, navigation, footer, ancillary UI, dialogs and conservative exact class/id signals. Meaningful headers inside main/article are retained. Visibility includes eligible content below the viewport. Closed details expose only the first direct summary. No body text is read to score roots.

Head inspection, ancestor checks and heading discovery share 10,000 visited nodes. Meta candidates and heading candidates are each capped at 100; depth is capped at 256; each heading reads at most 1,000 source text units before normalization. Exhaustion returns a bounded eligible subset, not unsafe fallback text.

## URLs and Searches

Sanitized URLs retain HTTP(S) origin/path, omit credentials, arbitrary query and fragment, and redact the remainder of obvious credential/reset/token-like paths. Overlong paths fall back to a valid origin rather than a malformed truncation. Raw URLs are transient verification inputs; navigation records store SHA-256 route fingerprints, not raw routes. Fingerprints are equality aids, not anonymization or authority by themselves. Secret-bearing paths can escape the heuristic.

Only exact provider routes recognize submitted searches:

| Provider | Hosts | Path | Parameter |
| --- | --- | --- | --- |
| Google | `google.com`, `www.google.com` | `/search` | `q` |
| Bing | `bing.com`, `www.bing.com` | `/search` | `q` |
| DuckDuckGo | `duckduckgo.com`, `www.duckduckgo.com` | `/` | `q` |
| Yahoo | `search.yahoo.com` | `/search` | `p` |
| YouTube | `youtube.com`, `www.youtube.com`, `m.youtube.com` | `/results` | `search_query` |

URL parsing decodes once. Empty, repeated, oversized (before normalization), malformed/replacement-character queries, credentials, non-default ports, spoof hosts and unsupported routes return both search fields null. Country-domain variants are not implied. Other sites remain eligible for ordinary metadata. There is no typing, omnibox interception, arbitrary form capture or inference from title/text. A YouTube results document must actually load to be captured.

## Consent, Capture and Lifecycle

The popup's extraction control is independent of blocking and desktop `pageReadingConsent`. Missing/invalid `extractionEnabled` defaults OFF; valid explicit choice is retained. Metadata scripts can load while OFF but must obtain a fresh authorized handshake before inspecting metadata or parsing search queries. Metadata OFF does not disable separately consented focus assessment; assessment OFF does not disable metadata. Neither control grants desktop activity-monitoring permission. All collection must follow the relevant lane's current authorization.

The content script uses a 350 ms debounce for initial capture, authorized refresh and persisted `pageshow`. It compares exact bounded metadata excluding timestamp. Same-generation identical captures are suppressed; retries retain their bounded payload/time. New document/route generation is a new capture. It does not retain a body pool, sample text, continuously observe mutations or poll. Same-URL asynchronous/very late metadata is best effort.

The worker derives trusted tab/frame/document identity from Chrome's sender, requires own-extension top-frame active HTTP(S) content, and verifies current `webNavigation.getFrame` identity and raw URL. Capture generation is issued by the worker and checked against the route fingerprint and document. Sender URL origin must remain consistent; stale same-document sender URLs do not override current route authority. Current consent and navigation barriers are checked again around writes. Delayed old captures cannot repopulate an invalidated generation.

Top-frame before-navigation, commit, history/fragment route and error events invalidate old snapshots; subframes are ignored. Supported commits/routes send control-only refresh to the correct document if a receiver exists. Missing receivers are normal, not a reason to inject. Tab removal/replacement clears records. Worker restart validates cached identity before capture reuse; panel reads independently validate without capture initialization.

OFF immediately invalidates pending reads, records session-only stop intent, saves false, sends acknowledged `STOP_EXTRACTION` to reachable current top-frame/known documents, and purges extraction snapshots/navigation records. Cleanup is attempted even if saving fails. Missing receivers are tolerated; reached scripts must acknowledge. No OFF success is returned until required steps complete. `extractionOptOutPending` and in-memory fail-closed state block collection while cleanup is incomplete; later initialization/requests retry. STOP cancels delayed handshakes, debounce and retained metadata. Enabling again is explicit and may require manual page reload; no automatic injection or reload occurs.

## Storage

| Area | Owned data |
| --- | --- |
| `storage.local` | `blockingEnabled`, `extractionEnabled` only; unrelated keys preserved |
| `storage.session` | `pageSnapshot:<tabId>`, `pageNavigation:<tabId>`, temporary `extractionOptOutPending`, desktop-owned `desktopPolicy` |
| Snapshot record | `{tabId, documentId, frameId: 0, generation, data}` |
| Navigation record | `{documentId, generation, pending, routeKey, updatedAt}`; pending records can omit document/route identity |
| Desktop policy record | `{policy, contactAt}` for connection/enforcement recovery; not purged by metadata opt-out |

Session access is restricted to `TRUSTED_CONTEXTS`. Metadata has at most one latest snapshot per retained tab identity, at most 100 navigation records, and a 48 KiB serialized UTF-8 record ceiling; those are not a separate policy-record quota. Metadata eviction uses least-recent `updatedAt` (refreshed on accepted captures), removing navigation and corresponding snapshot together. Chrome quotas/unrelated data can lower practical capacity. Cache failures yield no-data/error, not durable fallback or logged content. DNR rules persist separately from session data and need reconciliation after restart. Desktop persistence and transient assessment data are specified in the [data inventory](../requirements.md#data-governance).

Worker suspension retains session data. Browser restart/extension reload clears it while preserving settings. Legacy body-bearing or malformed snapshots are rejected; capture initialization removes obsolete content while retaining verified navigation bookkeeping when appropriate. Panel reads reject bad records without migrating or purging them. Never copy obsolete body text into descriptions.

## Runtime API

| Message | Authorized caller and response |
| --- | --- |
| `GET_BLOCKING_STATE` | Exact own popup URL, no sender tab; reconciled `{ok:true, blockingEnabled}` |
| `SET_BLOCKING_ENABLED`, Boolean `enabled` | Same popup; verified persisted result, or bounded error with `actualState` |
| `GET_EXTRACTION_STATE` | Popup gets `{ok:true, extractionEnabled}`; eligible content adds transient `sourceUrl` and receives generation only if authorized/enabled |
| `SET_EXTRACTION_ENABLED`, Boolean `enabled` | Exact own popup only; confirmed state or generic bounded error |
| `PAGE_EXTRACTED` | Current authorized content only, with transient `sourceUrl`, issued `generation`, seven-field `payload`; `{ok:true}` only on current acceptance |
| `GET_ACTIVE_TAB_EXTRACTION`, `windowId` | Unique bound packaged panel document and verified runtime SIDE_PANEL context only; current own-window view or `VIEW_UNAVAILABLE` |
| `REFRESH_EXTRACTION`, `STOP_EXTRACTION` | Worker-to-content control only; own runtime identity and absent sender URL or exact worker URL; refresh grants no capture authority, STOP acknowledges cancellation |

No cached data is returned to content scripts, no arbitrary-tab getter or storage-dump endpoint exists, and no external message handler is registered. Errors/logs contain no page metadata, queries or raw URLs.

## Native Panel Read Boundary

The popup resolves its own window before enabling Open Side Panel, then invokes `chrome.sidePanel.open({windowId})` directly in the click's activation stack, before unrelated awaits. There is no toolbar override or auto-open on install/navigation. Native Chrome panel selection is also supported.

Each panel binds to `windows.getCurrent()` in its own context, never last-focused window. Before its first read, a base/unbound panel stops its old listeners and performs one full local `location.replace()` navigation to the packaged path with `?windowId=<own ID>&panelInstance=<UUID>`. The newly loaded document checks this canonical query against its actual own window before requesting metadata. Bootstrap requests no metadata. A query navigation, rather than `history.replaceState()` or a fragment, is necessary because Chrome messaging can retain the script context's initial URL across same-document history changes.

Worker requests still contain exactly `type` and a concrete nonnegative `windowId`. The worker verifies its own extension ID, no sender tab, the canonical packaged scheme/host/path and exact two-field query binding, and exactly one `runtime.getContexts()` SIDE_PANEL context matching the Chrome-attached full sender URL. Arbitrary suffixes, unknown/duplicate fields, ambiguous contexts and other-window claims fail closed. A supplied sender document ID must match. A concrete context window ID must match; only Chrome's documented unassociated value `-1` may use the document's verified binding. Other negative/missing context-window values are not wildcards.

Chrome can omit a non-tab sender's `documentId`, and a native panel context can report window `-1` even though the panel can obtain its containing window. In this compatibility case, own-window binding relies on trusted packaged panel code calling `windows.getCurrent()` and binding its initial document URL; it is not independent worker-side attestation of native window membership. The UUID distinguishes document instances, not a secret defending against compromised extension-origin code. The panel never derives this binding from webpage metadata or blindly trusts an incoming window claim. No new authentication storage, endpoint, port, permission or keep-alive is introduced. Reload and worker restart revalidate the current context; startup/UUID/navigation failures remain empty and bounded.

Reads share the extraction queue but never call capture `prepare()`, initialize/migrate/purge storage, change settings, inject or capture. They select only `tabs.query({active:true, windowId})`, read only that tab's snapshot/navigation plus consent marker, and validate current top frame, document, exact raw-route fingerprint, generation, record size and schema. Consent, selection, frame/route/identity and current-origin `permissions.contains()` access are rechecked after awaits. This permission check includes content-script origins, adds no manifest permission and never requests a grant. Known Chrome Web Store routes and unsupported/restricted/redirected pages are unavailable. Hostname/blocking preference alone does not imply an already-open page was redirected.

Success is `{ok:true, windowId, tabId, status, data}`. Status is `ready`, `disabled`, `loading`, `unavailable`, `no_snapshot` or `no_active_tab`. Only ready has seven-field data; all others have null, with tab ID possibly null. No raw route, internal fingerprint/document/generation or storage dump is disclosed. Error is `{ok:false,error:"VIEW_UNAVAILABLE"}`.

The panel immediately removes old DOM values/time and increments a UI epoch on invalidation. Notifications coalesce for 75 ms before a fresh read; superseded responses, including A-B-A and opt-out races, are discarded. Post-response own-window tab selection is checked again. One bounded coalesced recovery can handle silently changed selection; it is not polling. Relevant own-tab navigation, activation/movement, storage/consent/access changes and resume trigger revalidation; unrelated background-tab/other-window updates do not retarget the panel. Listeners/timers are cleaned up on teardown; persisted hide/resume invalidates work.

Only validated ready data is rendered using `textContent`/constructed nodes, never HTML, Markdown or executable URLs. URL is non-clickable. Missing fields use honest placeholders; capture time is stored ISO UTC, not a live clock. Refresh retries a read only. Every non-ready state clears all prior fields, including time.

## Decision Rationale

The accepted DNR decision and its user-maintained rationale are consolidated here rather than retained as a separate active ADR.

**Context:** The extension must prevent eligible top-level navigation to five explicitly selected websites and show a blocking screen while enabled.

**Decision:** Use MV3 dynamic DNR rules to redirect eligible `main_frame` requests to the extension-owned, web-accessible `pages/blocked.html`. Install/remove only reserved owned IDs in response to the popup toggle.

**Why:** Browser-managed request interception catches normal navigations without continuously running JavaScript or a content script. Redirecting provides a visible explanation rather than only a network error.

**Tradeoffs:** A redirect replaces the destination; it is not an overlay. Navigation, caching and website service-worker paths can behave differently. Host permissions and appropriate `web_accessible_resources` are required. Blocking is voluntary and disableable, not an anti-circumvention security boundary. Installed canonical rules mean configured ON, not guaranteed enforcement under all access/extension configurations. Existing documents are not automatically closed/refreshed; OFF and refreshing the local block page do not restore/retry the original destination. Enter the website URL again.

Metadata-only panel capture deliberately replaces that lane's historical body/random excerpts with compact signals; descriptions remain publisher-controlled, potentially misleading or sensitive, not guaranteed summaries. This does not prohibit separately consented local assessment under ECL-043 or authorize hidden-body reading. Independent opt-in refines broad access without narrowing it to an allowlist. Session-only retention and read-only panel separation minimize data lifetime and avoid turning display into a second collection system.

## Historical Provenance

Git `73f44f0` preserves the six original architecture specifications and `docs/decisions/001-use-dnr-redirects.md` (accepted 2026-11-22), including rationale now consolidated above. Earlier excerpt/sampling fields, limits, standalone developer controls and phase-specific instructions are historical, not alternative supported modes. Source was inspected in its former nested location before canonical consolidation; the supported root is now only `apps/chrome-extension/`. Historical mock evidence includes a 332-test baseline, not a new consolidation result or native Chrome acceptance.

## Official References

- [DNR](https://developer.chrome.com/docs/extensions/reference/api/declarativeNetRequest)
- [Permissions](https://developer.chrome.com/docs/extensions/reference/api/permissions) and [declarations](https://developer.chrome.com/docs/extensions/develop/concepts/declare-permissions)
- [Content scripts](https://developer.chrome.com/docs/extensions/reference/manifest/content-scripts)
- [Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/messaging) and [runtime contexts](https://developer.chrome.com/docs/extensions/reference/api/runtime)
- [Storage](https://developer.chrome.com/docs/extensions/reference/api/storage) and [worker lifecycle](https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle)
- [Web navigation](https://developer.chrome.com/docs/extensions/reference/api/webNavigation), [tabs](https://developer.chrome.com/docs/extensions/reference/api/tabs) and [windows](https://developer.chrome.com/docs/extensions/reference/api/windows)
- [Side panel](https://developer.chrome.com/docs/extensions/reference/api/sidePanel)
