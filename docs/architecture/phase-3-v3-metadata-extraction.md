# Project Eclipse — Phase 3 V3: Lightweight Metadata Extraction

**Status:** Implementation specification, 2026-11-24  
**Prerequisites:** Phases 1 and 2 working; Phase 3 V1 and V2 implemented and tested by the project owner. V2 random excerpts reportedly include unrelated boilerplate such as copyright policies. The repository's actual source code has not been inspected by the author of this specification.  
**Authority:** This targeted revision supersedes the excerpt, word-count, body-text extraction, metadata limits, payload validation, and associated test requirements of Phase 3 V1/V2. All other requirements remain in effect. Retain the earlier documents as design history. Inspect the live repository before editing. Only Phase 3 V3 is authorized.

## 1. Objective and scope

Eclipse will ultimately classify whether a webpage is relevant to the user's current task. Its current prototype should collect compact, useful signals rather than arbitrary body text. V2's randomized contiguous excerpt does not reliably distinguish primary content from boilerplate. Remove default body-text sampling entirely rather than increase its length or add more filtering complexity.

Required fields: sanitized URL, title, meta description, relevant visible H1–H3 headings, recognized submitted search query and provider, capture timestamp. Keep one latest temporary snapshot per eligible tab. Maintain broad HTTP(S) coverage with explicit user consent, independent blocking and extraction switches, and existing navigation/freshness safeguards.

Not authorized: main-content introduction or other body paragraph extraction, full-page text, randomized excerpts, wordCount, on-demand deep extraction, Mozilla Readability, LLM calls, classification, Phase 4 side panel, desktop integration, new dependencies, new permissions, permanent browsing history, remote logging or telemetry. The earlier idea of an introduction/deeper extraction is deferred until classification quality can be measured.

## 2. Architecture and responsibilities

```mermaid
flowchart TD
  U[Eligible top-frame HTTP or HTTPS page] --> C[Existing content script: consent and capture lifecycle]
  C --> M[Metadata extractor: title, description, headings]
  C --> Q[Existing URL sanitizer and submitted search parser]
  M --> F[Normalize, bound, assemble metadata payload]
  Q --> F
  F -->|PAGE_EXTRACTED| W[Existing service worker: validate and authorize]
  W --> S[Session storage: latest snapshot per tab]
  P[Existing popup: separate extraction and blocking switches] --> W
  W --> L[Local storage: settings only]
  W --> D[Existing DNR controller]
  N[Navigation and tab lifecycle] --> W
  S -. Future Phase 4 .-> V[Side panel]
```

- Content script: retain the existing opt-in handshake, document/route freshness, capture triggers, debounce and retry limits. Extract metadata only after authorization. No body-text collection or random sampling.
- Metadata helper: pure normalization/limit functions plus bounded DOM-based description and heading extraction. No mutation of the page, page-global access or external requests.
- Search parser and URL sanitizer: retain Phase 3 behavior and supported providers. No new search capture methods.
- Worker: update existing message validator and session cache to the new contract; preserve trusted identity, lifecycle, consent checks, and DNR routing.
- Popup: preserve both existing controls; update extraction disclosure to describe metadata and submitted searches instead of excerpts.
- DNR engine: unchanged. Redirects continue to operate independently of extraction.

## 3. Repository organization

Illustrative paths only; follow the existing codebase's conventions and avoid unnecessary renames.

```text
project-eclipse/
  AGENTS.md
  README.md
  docs/architecture/
    chrome-extension-prototype.md
    phase-2-blocking-control.md
    phase-3-content-extraction.md
    phase-3-v2-randomized-extraction.md
    phase-3-v3-metadata-extraction.md        # this revision
  apps/chrome-extension/
    manifest.json                          # no permission changes expected
    background.js                          # update validation/migration as needed
    content.js                             # integrate metadata capture
    extraction/
      page-text.js                         # replace internals or rename to metadata.js if useful
      search-query.js                      # retain
      cache.js                             # update schema/cleanup as needed
    popup/                                 # disclosure only, as needed
    blocking/                              # preserve
    pages/                                 # preserve
  tests/
    phase-3-v3-manual.md
    ...                                    # focused fixtures/tests, existing conventions
```

