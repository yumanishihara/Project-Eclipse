# Project Eclipse — Phase 3: Webpage and Search-Query Extraction

Status: implementation specification, 2026-11-23  
Prerequisite: Phase 1 (DNR blocking) and Phase 2 (persistent blocking control) completed and tested.  
Authority: supplements `docs/architecture/chrome-extension-prototype.md` and `docs/architecture/phase-2-blocking-control.md`. Phase 3 only is authorized. Preserve prior working behavior. Actual repository code is authoritative for existing file paths and interfaces; inspect it before editing.

## 1. Scope and objectives

Implement a local, user-controlled data collection pipeline for the user's own Chrome browsing. The pipeline collects one current-page snapshot for each eligible tab, sends it to the extension service worker and makes it available for later Phase 4 side-panel integration.

- Cover all accessible ordinary HTTP/HTTPS top-level pages, without a domain allowlist. Actual access depends on Chrome's site-access controls and restrictions.
- Extract current URL (sanitized as specified below), title, h1–h3 headings, and up to 1,000 words of relevant visible webpage text. Prefer article/main content and fall back to the body.
- Recognize submitted search queries using explicitly supported search-result URL patterns. Do not capture typing or arbitrary form submissions.
- Associate snapshots with trusted tab/document identity; prevent stale or cross-tab data.
- Keep the latest snapshot per tab in `chrome.storage.session`; never retain durable browsing history.
- Keep blocking independent from extraction. Preserve Phase 1 rules and Phase 2 popup toggle, state and reconciliation.
- Add a separate clearly labeled extraction opt-in/toggle to the existing popup. Extraction defaults OFF until the user explicitly opts in. Turning extraction off stops future collection and clears cached extracts. Once enabled, coverage is all eligible HTTP(S) sites. This is a deliberate privacy refinement to the original broad-coverage design; do not replace it with a site allowlist.
- Full document navigation is required; bounded support for URL-changing SPA navigation is included. Same-URL changes to dynamic content are best effort, not continuous surveillance.

Out of scope: Phase 4 side panel, AI/LLMs, desktop integration/native messaging, network interception, persistent search history, keyboard input, cookies, credentials, arbitrary iframe inspection, screenshots, incognito enhancements, Chrome Web Store release, blocking-rule redesign, and anti-circumvention. No external endpoint, analytics, remote logging or transmission of page data. No new dependencies or build system.

## 2. Architecture

```mermaid
flowchart TD
  P[Existing popup: independent blocking and extraction controls] --> W[Existing service worker]
  W --> D[Existing Phase 1/2 DNR controller]
  W --> L[Local storage: settings only]
  U[Eligible HTTP/HTTPS top-frame document] --> C[Content script]
  C --> E[Visible text extractor]
  C --> Q[Submitted search URL parser]
  E --> F[Normalize, filter, cap]
  Q --> F
  F -->|PAGE_EXTRACTED| W
  W --> S[Session storage: latest snapshot per tab]
  N[Navigation and tab lifecycle] --> W
  S -. Future Phase 4 .-> V[Side panel]
```

Responsibilities:
- Content script: requests permission/state before inspecting DOM, observes normal navigation/refresh requests, extracts local data, sends bounded JSON, handles unavailable pages gracefully. No DNR control or direct storage of browsing data.
- Extractor: DOM-oriented logic, deterministic and testable; does not mutate the host page or read user input values.
- Search parser: pure URL parsing with strict host/path/parameter recognition, returns null for unrecognized routes. No history API, omnibox interception or input listeners.
- Service worker: authorized message routing, lifecycle checks, independent extraction state, cache management, request validation and serialization of mutations. Reuse existing blocking coordinator without breaking it.
- Popup: keep existing blocking UI; add independent extraction consent/status control and clear explanation of broad local access. No page content display yet.
- Chrome DNR: existing rules enforce navigation independent of the content script.

## 3. Repository layout

Illustrative only; adapt to existing paths and existing script/module conventions. Do not move working Phase 1/2 files just to match this diagram.

