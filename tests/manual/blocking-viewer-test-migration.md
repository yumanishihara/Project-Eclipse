# Blocking And Viewer Test Migration

This ledger records the authorized test-only consolidation. All imports and source reads now target `../../apps/chrome-extension/` from the unit/integration directories. Application source bytes were preserved. Original test versions remain in Git at `73f44f0`; redundant root files were retired after port validation. Original filenames below identify historical inputs, not active suites. Every generated case is listed separately, including parameterized cases. Final combined evidence is in [repository validation](repository-validation.md).

## Mapping Rules

Each listed original case maps to the identically named case in its section's destination unless an explicit replacement is shown. `Retained` means the assertions and synthetic scenarios remain, apart from canonical import paths and whitespace/comment formatting. Renames remove revision terminology only. There are no skipped, weakened, or retired behavioral cases.

The eight input suites contain 189 generated cases. The eight output suites execute 186 cases. The difference is exactly three duplicate-case consolidations: three manifest cases become one (minus two), and two identical rule-shape cases become one (minus one). The pure rule-classification case moves out of the controller integration suite without changing total count.

## Historical Blocking Rules

Source: `tests/milestone1.test.mjs` (4 cases).

| Original Case | Destination And Disposition |
| --- | --- |
| manifest preserves DNR host/resource scope with authorized Phase 3 access | `tests/integration/extension-contract.test.mjs`: `manifest declares only authorized permissions, packaged resources and scoped blocking access`. Consolidated with the other two manifest cases. Explicit assertions preserve MV3, five host patterns, module worker, action/popup, ordered isolated top-frame HTTP(S) scripts, exact WAR resources/matches, and packaged-file existence. The obsolete Chrome 112/no-panel assertions become approved Chrome 116/packaged panel assertions. |
| rules use stable IDs, exact request domains, and main-frame redirects only | `tests/unit/blocking-rules.test.mjs`, same title. Retains exact five rules, priority, stable IDs, redirect target, domain order, resource types, and fresh-object mutation protection. Adds the baseline classifier on/off/partial assertions from the metadata baseline below. |
| enable/disable are repeatable and preserve rules outside owned IDs | `tests/unit/blocking-rules.test.mjs`, same title. Retained: repeated enable/disable, unrelated ID 999, all four API calls and exact owned removal IDs. |
| invalid settings never update rules and DNR failures reject | `tests/unit/blocking-rules.test.mjs`, same title. Retained: every invalid setting, zero invalid calls, both failure paths, and original error identity. |

## Historical Blocking State

Source: `tests/phase2.test.mjs` (21 cases). Destination: `tests/integration/blocking-state.test.mjs` (20 cases), except the classifier case moved to `tests/unit/blocking-rules.test.mjs`.

| Original Case | Disposition |
| --- | --- |
| rule inspection ignores ordering/default priority but detects partial, stale and restricted rules | Same title in `blocking-rules.test.mjs`; pure classifier assertions retained, including unrelated IDs, reversed order, default priority, incomplete rules, wrong redirect and narrowed filter. |
| fresh install saves false, removes owned rules, and retains unrelated keys/rules | Retained. |
| Phase 1 complete rules migrate ON without unnecessary DNR writes | Renamed `complete legacy rules migrate ON without unnecessary DNR writes`; legacy migration and no-redundant-write assertions retained. |
| missing preference and no owned rules migrate OFF | Retained. |
| partial legacy rules and invalid preference correct to OFF | Retained. |
| saved preferences survive initialization and new controller/worker instances | Retained. |
| SET verifies rules before saving, repeated SET/GET avoid redundant writes | Retained. |
| GET repairs drift in both directions without touching unrelated rules | Retained. |
| concurrent operations are serialized and later operations read durable state | Retained. |
| DNR rejection preserves preference and queue retries successfully | Retained. |
| storage failure after mutation rolls rules back and never claims success | Retained. |
| storage that changes before rejection is restored with the previous rules | Retained. |
| post-mutation verification failure restores previous rules | Retained. |
| failed rollback reports actual ON with an error; GET later repairs durable OFF | Retained. |
| unavailable APIs report unknown and initialization can retry | Retained. |
| failed migration storage write does not change legacy rules and can retry | Retained. |
| storage read failure prevents a SET mutation and a later request recovers | Retained. |
| verification detects incorrect rules even when DNR mutation resolves | Retained. |
| unrepairable partial rules report inconsistent, not a false confirmed Boolean | Retained. |
| malformed messages and non-popup senders cannot change rules or storage | Retained. |
| worker registers synchronous listeners, dispatches async once, and ignores unrelated messages | Retained all routing, literal-true asynchronous response, once-only reply, closed-popup safety, extraction-control independence, install/startup queue and final state assertions. Added current five tab-event and two permission-event stubs/assertions, runtime panel-context stub, and session remove stub so the actual promoted worker is tested rather than an obsolete worker shape. Import cache-buster renamed `blocking-state-events`. |