Keep manifest-declared classic content-script loading order and isolated-world behavior. If a helper is renamed, update its script declaration and tests; do not introduce module imports unsupported by the current loading mechanism. Remove obsolete sampler helpers and tests where no longer used, rather than leaving an active legacy extraction path. Preserve unrelated code and test coverage.

## 4. Permissions, consent and eligible pages

No new permissions or host access are authorized. Preserve existing MV3 permissions, DNR host permissions, webNavigation, storage, and content-script matches `http://*/*` and `https://*/*` with top frame only. Do not introduce tabs, history, cookies, webRequest, scripting, unlimitedStorage, sidePanel or incognito enhancements merely for V3. Preserve Chrome site-access restrictions. No test-site allowlist. Ordinary HTTP(S) pages are eligible only when access is allowed and extraction explicitly enabled.

- Extraction defaults OFF when its setting is absent; preserve a user's existing explicit preference and blocking setting on upgrade. Do not turn extraction on automatically. Explain in the popup that titles, descriptions, headings and recognized searches on accessible sites can include sensitive information and are held locally for the current session.
- When extraction is OFF, do not inspect page metadata or parse search queries for collection. Worker must reject late captures and clear cached snapshots on opt-out, with existing failure/retry handling.
- Blocking and extraction remain independent. Existing DNR rules for YouTube, Instagram, X, TikTok and Facebook must not change. When blocking redirects a navigation, no source-page metadata should be fetched or retained. If an already-loaded page remains open after blocking is enabled, retain existing Phase 2 semantics; DNR affects future eligible requests. Do not add auto-reload/close logic.
- No extraction on browser-internal pages, extension pages, iframes, or other restricted/unsupported documents. No bypassing Chrome or site restrictions.

## 5. Metadata extraction algorithm

### 5.1 Eligibility and normalization

Use the existing authorization handshake and top-level document/route freshness strategy before inspecting metadata. Normalize strings by trimming and collapsing whitespace, preserving original language and case. Apply limits in JavaScript UTF-16 code units (string.length), avoiding a split surrogate pair at the boundary. Use bounded traversal and do not build a full text pool, clone the DOM or read document.body.innerText/textContent. Missing information must remain empty or null as defined below; never substitute arbitrary page prose. Treat every extracted field as untrusted text.

### 5.2 URL and title

- Reuse V1/V2 URL sanitation: HTTP(S) origin and path only, omit credentials, arbitrary query parameters and fragment; redact obvious sensitive path components or omit path when needed. Keep recognized search terms separately. Maximum URL length 2,048 characters. Preserve valid URL/origin when applying length caps; never create a malformed truncated URL. Raw URL may be used transiently only for navigation verification, never retained/logged.
- Use document.title, normalize, cap at 200 characters (V3 replaces the old 512 cap). Empty string if absent. Do not derive a title from the page body.

### 5.3 Meta description (new field)

Use publisher-provided metadata, not arbitrary paragraph text.

1. Inspect `<meta name="description" content="...">` in document.head. Select the first nonempty normalized candidate in document order, with case-insensitive matching of the name attribute.
2. If no usable standard description exists, try `<meta property="og:description" content="...">` in document.head using the same rules. This is a deliberate lightweight fallback; document it.
3. If neither exists, return null. Do not use body text, copyright notices, a paragraph excerpt, generated summaries, or a network fetch as fallback.
4. Cap the chosen value to 500 characters. Inspect a bounded number of candidates (e.g. 100 meta elements); do not retain raw markup or other attributes. Only read the specific allowed content attribute. Do not inspect arbitrary hidden fields, JSON-LD blobs, tokens, scripts, or form fields.

Meta descriptions are authored by websites and may be stale, generic, promotional or misleading. They are signals, not authoritative summaries. No promise of semantic accuracy.

### 5.4 Relevant headings