```text
project-eclipse/
  AGENTS.md
  README.md
  docs/architecture/
    chrome-extension-prototype.md
    phase-2-blocking-control.md
    phase-3-content-extraction.md
  apps/chrome-extension/
    manifest.json                 # modified
    background.js                 # extend existing worker/router
    content.js                    # new entry point
    extraction/
      page-text.js                # DOM extraction helpers
      search-query.js             # pure URL parsing helpers
      cache.js                    # worker-only session storage/lifecycle helpers
    blocking/                     # preserve working Phase 1/2 implementation
    popup/                        # add separate extraction control
    pages/                        # preserve existing block page
  tests/
    phase-3-manual.md
    ...                           # focused fixtures/tests in existing convention
```

Declared content scripts are classic scripts unless an appropriate supported loading mechanism is deliberately chosen. Do not add top-level ES module imports to a classic manifest-declared content script. Either keep helpers together, or declare helper scripts before the entry point and use a single isolated namespace. If the existing worker uses modules, follow its current convention. Avoid polluting page globals or adding web-accessible resources solely to load extraction code.

## 4. Manifest and permissions

Merge with the existing Manifest V3 manifest; do not replace it. Preserve all existing DNR, popup and storage configuration. Declare:

```json
"content_scripts": [
  {
    "matches": ["http://*/*", "https://*/*"],
    "js": ["extraction/page-text.js", "extraction/search-query.js", "content.js"],
    "run_at": "document_idle",
    "all_frames": false,
    "world": "ISOLATED"
  }
]
```

Adapt paths to actual files. Content scripts must not enter iframes, `file://`, browser internal pages, or extension pages. Browser-restricted pages and access denied by Chrome are expected unsupported cases. Explain the broad site-access warning in README/popup. Test on a clean Chrome profile or synthetic pages where practical; avoid inspecting real private data during development.

Keep existing `storage` and DNR permissions. Add `webNavigation` for authoritative top-level document/navigation identity, invalidation and URL-changing SPA events; this is the only new API permission authorized by this document unless an existing API permission is already present. Keep DNR host permissions for blocked domains; broad declared content-script matches provide the intended injection coverage without a redundant broad `host_permissions` field merely by habit. Do not add `history`, `cookies`, `webRequest`, `scripting`, `unlimitedStorage`, `sidePanel`, `tabs` or incognito access just for this phase. `tabs.onRemoved` and `tabs.sendMessage` do not themselves require the broad `tabs` permission. If a chosen implementation needs another permission, explain and seek approval instead of silently broadening. Check current minimum Chrome compatibility for `storage.session`, document IDs, and targeted messages.

## 5. User control and data handling

Use `chrome.storage.local` for `extractionEnabled` (boolean) and existing non-sensitive Phase 2 settings only. Existing users without the new key are initially OFF; never reset `blockingEnabled`. Display the two switches independently:

- Website blocking: existing semantics unchanged.
- Page extraction: OFF by default; before enabling, disclose that it reads visible content and recognized searches across permitted sites, including potentially sensitive sites, and holds only temporary local snapshots. Make disabling as easy as enabling.

When OFF, the declared script may still be loaded by Chrome, but must not inspect content, parse queries or send snapshots. Use an authorized worker handshake before capture and recheck before accepting snapshots. Send a control-only notification to existing content scripts if needed; alternatively use reload to begin capture, with the limitation clearly displayed. On OFF, serialize state change and cache clearing, reject late snapshots, and return confirmed state. If clearing fails, report it, keep collection disabled, and retry clearing on next worker activation. No captured data in `storage.local`, `storage.sync`, logs, telemetry, source files, test artifacts, error messages, or external services. Do not expose session storage to content scripts. Never send extracted text to Kilo or its model provider for debugging; use synthetic examples. No permanent history; one current snapshot per tab, subject to cache limits.

All-site access is inherently sensitive: filter known unsafe elements and URLs, but do not claim complete secret detection or privacy filtering. Visible page body may still contain personal data. Treat all extracted data as untrusted text. Future AI processing is separate, requires explicit review, and must not treat webpage text as instructions.

## 6. Content extraction algorithm