## Blocking Popup

Source: `tests/popup.test.mjs` (16 cases). Destination: `tests/unit/blocking-popup.test.mjs` (16 cases). Each case below retains its title and assertions, including the HTML-seeded DOM mock and all deferred-response ordering.

| Original Case | Disposition |
| --- | --- |
| opening disables the toggle, shows loading, and sends exactly one GET | Retained. |
| GET renders confirmed disabled state | Retained. |
| SET from disabled waits for acknowledgement without optimistic state | Retained. |
| GET renders confirmed enabled state | Retained. |
| SET from enabled waits for acknowledgement without optimistic state | Retained. |
| SET success renders the acknowledged state, not the requested value | Retained. |
| failed SET recovers with one GET and keeps its error visible until a successful user action | Retained. |
| lost SET response can recover the newly committed state without claiming SET success | Retained. |
| failed SET and failed recovery leave unknown state with an actionable Retry and no retry loop | Retained. |
| invalid GET response undefined does not confirm state | Retained. |
| invalid GET response null does not confirm state | Retained. |
| invalid GET response {} does not confirm state | Retained. |
| invalid GET response {"ok":false} does not confirm state | Retained. |
| invalid GET response {"ok":true,"blockingEnabled":"false"} does not confirm state | Retained. |
| focus refresh queries the worker and replaces stale confirmed state | Retained. |
| busy guard ignores duplicate events during initial GET, SET, and recovery GET | Retained. |

## Panel Opening

Source: `tests/panel-open.test.mjs` (15 cases). Destination: `tests/unit/panel-open.test.mjs` (15 cases). Each case retains its title and all assertions; the production popup is read only from the canonical path.

| Original Case | Disposition |
| --- | --- |
| stays disabled until own-window resolution, with no automatic open or other API effects | Retained. |
| click synchronously opens with cached window ID and suppresses pending duplicates | Retained. |
| zero is a valid window ID | Retained. |
| open rejection shows only a generic error and allows retry | Retained. |
| open throw shows only a generic error and allows retry | Retained. |
| invalid window ID -1 leaves button disabled | Retained. |
| invalid window ID 1.5 leaves button disabled | Retained. |
| invalid window ID 42 leaves button disabled | Retained; input is string `"42"`, preserving the original rendered title. |
| invalid window ID null leaves button disabled | Retained. |
| invalid window ID undefined leaves button disabled | Retained. |
| invalid window ID NaN leaves button disabled | Retained. |
| invalid window ID Infinity leaves button disabled | Retained. |
| missing window or failed lookup stays disabled with generic error | Retained. |
| HTML preserves both independent switches, existing scripts and accessible opening controls | Retained. |
| popup resources remain packaged local only, without inline handlers or remote code | Retained. |

## Side Panel UI

Source: `tests/sidepanel.test.mjs` (27 cases). Destination: `tests/unit/sidepanel.test.mjs` (27 cases). Every case retains its title and assertions, including forbidden HTML insertion, event registration ordering, exact 75 ms coalescing, access-revocation races, all malformed response variants, and lifecycle teardown.

| Original Case | Disposition |
| --- | --- |
| packaged semantic UI, local resources, responsive light/dark styles | Retained. |
| initial read renders seven fields as inert text with explicit UTC | Retained. |
| empty but valid metadata uses documented placeholders | Retained. |
| worker consent-first disabled/null-tab response is valid with an active tab | Retained. |
| Refresh and each resume path recover missed enabled-consent notifications | Retained. |
| opt-out during explicit reconciliation invalidates its fresh ready response | Retained. |
| pending opt-out reads stay disabled, and fresh authority recovers a missed marker removal | Retained. |
| a new pending opt-out invalidates an explicit reconciliation response before render | Retained. |
| rapid A-B-A delayed responses cannot restore old A or B | Retained. |
| top-frame navigation and same-document routes immediately clear all metadata | Retained. |
| two windows stay isolated; background updates, irrelevant properties and subframes ignored | Retained. |
| two simultaneous panel instances retain distinct owning windows | Retained. |
| consent listeners apply even while initial owning-window lookup is pending | Retained. |
| session snapshot/navigation values are notifications only and bursts coalesce | Retained. |
| origin revocation clears immediately, rejects pending response, and new grant re-reads authority | Retained. |
| origin changes clear ready metadata, coalesce globally, and ignore non-origin permission changes | Retained. |
| opt-out invalidates in-flight read and remains disabled until explicit new consent | Retained. |
| pending opt-out alone blocks late ready; consent while pending waits for clearance | Retained. |
| post-response active query rejects silent tab changes and epoch changes during await | Retained. |
| unstable silent selections have only one bounded recovery, not polling | Retained. |
| non-ready states remove every field and captured time | Retained. |
| malformed/error responses fail closed without exposing error details | Retained. |
| missing/invalid window identity and query failures clear without requests | Retained. |
| active-tab removal/replacement/attachment/detachment resolve own window again | Retained. |
| visibility and BFCache suspend/resume safely without listener accumulation | Retained. |
| BFCache resume rejects a pre-suspension late response and verifies a fresh read | Retained. |
| final pagehide or own window removal tears down listeners, timers and late work | Retained. |