- Select visible native H1–H3 elements, preserving DOM order. Prefer headings inside a meaningful visible main/role=main/article region; if no suitable heading-bearing region exists, use eligible headings from the body. Do not select roots by reading large bodies of text. Reuse appropriate V2 exclusion/visibility helpers, but remove body sampling. On multiple substantive sibling articles/results, prefer the containing main region rather than the first teaser. If uncertain, return fewer headings rather than add unrelated UI labels.
- Exclude nav, footer, aside/complementary, menu, dialogs, cookie banners, ads, recommendations, form controls, editable regions, hidden/aria-hidden subtrees, and iframe content. Preserve meaningful article headers. Use conservative semantic selectors and existing well-defined class/id signals, not vague substring matching. Check ancestor visibility and computed display/visibility where practical. Include eligible headings below the viewport.
- For each heading, read only eligible descendant text (no hidden or editable descendants). Normalize, skip empty strings, deduplicate identical normalized strings preserving first occurrence, cap at 200 characters each. Cap the final array to 15 unique headings. Deduplicate after truncation as well. Avoid nested duplicate text.
- Keep bounded work: e.g. visit at most 10,000 DOM elements/text nodes cumulatively for heading/root discovery and extraction, with cooperative time budget if the existing code has one. Do not use a full body-text traversal as a scoring step. Document actual chosen limits. On budget exhaustion return the eligible subset or empty array, no unsafe fallback.

### 5.5 Capture stability

Reuse existing authorized capture triggers (document_idle, supported route changes and bounded retries), navigation generations and message retry behavior. Replace V2 sampling/fingerprint logic with deterministic metadata comparison; identical normalized metadata for the same current document/route should not trigger repeated writes solely because the capture timestamp changed. A new committed document/route is a new capture even if metadata matches. Preserve bounded refresh for late-rendered metadata/SPA route changes; no continuous polling or whole-page monitoring. No random selection. Record the capture timestamp for the accepted current snapshot.

## 6. Submitted search-query recognition (unchanged)

Keep existing strict hostname and route checks, URL API decoding, 500-character cap, whitespace normalization and null behavior. Do not capture typing, arbitrary form submissions, or unknown `q` parameters. Reject spoofed domains. Existing provider rules:

| Provider | Supported hostname examples | Path | Parameter |
| --- | --- | --- | --- |
| Google | google.com, www.google.com | /search | q |
| Bing | bing.com, www.bing.com | /search | q |
| DuckDuckGo | duckduckgo.com, www.duckduckgo.com | / | q |
| Yahoo | search.yahoo.com | /search | p |
| YouTube | youtube.com, www.youtube.com, m.youtube.com | /results | search_query |

When no supported nonempty query is recognized, both query and provider are null. Preserve the existing treatment of oversized queries (reject or bound as documented by the V2 implementation; never store more than 500 characters). No provider expansion in this revision. YouTube search is extractable only if its results document actually loads.

## 7. V3 payload and message contract

Retain the existing `PAGE_EXTRACTED` message type and control message contracts (`GET_EXTRACTION_STATE`, `SET_EXTRACTION_ENABLED`, `GET_BLOCKING_STATE`, `SET_BLOCKING_ENABLED`). Update producer, receiver, validator, cache and relevant fixtures together. Example using synthetic data:

```json
{
  "type": "PAGE_EXTRACTED",
  "payload": {
    "url": "https://www.google.com/search",
    "title": "robotics - Google Search",
    "metaDescription": null,
    "headings": ["Search results"],
    "searchQuery": "robotics",
    "searchProvider": "Google",
    "capturedAt": "2026-11-24T20:00:00.000Z"
  }
}
```

| Field | Type | Required bound / semantics |
| --- | --- | --- |
| url | string | Sanitized HTTP(S) URL, max 2,048 chars; reject invalid URL |
| title | string | Max 200 chars; empty if missing |
| metaDescription | string or null | Max 500 chars; null if unavailable |
| headings | string array | Up to 15, max 200 chars each; empty array allowed |
| searchQuery | string or null | Max 500 chars; only recognized submitted query |
| searchProvider | string or null | Existing supported provider enum; consistent with query |
| capturedAt | string | Valid capture timestamp in existing ISO format |