1. On `document_idle`, check that this is an eligible top-frame document. Request current authorized extraction state from worker; stop if disabled or unavailable.
2. Get current location and title; choose a useful content root: `main`, `[role=main]`, `article`, otherwise `document.body`. Prefer a meaningful nonempty article/main root over a tiny empty container.
3. Traverse eligible visible text nodes (not raw full-page HTML); exclude subtrees of script/style/noscript/template, nav/footer, form/input/textarea/select/button, password fields, editable/contenteditable elements, hidden or aria-hidden elements and obvious UI chrome. Check ancestor visibility and computed display/visibility where practical. Never read input values, hidden data attributes, page storage, cookies, network responses or keystrokes. Do not traverse embedded frames or closed shadow roots. Include rendered text below viewport where eligible; visible means rendered, not just in current viewport.
4. Extract distinct h1–h3 text under the same eligibility rules. Normalize whitespace and skip empty/duplicate heading strings. Apply a maximum of 30 headings, each 250 characters; title max 512 characters. Do not read hidden headings separately via unrestricted textContent.
5. Normalize and join eligible body text; cap at 1,000 whitespace-delimited words and 12,000 characters, preferably at a token boundary. Set wordCount from the final excerpt. Send valid empty text for empty pages. Explain this approximate word count is not a perfect multilingual tokenizer. Bound traversal work (e.g. 10,000 visited text nodes and a time/character budget); no aggressive continual rescans.
6. Sanitize displayed/stored URL: keep HTTP(S) origin and path; omit username/password, fragment and arbitrary query parameters. Retain a recognized submitted search query separately; strip other query parameters by default to reduce token exposure. Bound URL to 2,048 characters. If a path itself looks sensitive (e.g. obvious token/password/reset route), redact that portion or omit it; no claim of exhaustive detection. The worker may use current raw URL transiently for identity validation, not store it as history or log it. Use synthetic examples to test this behavior.
7. Build the payload, ensure it still refers to current navigation, then send a single bounded snapshot message. If the same URL/document/content snapshot has already been sent, deduplicate. A small, bounded retry after extension initialization may be used; no infinite retry loops or keep-alive timers.

## 7. Submitted search query recognition

Use the URL API and `searchParams.get()` (already decoded; do not double-decode). Check the parsed protocol, actual hostname and supported route together. Use exact known hostname aliases, never substring checks such as hostname.includes('google.com'). Reject spoof hosts like `google.com.example.org` and unrelated pages with a `q` parameter. Return null for empty, malformed, unsupported, or oversized queries. Normalize whitespace; cap to 500 characters; do not record unsubmitted input. Store the provider and query separately, not arbitrary search-like URL parameters.

| Provider | Example accepted host | Results path | Parameter |
| --- | --- | --- | --- |
| Google | google.com, www.google.com | /search | q |
| Bing | bing.com, www.bing.com | /search | q |
| DuckDuckGo | duckduckgo.com, www.duckduckgo.com | / | q |
| Yahoo | search.yahoo.com | /search | p |
| YouTube | youtube.com, www.youtube.com, m.youtube.com | /results | search_query |

These are an initial supported set, not guaranteed coverage for every country domain or provider variant. Add more host/path combinations only with a documented test. YouTube is extractable only when the relevant page actually loads (e.g. blocking OFF). All other sites still get ordinary page extraction, regardless of whether search detection is supported. Never monitor Chrome address-bar keystrokes, site search inputs, generic form submissions, or arbitrary `q` parameters. Do not infer queries from titles or page text.

## 8. Message contracts

Preserve `GET_BLOCKING_STATE` and `SET_BLOCKING_ENABLED` with their existing semantics. Add `GET_EXTRACTION_STATE` for own popup/content-script handshake, and `SET_EXTRACTION_ENABLED` for the trusted extension popup only. Respond `{ "ok": true, "extractionEnabled": true/false }` after confirmed state mutation, or a bounded generic error. No data in error strings. Do not expose privileged commands to webpage contexts. Ensure listeners do not compete to respond to the same message.

Example (synthetic):

```json
{
  "type": "PAGE_EXTRACTED",
  "payload": {
    "url": "https://www.google.com/search",
    "title": "robotics - Google Search",
    "headings": ["Search results"],
    "excerpt": "Example search result text for testing.",
    "wordCount": 6,
    "searchQuery": "robotics",
    "searchProvider": "Google",
    "capturedAt": "2026-11-23T20:00:00.000Z"
  }
}
```