## Panel Read Boundary

Source: `tests/panel-read.test.mjs` (75 cases). Destination: `tests/integration/panel-read.test.mjs` (75 cases). All read-only, exact-key, seven-field, identity, route-hash, access and race assertions remain. Synthetic `/p4/robotics` is an existing fixture route, not a historical implementation import. The old safe conventions for untyped null/array rejection and frame-API unavailable results remain unchanged.

| Original Case | Disposition |
| --- | --- |
| first panel read in a new worker returns only the seven V3 fields without writes or global scans | Renamed `first panel read in a new worker returns only the seven metadata fields without writes or global scans`; same assertions. |
| valid session snapshot survives controller suspension and reopening without capture | Retained. |
| a valid still-open document cannot disclose cached metadata after website access is withheld | Retained. |
| website access is rechecked after cache/frame awaits without adding permissions or reading page values | Retained. |
| permission event invalidates an in-flight read even if access is removed then restored | Retained. |
| only movement of the selected tab invalidates its pending view | Retained. |
| permission-check errors fail closed with no private error details | Retained. |
| localhost grants are queried by scheme/hostname without invalid match-pattern ports | Retained. |
| browser-restricted store cannot use even a synthetic matching cached record: https://chromewebstore.google.com/detail/synthetic | Retained. |
| browser-restricted store cannot use even a synthetic matching cached record: https://chrome.google.com/webstore/detail/synthetic | Retained. |
| same URL in distinct tabs/documents stays independently associated with the active tab | Retained. |
| recognized search read validates against raw route but returns sanitized URL | Retained. |
| own-window active query never substitutes another window's active tab | Retained. |
| valid empty V3 metadata remains a ready snapshot | Renamed `valid empty metadata remains a ready snapshot`; same assertions. |
| blocking preference alone does not hide metadata from an already loaded eligible page | Retained. |
| panel read does not disclose pending navigation | Retained. |
| panel read does not disclose missing snapshot | Retained. |
| panel read does not disclose missing navigation | Retained. |
| panel read does not disclose snapshot tab mismatch | Retained. |
| panel read does not disclose snapshot document mismatch | Retained. |
| panel read does not disclose navigation document mismatch | Retained. |
| panel read does not disclose snapshot generation mismatch | Retained. |
| panel read does not disclose iframe snapshot | Retained. |
| panel read does not disclose legacy excerpt | Retained. |
| panel read does not disclose missing V3 description | Renamed `panel read does not disclose missing metadata description`; same assertions. |
| panel read does not disclose extra payload field | Retained. |
| panel read does not disclose oversized field | Retained. |
| panel read does not disclose oversized record | Retained. |
| panel read does not disclose new document at same URL | Retained. |
| panel read does not disclose query changed with same sanitized URL | Retained. |
| panel read does not disclose fragment changed with same sanitized URL | Retained. |
| panel read is disabled for extraction preference false without initializing settings | Retained. |
| panel read is disabled for extraction preference undefined without initializing settings | Retained. |
| panel read is disabled for extraction preference "true" without initializing settings | Retained. |
| pending opt-out blocks reads without doing cleanup in the read path | Retained. |
| no active tab has an honest null-tab view | Retained. |
| restricted page has no cached metadata: chrome://extensions/ | Retained. |
| restricted page has no cached metadata: chrome-extension://eclipse/pages/blocked.html | Retained. |
| restricted page has no cached metadata: https://chromewebstore.google.com/detail/synthetic | Retained. |
| denied or unverified document never uses tab URL/title as fallback | Retained. |
| generation changed during snapshot await | Retained. |
| active tab changed during snapshot await | Retained. |
| tab moved out of owning window | Retained. |
| route changed during snapshot await | Retained. |
| consent changed during snapshot await | Retained. |
| navigation invalidates an in-flight queued read synchronously | Retained. |
| tab removal invalidates a read before queued cleanup | Retained. |
| own-window invalidation token rejects an in-flight old selection | Retained. |
| popup opt-out invalidates in-flight read synchronously and then clears snapshots | Retained. |
| panel reader refuses foreign extension | Retained. |
| panel reader refuses webpage | Retained. |
| panel reader refuses unexpected extension path | Retained. |
| panel reader refuses panel URL suffix | Retained. |
| panel reader refuses content script | Retained. |
| panel reader refuses missing document | Retained. |
| panel reader refuses inactive document | Retained. |
| panel reader refuses malformed request null | Retained. |
| panel reader refuses malformed request [] | Retained. |
| panel reader refuses malformed request {"type":"GET_ACTIVE_TAB_EXTRACTION"} | Retained. |
| panel reader refuses malformed request {"type":"GET_ACTIVE_TAB_EXTRACTION","windowId":-1} | Retained. |
| panel reader refuses malformed request {"type":"GET_ACTIVE_TAB_EXTRACTION","windowId":42.5} | Retained. |
| panel reader refuses malformed request {"type":"GET_ACTIVE_TAB_EXTRACTION","windowId":"42"} | Retained. |
| panel reader refuses malformed request {"type":"GET_ACTIVE_TAB_EXTRACTION","windowId":42,"tabId":1} | Retained. |
| panel reader refuses malformed request {"type":"GET_ACTIVE_TAB_EXTRACTION","windowId":42,"payload":{}} | Retained. |
| runtime context verification refuses different window | Retained. |
| runtime context verification refuses different document | Retained. |
| runtime context verification refuses different URL | Retained. |
| runtime context verification refuses not side panel | Retained. |
| missing runtime context is refused | Retained. |
| runtime context verification is mandatory, not an optional authorization fallback | Retained. |
| frame API denial returns unavailable without exposing failure details | Retained. |
| API failure in localGet returns a generic bounded error without internal details | Retained. |
| API failure in sessionGet returns a generic bounded error without internal details | Retained. |
| API failure in query returns a generic bounded error without internal details | Retained. |
| API failure in contexts returns a generic bounded error without internal details | Retained. |

## Metadata Baseline

Source: `tests/v3-baseline.test.mjs` (28 cases). Destination: `tests/unit/metadata-contract.test.mjs` (26 cases), except manifest and DNR cases split below. These are the original actual metadata-helper and validator assertions, not an invented replacement baseline. Each title loses only its `V3 ` prefix unless explicitly split.

| Original Case | Destination Case Or Disposition |
| --- | --- |
| V3 head metadata prefers first usable standard description over earlier OG metadata | `head metadata prefers first usable standard description over earlier OG metadata`; retained. |
| V3 uses first usable OG description only when standard metadata is absent or blank | `uses first usable OG description only when standard metadata is absent or blank`; retained. |
| V3 missing metadata never reads body prose or falls back to copyright text | `missing metadata never reads body prose or falls back to copyright text`; retained. |
| V3 metadata bounds use UTF-16 units without splitting surrogate pairs | `metadata bounds use UTF-16 units without splitting surrogate pairs`; retained. |
| V3 heading caps deduplicate after truncation and retain main-region DOM order | `heading caps deduplicate after truncation and retain main-region DOM order`; retained. |
| V3 head candidate work is bounded and never scans body meta tags | `head candidate work is bounded and never scans body meta tags`; retained. |
| V3 empty metadata remains empty rather than invented prose | `empty metadata remains empty rather than invented prose`; retained. |
| V3 validator accepts exactly seven bounded fields including empty optional metadata | `validator accepts exactly seven bounded fields including empty optional metadata`; retained, including fresh-object validation. |
| V3 validator rejects legacy excerpt and wordCount | `validator rejects legacy excerpt and wordCount`; retained. |
| V3 validator rejects missing metaDescription | `validator rejects missing metaDescription`; retained. |
| V3 validator rejects extra identity field | `validator rejects extra identity field`; retained. |
| V3 validator rejects oversized title | `validator rejects oversized title`; retained. |
| V3 validator rejects oversized description | `validator rejects oversized description`; retained. |
| V3 validator rejects empty description string | `validator rejects empty description string`; retained. |
| V3 validator rejects too many headings | `validator rejects too many headings`; retained. |
| V3 validator rejects oversized heading | `validator rejects oversized heading`; retained. |
| V3 validator rejects duplicate headings | `validator rejects duplicate headings`; retained. |
| V3 validator rejects raw URL | `validator rejects raw URL`; retained. |
| V3 validator rejects invalid timestamp | `validator rejects invalid timestamp`; retained. |
| V3 validator rejects spoofed search | `validator rejects spoofed search`; retained. |
| V3 preserves recognized submitted Google search | `preserves recognized submitted Google search`; retained. |
| V3 preserves recognized submitted Bing search | `preserves recognized submitted Bing search`; retained. |
| V3 preserves recognized submitted DuckDuckGo search | `preserves recognized submitted DuckDuckGo search`; retained. |
| V3 preserves recognized submitted Yahoo search | `preserves recognized submitted Yahoo search`; retained. |
| V3 preserves recognized submitted YouTube search | `preserves recognized submitted YouTube search`; retained. |
| V3 rejects arbitrary q parameters and provider-spoof hosts | `rejects arbitrary q parameters and provider-spoof hosts`; retained. |
| V3 root retains popup, two independent switches and only Phase4 permission/version changes | Consolidated into `tests/integration/extension-contract.test.mjs`: `manifest declares only authorized permissions, packaged resources and scoped blocking access`. Retains MV3, popup, panel path, minimum Chrome requirement, exact permissions, two switches, both control scripts, broad top-frame matches, five scoped host permissions and no panel WAR exposure. Exact approved Chrome 116 is asserted rather than only a lower bound. |
| V3 DNR helper preserves all five stable IDs/domains and main-frame redirects | Consolidated into `tests/unit/blocking-rules.test.mjs`: `rules use stable IDs, exact request domains, and main-frame redirects only`. All rule-shape assertions already match the pure-rules test exactly; classifier on/off/inconsistent assertions are transferred into that case, not deleted. |

## Extension Contract

Source: `tests/phase4-integration.test.mjs` (3 cases). Destination: `tests/integration/extension-contract.test.mjs` (3 cases).

| Original Case | Destination And Disposition |
| --- | --- |
| Phase 4 manifest changes only authorized permission/version/path and keeps popup, scripts, DNR hosts and WAR | Renamed `manifest declares only authorized permissions, packaged resources and scoped blocking access`. Historical root-to-root manifest and six-file content comparisons are removed because the historical root is retired; comparing canonical files to themselves would be vacuous. Replaced with exact approved version 0.4.0/minimum116, ordered four permissions, five host patterns, full background/action/content_scripts/WAR objects, panel path, two independent switches, control-script references, no panel WAR and existence checks for all declared and relevant packaged files. Behavioral preservation is tested by blocking-rules, blocking-state, blocking-popup, metadata-contract, panel-open, sidepanel and panel-read rather than circular byte comparisons. Parent independently verifies byte-identical app promotion. |
| V3 worker dispatches panel reads once, preserves popup controls, and registers lifecycle listeners synchronously | Renamed `worker dispatches panel reads once, preserves popup controls, and registers lifecycle listeners synchronously`; all original event, panel/popup authorization, once-only dispatch, unknown/null ignore and unchanged-setting assertions retained. Import cache-buster renamed `extension-contract`. |
| manual synthetic panel fixture compiles without running it or starting server | Same title and assertions; relative fixture URL changes to `../fixtures/sidepanel.html` because the test moved into integration. No fixture execution or server start. |

## Executed Validation

Executed against the promoted canonical app:

```text
node --test tests/unit/blocking-rules.test.mjs tests/unit/blocking-popup.test.mjs tests/unit/panel-open.test.mjs tests/unit/sidepanel.test.mjs tests/unit/metadata-contract.test.mjs tests/integration/blocking-state.test.mjs tests/integration/panel-read.test.mjs tests/integration/extension-contract.test.mjs
```

Actual first run: 186 passed, 0 failed, 0 skipped, 0 cancelled, 0 todo; duration 417.1754 ms. Per-file counts: blocking-rules 4, blocking-popup 16, panel-open 15, sidepanel 27, metadata-contract 26, blocking-state 20, panel-read 75, extension-contract 3. No production defect was observed. Node reported `MODULE_TYPELESS_PACKAGE_JSON` warnings for application ES modules; package configuration is parent-owned and was not changed by this task.

These are Node unit/VM/mock/API-contract checks, not actual Chrome acceptance. Native opening, real DNR redirects, Chrome permission behavior, worker suspension, accessibility, responsive appearance and real multi-window behavior still require the official manual browser procedure. This ledger does not claim that procedure was executed.
