# Project Eclipse — Phase 3 V2: Randomized Substantive Content Extraction

Status: targeted revision of Phase 3, 2026-11-24 (V2)  
Prerequisite: Phases 1, 2 and 3 V1 have been implemented and reported working by the project owner; the excerpt is reported to be unrelated to the page content. The actual implementation and failure have not been independently inspected.  
Authority: this is the consolidated Phase 3 V2 specification. It supersedes V1 on content selection, excerpt sampling and associated tests only; preserve all other requirements and working behavior. Keep the original V1 document for historical context. Actual repository code is authoritative for existing paths and interfaces; inspect it before editing. Only the targeted Phase 3 V2 revision is authorized.

## 0. Revision objective and boundaries

The existing extraction pipeline works, but the owner reports low-relevance excerpts. First reproduce/diagnose the problem with synthetic public test pages: determine whether the wrong root is selected, UI text dominates, the text is captured before content is ready, or an old snapshot is being viewed. Do not assume that randomness alone fixes relevance. Improve the eligible text pool, then sample one contiguous random window of up to 1,000 words from it. Sample once per meaningful capture, not per read or retry. Do not rewrite working features. No new permissions, dependencies, frameworks, external requests, UI switches or message fields are required. Preserve the Phase 3 payload and cache contracts, independent extraction consent, all eligible HTTP(S) coverage, search-query recognition, existing word/character bounds, DNR and navigation behavior. Do not implement Phase 4. If the live implementation differs from this specification, explain the difference and make the smallest compatible change; do not silently redesign it.

## 1. Scope and objectives

Implement a local, user-controlled data collection pipeline for the user's own Chrome browsing. The pipeline collects one current-page snapshot for each eligible tab, sends it to the extension service worker and makes it available for later Phase 4 side-panel integration.

- Cover all accessible ordinary HTTP/HTTPS top-level pages, without a domain allowlist. Actual access depends on Chrome's site-access controls and restrictions.
- Extract current URL (sanitized as specified below), title, h1–h3 headings, and one random contiguous excerpt of up to 1,000 words from filtered substantive visible webpage text. Prefer meaningful article/main content and fall back to the filtered body.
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
  E --> R[Normalize and sample a contiguous random window]
  R --> F[Assemble and cap payload]
  Q --> F
  F -->|PAGE_EXTRACTED| W
  W --> S[Session storage: latest snapshot per tab]
  N[Navigation and tab lifecycle] --> W
  S -. Future Phase 4 .-> V[Side panel]