Search fields are null when no supported query is present. Optional transient raw source URL may accompany message only for navigation validation and must not be cached or logged. Worker derives `tabId`, `documentId`, and `frameId` from Chrome message sender; never trust payload identity. Verify sender belongs to this extension, is from top frame of an eligible active document, and matches current committed document and URL (including current SPA route). Check current enabled state, message shape, types, bounds and word count; reject malformed, obsolete or unauthorized messages. Use `webNavigation.getFrame` to compare current document/URL; reject if not verifiable. If the sender's raw URL is outdated for same-document navigation, require current frame route plus current capture generation; do not substitute a stale document's data. Use Chrome sender information and navigation state as authority. Return `{ "ok": true }` only after accepting the current snapshot; otherwise generic rejection. Do not expose cached data back to content scripts. `GET_ACTIVE_TAB_EXTRACTION` and panel update events are Phase 4; use worker-private storage and inspect synthetic data in DevTools for this phase.

## 9. Navigation, caching and worker lifecycle

- Use `webNavigation.onBeforeNavigate` to invalidate pending top-level snapshot when feasible, `onCommitted` to establish current top-level document identity and clear obsolete snapshot, and `onHistoryStateUpdated`/`onReferenceFragmentUpdated` to invalidate route changes and optionally trigger a new extraction via `tabs.sendMessage` to the correct top-frame document. Ignore subframes. If message receiver does not exist (e.g. restricted page), handle gracefully without repeated injection. A bounded debounce for SPA updates (e.g. 300–500ms) is sufficient. Handle normal back/forward restoration and reload; a content-script `pageshow` on persisted restore may request a fresh snapshot. Do not implement continuous blanket MutationObserver rescanning. Document limitations on same-URL dynamic updates and timing of asynchronous content.
- Track a navigation/capture generation per tab (or an equivalent freshness strategy). Serialize updates, invalidations and opt-out so a late message cannot repopulate a cleared record. Validate authoritative current frame/document/URL and generation immediately before storing; serialize against lifecycle events. Do not show stale data while new document/route is pending. On top-level navigation error, clear stale record; on tab removal/replacement clear its record and metadata. A blocked page or unsupported destination has no extraction. On worker restart validate stored identity against current frame before accepting/reusing; register listeners synchronously at top level. A new document at an identical URL is distinct via document ID. Prefer a simple bounded queue over parallel read/modify/write on one large storage object.
- Use `chrome.storage.session` with keys such as `pageSnapshot:<tabId>`; include trusted tab/document ID and a sanitized snapshot. Keep only latest current snapshot per tab, with bounded record size and a reasonable overall cap (e.g. 100 snapshots; evict least-recently captured when necessary). Do not store a historical list. Session storage remains private to trusted extension contexts. Use a per-record size budget (e.g. 48 KiB serialized) in addition to field caps. A cache quota/write failure is a recoverable no-data/error state, not a crash. On opt-out purge all extraction snapshots and metadata while preserving unrelated Phase 2 state. Chrome restart/reload clears session data; users must reload a page if fresh injection is needed. Chrome worker suspension alone must not lose current snapshots.
- Phase 1 DNR redirects replace the target document. Do not fetch blocked sites or attempt to extract their original content. Blocking ON affects future eligible main-frame requests, not necessarily pages already loaded when it is turned on. Preserve Phase 2 behavior; do not add automatic tab closing or reloading. Existing loaded pages are governed by their actual loaded document; explain this limitation. On redirect/navigation, clear old content promptly and ensure no stale snapshot of the original document is used.

## 10. Implementation sequence

A. Inspect repository, current manifest, message router, state storage, DNR rules and tests. Confirm Phase 2 code is present. Run existing approved checks. Explain plan and permission change.

B. Implement independent extraction state/consent and cache lifecycle; preserve blocking state/rules. Add declared content scripts and implement the extraction helpers with bounded data, no dependencies.

C. Implement search query parser; unit-test synthetic URL strings, including spoof hosts and unrelated query parameters. Implement worker message validation, tab/document freshness, session cache, cleanup and bounded SPA refresh. Do not add Phase 4 UI.

D. Run approved syntax/tests, add a manual checklist and README instructions. Test using synthetic/local/public non-sensitive pages only. Report actual outcomes versus tests not performed; do not claim to have tested Chrome unless performed. Stop after Phase 3.

## 11. Acceptance tests

Use synthetic fixtures or public non-sensitive test pages; use a separate Chrome test profile if possible. No real sensitive browsing data in logs or test outputs.

