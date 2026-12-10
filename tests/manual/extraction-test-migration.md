# Extraction Regression Migration

## Scope And Authority

This ledger covers every executable case in the six historical extraction suites: `extraction-cache`, `extraction-content`, `extraction-helpers`, `extraction-popup`, `extraction-v2`, and `extraction-v2-integration` (all `.test.mjs`). Original versions are preserved in Git at `73f44f0`; their redundant root files were retired after the ports passed. The six current suites import only `../../apps/chrome-extension/`. No application behavior, dependencies, protected worktrees, agent permission configuration or personal journals were changed by these ports. Current source and the historical `v3-baseline.test.mjs` were the implementation references.

Approved V3 supersedes body extraction, random windows, full-pool identity, excerpt/wordCount schema and old limits. It retains consent, privacy, search providers, cache limits, navigation identity, STOP and failure recovery. Phase 4 retains that extraction contract. The canonical architecture and requirements documents consolidate these approvals; this file records test provenance, not a parallel specification.

## Intentional Changes

- Payloads contain exactly URL, title, metaDescription, headings, searchQuery, searchProvider and capturedAt. Title is 200 UTF-16 units, description 500, headings 15 x 200, with surrogate-safe extraction. Old 512/30x250/body limits are not acceptance criteria.
- New metadata tests use throwing body/private getters, not prose scoring or excerpt comparisons. Head description content is the narrow allowed hidden-source exception. Standard description precedes OG fallback; missing description stays null.
- V3 current content orchestration retains exact bounded metadata and timestamp for retries. It uses exact metadata comparison and generation instead of V1 numeric signature or V2 full-pool fingerprint. STOP/OFF must erase both retry and accepted state. A new generation is a new capture, including a fresh timestamp, even if metadata matches. A deterministic synthetic clock proves this without timing flakiness.
- Root selection is heading-bearing main, then article, then body, preserving eligible DOM order. Tests of teaser/prose size translate to this policy, never reintroduce transient prose reads. Multiple article headings and meaningful headers remain covered. Actual budgets are shared 10,000 visited nodes across head/ancestry/body, depth below 256, 100 head meta candidates, 100 heading candidates, 1,000 inspected characters per heading, then 15 returned unique headings. V2's separate 30-root/250,000-prose-character/10,000-prose-text-node limits are obsolete.
- Current URL sanitizer returns a valid origin when a sanitized path exceeds 2,048 units (`search-query.js` origin fallback), rather than rejecting the whole URL as the historical test expected. Approved V3 explicitly permits omitting path and forbids malformed truncation. Exact 2,048-length path remains preserved; larger path becomes `https://example.org/`. Malformed encodings remain rejected.
- Current cache startup removes a schema-invalid snapshot alone when frame/document/generation/route are valid (`validateCache` schema-error branch). Approved V3 storage migration explicitly says not to remove valid navigation bookkeeping. Identity-invalid records still lose both keys. New test checks legacy fields disappear, verified navigation survives byte-equivalent, settings/unrelated session data survive, and valid snapshots survive suspension.
- A valid seven-field V3 record cannot reach the 48 KiB limit using the old test's 12,000-character excerpt. The UTF-8 test now verifies maximum legal multi-byte metadata fits and oversized input is rejected; quota/write-failure tests still exercise storage failure independently. No quota/byte guarantee was removed from production.
- Popup wording assertions follow actual approved metadata disclosure: head descriptions/H1-H3/sanitized URLs, no body excerpts, and filters "not exhaustive" rather than historical "imperfect". All access, sensitivity, temporary-local/no-transmission, OFF-clear, reload and accessibility checks remain.

## Reading The Ledger

Targets use these file aliases: **L** `tests/integration/extraction-lifecycle.test.mjs`; **I** `tests/integration/metadata-pipeline.test.mjs`; **C** `tests/unit/content-script.test.mjs`; **M** `tests/unit/metadata-extraction.test.mjs`; **Q** `tests/unit/search-query.test.mjs`; **P** `tests/unit/extraction-popup.test.mjs`.

Target names below are unique beginning fragments of executable test names in those files. Parameterized originals are expanded explicitly. "Retired" means the asserted feature is intentionally absent by V3, not skipped to obtain a pass. Every retained privacy/lifecycle assertion has an executable target; body-only assertions are never silently passed through as metadata coverage.

## Root extraction-cache.test.mjs