```

Responsibilities:
- Content script: requests permission/state before inspecting DOM, observes normal navigation/refresh requests, extracts local data, sends bounded JSON, handles unavailable pages gracefully. No DNR control or direct storage of browsing data.
- Extractor: DOM-oriented filtering and content-root selection are deterministic and testable; random window selection accepts an injectable random function for deterministic tests. Does not mutate the host page or read user input values.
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
    phase-3-v2-randomized-extraction.md # this revision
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

## 6. Content extraction algorithm (V2)

### 6.1 Eligibility and diagnosis

On document_idle or an existing authorized refresh, verify the current eligible top-frame document and obtain authorized extraction state from the worker before inspecting any content or search URL. When disabled, stop. Preserve existing freshness and DNR checks. Diagnose the reported issue with controlled fixtures before changing code; verify that the observed excerpt is from the current document, not an old cache entry. Use synthetic sentinel text only in tests and diagnostic output. Do not log actual browsing content. If asynchronous rendering is the cause, use an existing refresh mechanism or at most one bounded delayed retry for an empty/clearly insufficient capture, rechecking consent and navigation. Do not add continuous monitoring.

### 6.2 Choose a meaningful content root

- Evaluate visible `main`, `[role=main]` and `article` candidates, not simply the first matching element. Prefer a substantial article within main on article pages, or a meaningful main region for documentation, search results and multi-item pages. If several articles are siblings, do not blindly choose the first small teaser; prefer the main region when it represents the page's primary content. Use the filtered body only when no semantic root is adequate.
- Determine adequacy using eligible text, not raw HTML length or unfiltered textContent. Consider substantive paragraph text, headings, text volume and link density as soft signals. A candidate with only controls, a few navigation labels or an empty placeholder must not win over a meaningful main/body region. No fixed minimum word count that discards legitimately short pages. High link density is not an automatic exclusion (e.g. search results). Keep the heuristic simple and site-agnostic. Document scoring/thresholds and rationale.
- Avoid repeated full DOM traversals; deduplicate overlapping candidate roots, and share a bounded traversal budget across selection and extraction. When falling back to body, retain the same exclusions. Preserve primary content in documentation/code tutorials, tables and search result snippets; do not categorically exclude all links, lists, divs or code elements.

### 6.3 Filter and normalize the candidate pool

Traverse eligible rendered text nodes under the chosen root, in DOM order. Include rendered text below the viewport, not just the on-screen portion. Exclude subtrees of script/style/noscript/template, nav/footer, form/input/textarea/select/button, password fields, contenteditable, hidden or aria-hidden elements and obvious UI chrome. Exclude obvious ancillary regions such as complementary sidebars, banners, menus, dialogs, cookie notices, ads and recommendation widgets using semantic elements/roles and conservative well-defined class/id signals; do not exclude a whole legitimate article just because its class contains a vague substring such as 'ad'. Check ancestor visibility and computed display/visibility where practical. Preserve meaningful article headers. Never read user input values, hidden attributes, page storage, cookies, network responses or keystrokes. No embedded frames or closed shadow roots. Do not mutate the DOM.

Join eligible text in logical reading order, preserving separation between paragraphs/blocks and avoiding duplicated parent/child content. Normalize whitespace and tokenize using the existing whitespace-delimited word convention. Extract distinct h1–h3 under the same visibility and privacy rules, using existing heading caps (30 headings, 250 characters each; title max 512 characters). Keep title/headings independent of the sampled excerpt; do not prepend them to the 1,000-word window or use them as a substitute for the body. Avoid aggressive deduplication of legitimately repeated prose.

Build the eligible candidate pool before applying the 1,000-word excerpt limit. Do not truncate the pool to the first 1,000 words. Bound work, including root evaluation, to a documented budget (for example 10,000 visited text nodes, 250,000 characters of eligible normalized source text and a cooperative time budget). Apply bounds without splitting a final token where practical. Do not create multiple large copies of the DOM or export the candidate pool. Sampling is uniform over the eligible words actually scanned, not guaranteed uniform across an arbitrarily large, virtualized or partially loaded webpage. Document when a budget prevents full coverage; any debug indication must contain counts/status only, not captured content. Return a valid empty excerpt if no eligible text remains; do not fill it with excluded text.

### 6.4 Random contiguous window

Let N be the number of eligible whitespace-delimited words in the bounded normalized pool and L = 1,000. If N = 0, return empty. If N <= L, use all eligible words in their original order (subject to the existing character cap). If N > L, select a uniform integer start index s from [0, N - L] inclusive and take words s through s + L - 1. This means uniform starting positions, not uniform inclusion probability for each individual word. Do not pick isolated random words or reorder them. Do not make multiple non-contiguous snippets. Random windows may begin or end mid-sentence; this is acceptable for V2. A new capture may coincidentally choose the same start as before.

Illustrative pure helper (adapt to actual module conventions):

```javascript
function sampleExcerpt(words, random = Math.random) {
  const limit = 1000;
  const maxStart = Math.max(0, words.length - limit);
  const start = maxStart > 0 ? Math.floor(random() * (maxStart + 1)) : 0;
  const selected = words.slice(start, start + limit);
  // Preserve Phase 3 V1's 12,000-character bound at a whole-word boundary.
  const kept = [];
  let length = 0;
  for (const word of selected) {
    const nextLength = length + (kept.length ? 1 : 0) + word.length;
    if (nextLength > 12000) break;
    kept.push(word);
    length = nextLength;
  }
  return { excerpt: kept.join(' '), wordCount: kept.length };
}
```

The helper expects normalized nonempty string tokens and a random function returning a value in [0, 1). An exceptionally long first token can yield an empty excerpt under the character cap; document this edge case rather than violating bounds or searching for sensitive alternate text. The final excerpt is at most 1,000 words and 12,000 characters; compute wordCount from the actual final excerpt. Whitespace tokenization is approximate for languages without spaces. No new dependencies or language-model analysis.

### 6.5 Capture stability and integration

- Choose the window once for a new authorized page capture. A full reload, a new committed navigation or a supported meaningful SPA route change can select a fresh window. On duplicate notifications for the same document/route and identical eligible content, reuse the same chosen window or suppress the duplicate. Cache only necessary transient selection bookkeeping in the content script (e.g. a local in-memory fingerprint of the normalized pool and existing capture identity); do not add full text to storage. Do not use a URL-only seed that prevents a new reload from sampling afresh.
- Do not resample when the service worker restarts, a message is retried, the popup opens, or a cached snapshot is read. A message retry must reuse the same bounded payload. Existing navigation generation/identity must remain authoritative. Do not add a timer to periodically collect different excerpts or accumulate them into a history.
- Sanitize URL as in V1: keep HTTP(S) origin and path, omit credentials, fragment and arbitrary query parameters, bound to 2,048 characters, redact obvious sensitive paths. Retain recognized submitted searches separately. Worker can use raw URL transiently for identity, never as history or logs.
- Assemble the existing PAGE_EXTRACTED payload (same fields and semantics). Only excerpt contents and corresponding wordCount change. Preserve query recognition, title, headings, capturedAt, message validation, tab/document identity, opt-out and session storage. Only the selected excerpt may be sent; never send the full candidate pool or sampling diagnostics containing content. No new manifest permissions, message types or persistent fields are necessary.

### 6.6 Limitations

A random window is not a relevance classifier or a representative summary. It can miss a page's key passage; semantic roots and UI filtering are heuristic. A page with mostly unrelated visible recommendations or no accessible DOM text may yield an imperfect or empty excerpt. Dynamic content, canvas, video transcripts not rendered in the DOM, shadow DOM and browser access limitations remain. Broad access still risks collecting sensitive visible text; retain all consent and local-only safeguards. Do not bypass these restrictions to improve coverage.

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

## 10. Implementation sequence (targeted V2)

A. Inspect AGENTS.md, V1 architecture, existing Phase 3 content extraction helpers, capture/dedup logic, cache and tests. Confirm Phase 3 is present and establish baseline tests for Phases 1–3. Reproduce the irrelevant excerpt on synthetic fixtures; report the observed cause or explicitly state if it is not reproducible. Do not claim a verified diagnosis without evidence.

B. Improve root selection and filtering in the existing content extraction helper (e.g. extraction/page-text.js). Build the bounded normalized candidate pool. Add a small pure window-selection helper in the same module or existing convention. Use injected RNG in tests. Preserve the existing message schema and limits.

C. Adapt capture stability/deduplication only as necessary in content.js. Verify old navigation, consent, search and session-cache behavior. Do not refactor the worker unless an existing integration defect requires a small documented fix; do not alter DNR or permissions.

D. Add focused synthetic fixture tests and a V2 manual checklist; rerun existing approved checks. Update README only as needed to describe random sampling and its limitations. Report actual test outcomes, files changed, diagnostics, known limitations and any discrepancy from V1. Stop after V2; no Phase 4.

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
| T07 | Page with >1,000 words | Random contiguous window from the filtered pool; final excerpt capped; wordCount matches; other limits respected. |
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

### V2-specific acceptance tests (in addition to the V1 regression suite)

| ID | Scenario | Expected |
| --- | --- | --- |
| V2-01 | Synthetic article with 5,000 unique numbered words and sidebar/nav sentinel text | Pool includes substantive article words in order, not ancillary sentinel text. |
| V2-02 | Same 5,000-word article; inject random = 0 | First 1,000 words selected (subject to character cap). |
| V2-03 | Same fixture; inject random = 0.5 | Starts at zero-based index 2,000 and selects 1,000 consecutive words. |
| V2-04 | Same fixture; inject random = 0.999999 | Last valid start index 4,000; includes final word. |
| V2-05 | 999, 1,000 and 1,001 short words | All words for first two; either valid start (0 or 1) for 1,001. |
| V2-06 | Empty or all-excluded page | Empty excerpt, wordCount 0; no exception or UI-text substitution. |
| V2-07 | Tiny first article, substantial main or later article | Meaningful primary content wins; small teaser does not dominate. |
| V2-08 | No semantic root; body with actual paragraphs and a menu/sidebar | Filtered body fallback contains meaningful content, not known UI sentinels. |
| V2-09 | Search results with linked titles and snippets; documentation with lists/code | Useful primary text survives filtering, and existing search fields remain accurate. |
| V2-10 | Hidden/editable/form/iframe sentinel values and nested duplicate containers | Exclusions preserved; no parent/child duplication. |
| V2-11 | Long words, over 12,000 characters, very large DOM/pool | Final excerpt respects both caps, wordCount accurate; traversal bounded; no partial trailing word. |
| V2-12 | Duplicate event or same payload retry | No resampling, repeated writes or history accumulation. |
| V2-13 | Reload or supported new SPA route | Fresh eligible capture; old snapshot rejected; new sampling allowed even if it coincidentally selects same window. |
| V2-14 | Blocking toggled, extraction opt-out, tab switch, worker restart | Existing independence, consent, tab identity, cleanup and cache behavior preserved. |
| V2-15 | Inspect manifest, network calls and storage using synthetic data | No new permissions or dependencies; only bounded selected excerpt stored in session; no external transmission or full pool. |
| V2-16 | Two distinct page topics and quick navigation between them | Current tab's excerpt relates to its current synthetic topic; not a stale record from other page/tab. |

Use uniquely numbered short tokens (e.g. w0001 to w5000) so the 12,000-character cap does not interfere with boundary tests. Test exact injected RNG cases, not flaky assertions that two Math.random calls must differ. Use a synthetic fixture served via an approved local HTTP server or existing test tooling; do not introduce file:// permissions. Manually test public Wikipedia, a documentation page and a short page; do not use sensitive pages. For a real long public article, reload several times and check excerpts are plausible contiguous article content, not menus; repeat values are not automatically failures.

Automated tests where feasible: root selection and exclusion fixtures, pure sampling boundary cases, pure query parsing, URL sanitation, text limit/normalization, validation, cache invalidation and existing Phase 1/2 checks. Use current tooling or built-in Node test runner if already available/approved; do not install dependencies without approval. DOM and actual DNR behaviors require real Chrome testing; report manual tests separately. For debugging use service worker DevTools at chrome://extensions and inspect synthetic records, e.g. `await chrome.storage.session.get(null)` in the extension service worker console. Do not dump actual private snapshots in Kilo output. Reload the unpacked extension, then reload existing test tabs. A DevTools connection can affect worker suspension, so close it for lifecycle tests.

## 12. Official references and completion requirements

- Manifest content scripts: https://developer.chrome.com/docs/extensions/reference/manifest/content-scripts
- Messaging: https://developer.chrome.com/docs/extensions/develop/concepts/messaging
- Storage: https://developer.chrome.com/docs/extensions/reference/api/storage
- Navigation: https://developer.chrome.com/docs/extensions/reference/api/webNavigation
- Service worker lifecycle: https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle
- Tabs: https://developer.chrome.com/docs/extensions/reference/api/tabs

Completion report: actual files changed, architectural decisions and tradeoffs, exact manifest permission changes, sample synthetic payload, tests run/passed/failed/not run, exact Chrome manual test steps, known limitations, and confirmation that Phase 1/2 functionality was preserved. No claims of testing unsupported by actual execution. No new dependencies, destructive operations, commits/pushes, work outside the repository, or Phase 4 work without explicit approval. Include the observed root cause or inability to reproduce it, the root-selection heuristic, and the actual sampling and traversal limits. No manifest permission changes are expected; if a change seems necessary, stop and explain before making it.