| ID | Scenario | Expected |
| --- | --- | --- |
| T01 | Existing Phase 2 install/update | Blocking state and DNR rule IDs unchanged; five domains still redirect when enabled. |
| T02 | Fresh installation or upgrade with no extraction setting | Extraction off; clear disclosure and separate control. |
| T03 | Turn extraction on | All eligible HTTP(S) sites available, subject to browser site access; no allowlist. |
| T04 | Blocking off/on while extraction stays on | Ordinary sites continue extracting; blocking state remains independent. |
| T05 | Extraction off while blocking stays on | Blocking unchanged; no new snapshots; cached extracts cleared. |
| T06 | Public article with title and h1–h3 | Correct normalized title, headings, body excerpt. |
| T07 | Page with >1,000 words | Excerpt capped; wordCount matches; other limits respected. |
| T08 | Empty/minimal document | Valid empty excerpt, no exception. |
| T09 | Synthetic hidden/form/editable/password fields | Sentinel values not present in payload, including headings. |
| T10 | Synthetic iframe | No extraction from iframe. |
| T11 | Google/Bing/DuckDuckGo/Yahoo sample URLs | Correct decoded query and provider. |
| T12 | YouTube /results when blocking off | Query extracted if actual results page loads; blocking on redirects on next eligible navigation. |
| T13 | Unrelated host with q, spoof hostname, wrong path, empty query | searchQuery and provider null. |
| T14 | URL with unrelated token/query/fragment | Nonsearch parameters/fragment not cached. |
| T15 | Two separate tabs | Distinct snapshots, no cross-tab data. |
| T16 | Navigate same tab to another page or same URL via reload | Old snapshot invalidated; new document ID/current data only. |
| T17 | Navigate to blocked/Chrome internal page or close tab | Old snapshot removed, no unsupported-page extract. |
| T18 | Simulate delayed old message / rapid navigation | Stale snapshot rejected, cannot overwrite new. |
| T19 | URL-changing SPA and back/forward | Invalidate old snapshot; bounded refresh when content script available. |
| T20 | Suspend worker, reopen DevTools later | Latest valid session snapshot retained; no reliance on persistent globals. |
| T21 | Reload extension/restart browser | Session data cleared; settings persist; fresh capture only when enabled and page loaded. |
| T22 | Malformed/oversized/unauthorized message | Safely rejected, no sensitive logs or worker crash. |
| T23 | Opt-out racing with a capture | No accepted data after confirmed opt-out; cache cleared. |
| T24 | Denied site access or unavailable receiver | No error loop; unavailable/no snapshot. |
| T25 | Repeated identical content | No uncontrolled repeated messages or writes. |
| T26 | Verify no external calls/durable content storage | No content/query network transmission; local/sync storage contains settings only. |

Automated tests where feasible: pure query parsing, URL sanitation, text limit/normalization, validation, cache invalidation and existing Phase 1/2 checks. Use current tooling or built-in Node test runner if already available/approved; do not install dependencies without approval. DOM and actual DNR behaviors require real Chrome testing; report manual tests separately. For debugging use service worker DevTools at chrome://extensions and inspect synthetic records, e.g. `await chrome.storage.session.get(null)` in the extension service worker console. Do not dump actual private snapshots in Kilo output. Reload the unpacked extension, then reload existing test tabs. A DevTools connection can affect worker suspension, so close it for lifecycle tests.

## 12. Official references and completion requirements

- Manifest content scripts: https://developer.chrome.com/docs/extensions/reference/manifest/content-scripts
- Messaging: https://developer.chrome.com/docs/extensions/develop/concepts/messaging
- Storage: https://developer.chrome.com/docs/extensions/reference/api/storage
- Navigation: https://developer.chrome.com/docs/extensions/reference/api/webNavigation
- Service worker lifecycle: https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle
- Tabs: https://developer.chrome.com/docs/extensions/reference/api/tabs

Completion report: actual files changed, architectural decisions and tradeoffs, exact manifest permission changes, sample synthetic payload, tests run/passed/failed/not run, exact Chrome manual test steps, known limitations, and confirmation that Phase 1/2 functionality was preserved. No claims of testing unsupported by actual execution. No new dependencies, destructive operations, commits/pushes, work outside the repository, or Phase 4 work without explicit approval.