Remove `excerpt` and `wordCount` entirely, not empty placeholders. The worker must not persist arbitrary additional fields from the message; construct a new validated object from the permitted fields. Retain any existing transient route-validation fields strictly for their original purpose, never in the snapshot. Prefer explicit schema validation and a generic rejection for legacy/oversized/malformed payloads. Do not trust tabId, documentId, frameId, navigation generation, URL or privilege claims supplied by a webpage. Derive trusted identity from Chrome sender and existing worker-side verification; use generation only with the existing authorized capture protocol. Validate current opt-in, sender extension, top frame, current active document/route and trusted navigation state before accepting. Return existing bounded success/failure responses; no captured strings in logs or errors.

## 8. Storage, upgrade and privacy

- Keep chrome.storage.local for existing settings only; no page content there or in storage.sync. Use chrome.storage.session with existing latest-per-tab keys such as pageSnapshot:<tabId>, including trusted document identity. Maintain existing overall count/eviction limit and 48 KiB record ceiling (or stricter existing limit). Do not increase storage quota or retention. Metadata should be much smaller in typical cases; do not claim exact storage use without measurement.
- On extension update/reload, Chrome normally clears session storage. Nevertheless, defensively ensure legacy records containing excerpt/wordCount or missing required V3 fields cannot be reused. Invalidate only obsolete extraction snapshots, not unrelated settings or valid navigation bookkeeping. If a legacy message arrives from an old script, reject safely; a fresh page reload should capture V3 metadata. Do not copy old body text into description or any other field. Report reload requirement if applicable.
- Preserve worker lifecycle validation, stale-message rejection, opt-out serialization, navigation/tab removal invalidation and existing recovery on cache failure. A new document at the same URL must not inherit an old snapshot. Worker suspension alone should not erase a valid current snapshot. Browser restart/reload clears ephemeral data, settings persist.
- Never read passwords, form values, editable text, hidden inputs, cookies, page storage, keystrokes, arbitrary frame content or network responses. The explicitly permitted head description tags are the only new non-rendered content source. No full-page text, hidden body text or random excerpt even transiently for root scoring. No external transmission, analytics, remote debugging, or real browsing data in Kilo prompts or test fixtures. Use synthetic data only for diagnostics. Metadata can still reveal personal information; no claim of exhaustive redaction. Future display must use textContent or equivalent safe rendering; treat metadata as untrusted, including instruction-like strings.

## 9. Implementation sequence

1. Inspect AGENTS.md, original prototype spec, Phase 2, Phase 3 V1 and V2, actual source, tests and manifest. Confirm Phase 3 V2 baseline exists. Identify all consumers of excerpt/wordCount and all active sampling/traversal code. Summarize implementation plan and any discrepancy from historical documents.
2. Implement metadata extraction and normalize/cap functions in existing helper(s). Retain useful visibility/exclusion logic for headings; remove unused body root scoring, body text collection, random sampler and sampling state. Add focused synthetic tests.
3. Update content-script orchestration, deduplication, PAGE_EXTRACTED producer/validator, cache schema and legacy cleanup. Preserve navigation safety and consent. Update popup wording and README to reflect metadata-only extraction. No UI redesign.
4. Update affected tests (replace V1/V2 excerpt assertions with metadata assertions); retain unaffected regression cases. Run approved checks and document browser manual tests. Stop after V3.

## 10. Acceptance tests

Use synthetic pages/URLs for sensitive sentinels; no real private page content in debug output. Use current testing conventions and approved tools; no dependency installation. If browser tests cannot be executed, explicitly mark them not run and provide instructions.