| Original Case Name | Target Or Retirement |
| --- | --- |
| validateSnapshot accepts bounded synthetic content and valid empty pages | L `validateSnapshot accepts exactly seven`; V3 bounds and empty metadata |
| validateSnapshot rejects null | L same name |
| validateSnapshot rejects array | L same name |
| validateSnapshot rejects extra identity field | L same name |
| validateSnapshot rejects missing field | L same name |
| validateSnapshot rejects URL mismatch | L same name |
| validateSnapshot rejects raw URL | L same name |
| validateSnapshot rejects title type | L same name |
| validateSnapshot rejects title whitespace | L same name |
| validateSnapshot rejects title length | L same name, 201 invalid |
| validateSnapshot rejects headings type | L same name |
| validateSnapshot rejects heading count | L same name, 16 invalid |
| validateSnapshot rejects heading size | L same name, 201 invalid |
| validateSnapshot rejects heading empty | L same name |
| validateSnapshot rejects heading duplicate | L same name |
| validateSnapshot rejects heading type | L same name |
| validateSnapshot rejects excerpt whitespace | Retired excerpt normalization; L `validateSnapshot rejects legacy excerpt` rejects field entirely |
| validateSnapshot rejects excerpt size | Retired excerpt cap; L `validateSnapshot rejects legacy excerpt` and `description size` |
| validateSnapshot rejects word count mismatch | Retired word count computation; L `validateSnapshot rejects legacy wordCount` |
| validateSnapshot rejects word count type | Retired word count type; L `validateSnapshot rejects legacy wordCount` |
| validateSnapshot rejects word count fractional | Retired word count numeric contract; L `validateSnapshot rejects legacy wordCount` |
| validateSnapshot rejects word count negative | Retired word count numeric contract; L `validateSnapshot rejects legacy wordCount` |
| validateSnapshot rejects word count limit | Retired body word limit; L `validateSnapshot rejects legacy wordCount` |
| validateSnapshot rejects timestamp invalid | L same name |
| validateSnapshot rejects timestamp noncanonical | L same name |
| validateSnapshot rejects query spoof | L same name |
| validateSnapshot enforces serialized byte budget independently of character limits | L `maximum legal UTF8 metadata`; mathematical metadata-only size explanation above; L quota/write failure retained |
| validateSnapshot verifies recognized search fields against raw source, never arbitrary q or spoof host | L `validateSnapshot verifies recognized`; expanded to all five providers |
| fresh consent defaults OFF, purges extraction only, and preserves independent blocking | L `fresh consent defaults OFF` |
| invalid saved extraction setting defaults OFF without resetting blocking | L `invalid saved extraction` |
| session access is trusted-only before reads; snapshots never enter durable storage | L `session access is trusted-only` |
| private session setup failure is fail-closed and recoverable | L same name |
| stores only sanitized latest trusted records per tab with opaque hashed route metadata | L same name |
| deduplicates unchanged content even when capture timestamp changes | L `deduplicates unchanged metadata` |
| unauthorized popup controls and malformed requests cannot mutate consent | L same name |
| untrusted content senders, iframes, inactive documents and invalid tab IDs are rejected | L `untrusted content senders` |
| rejects unverified document, raw source, origin and generation mismatches | L `rejects unverified document` |
| payload identity spoof cannot select another tab or overwrite its record | L same name |
| before navigation immediately invalidates, pending handshake fails, and commit establishes a fresh generation | L `before navigation invalidates`; replacement document at same URL |
| route and fragment changes reject prior generation but allow authoritative same-document URL with stale sender URL | L `route and fragment changes` |
| navigation errors and unsupported destinations leave no stale snapshot; iframes are ignored | L `navigation errors and unsupported` |
| missing refresh receiver is a normal recoverable navigation outcome | L `missing refresh receiver` |
| navigation barrier rejects a capture whose session write is already in flight | L `navigation barrier rejects` |
| opt-out serializes with in-flight capture and late capture cannot repopulate cleared session | L `opt-out serializes` |
| failed purge keeps collection disabled, reports bounded error and retries on new worker activation | L `failed purge keeps` |
| local opt-out write failure remains fail-closed until explicit successful recovery | L same name |
| new controller preserves valid session snapshots and removes stale document, route and malformed records | L `new controller preserves valid records`; schema-only purge preserves verified navigation as approved |
| restart rejects pending, mismatched generation and unsupported frame snapshots | L `restart rejects pending` |
| cache cap evicts oldest tab and metadata together while preserving 100 latest snapshots | L `cache cap evicts oldest` |
| quota or snapshot write failure removes previous data and recovers without worker crash | L `quota or snapshot write failure` |
| failed metadata write yields no data and permits later handshake recovery | L `failed navigation metadata write` |
| tab removal deletes only its snapshot and metadata and rejects a removed document | L `tab removal deletes only` |
| failed opt-out setting write immediately purges and preserves stop intent across a new worker | L `failed opt-out setting write` |
| OFF waits for content cancellation acknowledgements before confirming or purging metadata | L same name |
| unacknowledged cancellation reports an error but clears snapshots and retains retry intent | L `unacknowledged cancellation reports` |

## Root extraction-content.test.mjs

| Original Case Name | Target Or Retirement |
| --- | --- |
| handshake precedes all DOM inspection and query parsing; OFF inspects nothing | C same name |
| enabled sends bounded helper payload, transient URL, handshake generation and ISO time | C `enabled sends seven-field metadata` |
| navigation during handshake or capture suppresses stale data | C same name |
| only own worker refresh accepted and repeated triggers share one debounce timer | C same name |
| dedupes acknowledged route+payload but allows new generation and clears on OFF | C `dedupes acknowledged metadata` |
| persisted pageshow schedules refresh; ordinary pageshow does not | C same name |
| retains only a bounded numeric dedupe signature, with no crypto dependency or readable payload | Retired numeric signature implementation; C `transient retry state holds bounded metadata` checks current bounded exact state, no raw route/pool; HTTP context needs no crypto |
| stale overlapping handshakes, malformed states and failures never retry continuously | C same name |
| failed snapshot is not deduped and can retry only on explicit trigger | C `failed or lost snapshot retries exact metadata` |
| invalid handshake shapes fail closed without inspecting content | C same name |
| subframes and non-HTTP documents do not register or capture | C same name |
| STOP acknowledges synchronously and invalidates an old enabled handshake before any inspection | C `STOP acknowledges synchronously` |
| STOP cancels scheduled capture and clears an acknowledged dedupe signature before acknowledgement | C `STOP cancels timer and clears` |
| STOP also prevents a late accepted PAGE response from restoring the signature | C `STOP prevents late accepted PAGE` |
| unauthorized STOP neither acknowledges nor changes pending capture or signature | C `unauthorized STOP neither` |
| STOP catches a closed response channel once while still invalidating pending capture | C `STOP catches closed response` |
| V2-12 duplicate refresh and a worker re-query do not resample an acknowledged pool | C `dedupes acknowledged metadata`; pool/RNG assertion retired |
| V2-12 a failed or lost response retries the exact chosen payload without resampling | C `failed or lost snapshot retries exact metadata`; timestamp equality retained |
| V2-12 duplicate notification during a pending send neither resamples nor sends twice | C `duplicate notification while send pending` |
| V2-12 generation rollover alone reuses the sample but supplies the authoritative generation | C `dedupes acknowledged metadata`; V3 deliberately requires a NEW capture timestamp for new generation, old sample reuse retired |
| V2-13 a meaningful raw route change permits a fresh sample even at the same sanitized URL | C `raw route change captures again` |
| V2-12 full-pool identity detects changed content beyond the sampled excerpt | Retired full-pool identity; C `changed metadata triggers new capture` checks authorized signal changes only |
| V2-13 same-URL full reload creates a new selection instead of a URL-seeded window | C `same-URL full reload creates` |
| V2-15 transient retry state retains only a bounded selected payload, never the pool/raw source | C `transient retry state holds bounded metadata` |
| V2-12 obsolete OFF handshake cannot erase a newer ON selection or cause resampling | C `obsolete OFF handshake cannot` |
| V2-14 a current OFF handshake clears the transient chosen payload after a failed send | C `current OFF handshake clears` |

## Root extraction-helpers.test.mjs

| Original Case Name | Target Or Retirement |
| --- | --- |
| helpers share only one namespace and load without DOM globals | M `metadata helper exposes only`; Q `search helpers load`; sampler exports intentionally removed |
| recognizes Google submitted query without double decoding | Q same name, every alias and both schemes |
| recognizes Bing submitted query without double decoding | Q same name, every alias and both schemes |
| recognizes DuckDuckGo submitted query without double decoding | Q same name, every alias and both schemes |
| recognizes Yahoo submitted query without double decoding | Q same name, every alias and both schemes |
| recognizes YouTube submitted query without double decoding | Q same name, every alias and both schemes |
| rejects unsupported, ambiguous, malformed, empty and oversized search URLs | Q same name |
| accepts only the explicit host aliases and exact results routes | Q five `recognizes ...` cases include aliases, wrong route and spoof-host rejection |
| sanitizes credentials, queries, fragments and obvious sensitive paths | Q same name, approved overlong origin fallback explained above |
| extracts normalized visible text and distinct eligible headings | M `extracts normalized visible distinct headings`; body reading intentionally forbidden |
| never enters hidden, editable, form, frame or UI chrome subtrees | M `never enters hidden editable` with throwing getters |
| checks ancestors and prefers meaningful roots with tiny-root fallback | M `ancestor visibility and heading-bearing root fallback`; heading-bearing not prose-scored roots |
| caps title, headings, words and characters with final accurate word count | M `metadata caps title200`; words/excerpt contract retired |
| final title and heading truncation cannot leave trailing whitespace | M same name, V3 boundary |
| closed details includes only first direct summary, never hidden direct text or descendants | M `closed details includes first direct summary heading only` |
| open details includes normal content and nested closed details remains filtered | M `open details and nested closed details` |
| empty pages and bounded deep/wide DOMs complete without unrestricted traversal | M `empty pages and bounded deep wide` and `heading discovery and text work budgets`; prose character-read count retired |

## Root extraction-v2.test.mjs

| Original Case Name | Target Or Retirement |
| --- | --- |
| V2-07 later substantive article wins over a first small teaser | M `later heading-bearing main wins`; size-based prose scoring retired |
| V2-01 recommendation and advertisement widgets cannot dominate primary content | M `recommendations advertisements and exact ancillary signals` |
| V2-01 collectPage returns the complete ordered 5000-word eligible pool | Retired: full body pool explicitly forbidden; M `huge prose and private getters` proves no pool |
| V2-02 exact injected RNG 0 selects contiguous start 0 | Retired: random-window feature removed by V3 |
| V2-03 exact injected RNG 0.5 selects contiguous start 2000 | Retired: random-window feature removed by V3 |
| V2-04 exact injected RNG 0.999999 selects contiguous start 4000 | Retired: random-window feature removed by V3 |
| V2-05 boundaries 999/1000/1001 preserve all short pages and inclusive last start | Retired: no body word window or RNG |
| V2-06 empty/all-excluded content never substitutes UI text | M `empty pages and bounded deep wide`, `never enters hidden editable`; empty sample contract retired |
| V2-07 substantial article inside main excludes surrounding nonsemantic chrome | M `later heading-bearing main wins` and `ancestor visibility and heading-bearing root fallback`; prose-size dominance retired, no promise to filter arbitrary nonsemantic headings |
| V2-07 sibling articles retain a multiarticle main, not just its first article | M `sibling articles retain multiarticle main` |
| V2-08 tiny semantic placeholders fall back to filtered substantive body | M `ancestor visibility and heading-bearing root fallback`; short metadata remains valid, no prose fallback |
| V2-09 linked search results, docs lists, tables and code remain primary text | M `linked headings docs lists tables and code`; body/code prose collection retired |
| V2-09 high link density is a soft penalty, never a hard exclusion | M `high link density does not exclude native headings`; scoring penalty retired |
| V2-10 nested roots do not duplicate text; meaningful article HEADER survives | M `nested roots do not duplicate headings` |
| V2-08 body fallback excludes implicit global header banners but keeps main/article headers | M `body fallback excludes global header` |
| V2-10 inline whitespace and split words are preserved with block separators | M `heading inline split words`; body word concatenation retired |
| V2-10 computed block/layout displays separate text without splitting real inline words | M `heading computed block layout` |
| V2-10 CSS-inline overrides of structural tags preserve the actual inline token boundary | M `heading computed block layout` includes CSS-inline DIVs |
| V2-10 heading inline boundaries and omitted private descendants remain separated | M `heading inline split words` |
| V2-01 title/headings stay bounded and independent of the sampled body window | M `metadata caps title200`, `huge prose and private getters`; RNG independence becomes absence of sampling |
| V2-10 exact ancillary signals exclude widgets without class substring false positives | M `recommendations advertisements and exact ancillary signals` includes allowed near-matches and role exclusions |
| V2-10 privacy sentinels are not even accessed through excluded ancestors | M `never enters hidden editable`, `closed details includes first direct summary heading only`, `missing description never reads`, document cookie/forms/storage throwing getters |
| V2-11 character cap stops at complete tokens, including an oversized first token | Retired: excerpt token cap removed; M `UTF16 bounds` and `heading discovery and text work budgets` cover current metadata bounds |
| V2-11 one long text node is sampled beyond its first 12000 characters | Retired: body text nodes must never be read |
| V2-11 huge pools stop at shared character budget without partial trailing tokens | Retired: no prose pool or token budget; M `huge prose and private getters` and metadata work bounds replace traversal guarantee |
| V2-11 text/node/depth/root work budgets remain shared and deterministic | M `empty pages and bounded deep wide`, `heading discovery and text work budgets`, `description head candidate and shared node budgets`; actual V3 limits explained above |
| V2-15 helper does not persist or transmit the pool and wrapper returns only legacy fields | M `huge prose and private getters` external-API traps and exact metadata keys; legacy wrapper/pool retired |

## Root extraction-v2-integration.test.mjs

| Original Case Name | Target Or Retirement |
| --- | --- |
| V2 integration: real helpers send only a valid random window through unchanged PAGE_EXTRACTED schema | I `real helpers send only valid seven-field metadata`; new schema, real sanitizer/parser/extractor/validator, no body/RNG |
| V2 integration: lost acknowledgement retries exact bounded payload without a new RNG call | I `real pipeline lost acknowledgement`; exact seven-field payload including time; RNG throws if called |
| V2-16 real helper route change captures the current synthetic topic rather than a prior window | I `real helper route change captures current topic`; title/description/headings/query/current generation, prior topic absent |

## Root extraction-popup.test.mjs

| Original Case Name | Target Or Retirement |
| --- | --- |
| HTML loads isolated extraction script after blocking and discloses access before opt-in | P `HTML loads isolated extraction script`; metadata-specific wording and accessible disclosures retained |
| opening defaults unchecked and disabled until confirmed, issuing only a GET | P `opening defaults unchecked` |
| confirmed false state changes only after acknowledged SET | P same name |
| confirmed true state changes only after acknowledged SET | P same name |
| SET renders authoritative acknowledgement rather than requested state | P same name |
| failed SET queries once, keeps generic error through focus/retry, clears on successful SET | P `failed SET queries once` |
| invalid response undefined stays unknown after one failed recovery | P same name |
| invalid response null stays unknown after one failed recovery | P same name |
| invalid response {} stays unknown after one failed recovery | P same name |
| invalid response {"ok":false,"error":"synthetic private worker detail"} stays unknown after one failed recovery | P same name |
| invalid response {"ok":true,"extractionEnabled":"false"} stays unknown after one failed recovery | P same name |
| invalid response {"ok":1,"extractionEnabled":true} stays unknown after one failed recovery | P same name |
| invalid response {"ok":true,"blockingEnabled":true} stays unknown after one failed recovery | P same name |
| busy guard prevents duplicate requests during GET, SET and recovery | P `busy guard prevents duplicate` |
| both classic scripts coexist and extraction stays independent while blocking is busy | P `both classic scripts coexist` |

## Validation And Manual Boundaries

Run only the six owned canonical suites with:

```text
node --test tests/integration/extraction-lifecycle.test.mjs tests/integration/metadata-pipeline.test.mjs tests/unit/content-script.test.mjs tests/unit/metadata-extraction.test.mjs tests/unit/search-query.test.mjs tests/unit/extraction-popup.test.mjs
```

These are Node unit/VM/API-mock tests, not real Chrome acceptance. Real computed styles, site-access revocation, Chrome session lifetime/quota, DNR redirection and native browser timing require the canonical manual guide. Synthetic getters prove excluded reads do not occur under these mocks; they do not prove every website's visibility semantics. No real extracted browsing content is used.

Initial execution after canonical source promotion: 130 tests, 128 passed, 2 failed, no skipped/cancelled. Failures were obsolete test expectations for metadata disclosure wording and overlong-path rejection. Both corrected to approved/current behavior with explicit justification above; no production edits.

Initial port validation of the exact command above: **130 passed, 0 failed, 0 skipped, 0 cancelled**, duration 397.8055 ms. Counts: lifecycle 55, real metadata pipeline 4, content orchestration 22, metadata extraction 26, search/query sanitation 8, extraction popup 15. An initial module-type warning was subsequently resolved by the explicit ES-module root package configuration, without changing Chrome source. Final repository-wide evidence is in [repository validation](repository-validation.md).

The ledger has **143 original executable case entries**: cache 55, content 26, helpers 17, V2 helpers 27, V2 integration 3, popup 15. All parameterized provider, invalid-field, RNG and popup-response cases are represented individually. Retired body/sampling behavior and merged metadata replacements are explicit; the difference between 143 original cases and 130 current cases is not a claim of missing coverage or passing obsolete features. New metadata-description and privacy assertions are included in the current count. Ledger completeness was checked against all six original file contents; no protected-worktree reference was used.

Ledger counts were established from the explicit table ranges and original source review. No production defect was found in this port. Native Chrome acceptance remains unexecuted; final structural and npm checks are reported separately from the port's focused tests.