| ID | Scenario | Expected result |
| --- | --- | --- |
| V3-01 | Standard description, OG description, title and visible H1–H3 | Standard description wins; bounded metadata; no excerpt or wordCount |
| V3-02 | Missing/blank standard description; usable OG description | OG fallback |
| V3-03 | Neither description available; long body and copyright footer | metaDescription null; no body text fallback |
| V3-04 | Multiple description tags, whitespace, mixed-case attribute names | First nonempty standard candidate selected deterministically |
| V3-05 | Oversized title, description, heading, URL/query | Field caps observed; valid URL; Unicode boundary safe |
| V3-06 | More than 15 distinct headings plus duplicates | At most 15 eligible distinct headings in DOM order |
| V3-07 | Article/main with visible substantive headings and menu/footer/sidebar headings | Primary headings retained; ancillary sentinel text absent |
| V3-08 | No semantic root; short page with valid body headings | Eligible headings returned; no body paragraphs |
| V3-09 | Hidden/editable/form/iframe descendant sentinel text | Sentinel absent, including inside headings; no frame extraction |
| V3-10 | Empty/minimal page; no title or headings | Empty title/heading array and null description; no exception |
| V3-11 | 50,000-word body with no useful metadata | No body text collected; bounded work; no excerpt field |
| V3-12 | Repeated identical capture, message retry, or worker wake-up | Deterministic metadata; no unnecessary write or random sampling |
| V3-13 | Navigate or reload same URL; SPA route change; delayed stale message | Current document/route only; stale data cannot overwrite new |
| V3-14 | Two tabs, then close one or navigate to unsupported page | Distinct snapshots; obsolete record cleared |
| V3-15 | Google/Bing/DuckDuckGo/Yahoo/YouTube supported URLs and spoofed/unknown routes | Original query behavior preserved; no arbitrary q capture |
| V3-16 | Extraction opt-out while capture is in flight | No accepted snapshot after confirmed disable; cached extraction cleared |
| V3-17 | Blocking ON/OFF, extraction ON/OFF independently | Both toggles retain existing behavior; all five DNR domains regress correctly |
| V3-18 | Old V2 payload/record with excerpt; malformed V3 message | Rejected or purged; no legacy body text stored; settings unchanged |
| V3-19 | Worker suspension, extension reload/browser restart | Session cache survives suspension but not reload/restart; settings persist |
| V3-20 | Inspect manifest, cache, logs and network on synthetic page | No new permissions/dependencies; no external content transmission, no durable history, no legacy fields |
| V3-21 | Denied site access or blocked navigation | No unauthorized capture; old record cleared; no retry loop |
| V3-22 | Publisher meta description is misleading or missing | Return bounded supplied metadata or null; no invented summary |

Run the applicable V1/V2 consent, cache, URL sanitation, message validation, worker lifecycle and blocking regression tests too. Retire V2 random-window boundary tests because that feature is intentionally removed, not because tests are inconvenient.

## 11. Manual verification in Chrome

- Load/reload unpacked extension from the V3 worktree directory (`chrome://extensions`). Reload public test tabs to ensure fresh scripts. Enable extraction explicitly if disabled.
- Open a public Wikipedia article, Chrome developer documentation, a public search result and a synthetic page with no description. Inspect the service worker DevTools console using `await chrome.storage.session.get(null)` only while working with non-sensitive test tabs. Confirm current record contains the V3 fields, no excerpt/wordCount, and sensible relevant headings. A missing meta description is valid; not every site publishes one.
- Compare standard/OG fallback with synthetic fixtures, verify limits, switch between tabs, navigate rapidly, toggle extraction off and on, and test each existing blocked domain. Close DevTools before testing worker suspension (inspection can affect lifetime).
- Optionally compare approximate JSON serialized bytes for synthetic V2 vs V3 snapshots; report the method and do not claim this equals Chrome's internal memory accounting. Classification accuracy is not evaluated in this phase because no classifier exists yet.

## 12. Completion requirements and future direction

Report files changed, payload example (synthetic), actual metadata/heading limits and selection rules, removed code, manifest changes (none expected), migration behavior, tests passed/failed/not run, manual steps and known limitations. Do not claim actual Chrome tests if only syntax or unit tests ran. No commits/pushes, unapproved commands, dependencies, destructive actions or work outside the repository without approval.

Phase 4 will consume this compact metadata via the side panel. Later, after an AI classifier exists, evaluate metadata-only classification against metadata plus targeted content on a labeled dataset. If needed, propose an explicitly authorized on-demand deeper extraction stage (possibly using Mozilla Readability for article pages). Do not implement that now. The objective is to test whether minimal signals are sufficient, not guarantee that metadata alone classifies every webpage accurately.

### Official references (existing API contracts)

- https://developer.chrome.com/docs/extensions/reference/manifest/content-scripts
- https://developer.chrome.com/docs/extensions/develop/concepts/messaging
- https://developer.chrome.com/docs/extensions/reference/api/storage
- https://developer.chrome.com/docs/extensions/reference/api/webNavigation
- https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle

