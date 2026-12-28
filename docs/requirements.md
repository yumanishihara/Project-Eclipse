# Requirements

Scope: the Chrome MV3 extension in `apps/chrome-extension/` and the Windows application in `apps/desktop/`, version `0.4.1`, minimum Chrome `116`. This is a stable behavior register, not a chronological implementation plan. IDs remain stable when status/evidence changes; do not reuse retired IDs.

Status vocabulary: **implemented** means present in inspected source, not proven native-browser acceptance; **planned** means future direction requiring separate authorization, not scheduled work; **unverified** means an acceptance claim or conflict still needs evidence/decision. Architecture details live in [chrome-extension.md](architecture/chrome-extension.md) and [desktop.md](architecture/desktop.md). Native procedures live under [tests/manual](../tests/manual/sidepanel.md).

## Current Behavior

| ID | Status | Requirement and acceptance expectation |
| --- | --- | --- |
| ECL-001 | implemented | One supported extension root, `apps/chrome-extension/`; vanilla local JS/HTML/CSS, no framework, dependency or build step. Manifest/package version is 0.4.1; Chrome minimum 116. |
| ECL-002 | implemented | Permission set is exactly DNR-with-host-access, storage, webNavigation, sidePanel, nativeMessaging and alarms, with host access to all HTTP(S) sites so that any website on the user's blocklist can be redirected. Only the blocking page's HTML/CSS/JS are web-accessible. No extra privileges or exposed panel. |
| ECL-003 | implemented | Blocking and extraction are independent accessible popup controls. Fresh blocking and absent/invalid extraction setting default OFF; existing valid Boolean choices survive updates. Panel opening/refresh never implies consent. |
| ECL-004 | implemented | Dynamic IDs 1-5 redirect new eligible main-frame requests for YouTube, Instagram, X, TikTok and Facebook plus subdomains to the local block page. Unrelated rules/sites remain untouched. |
| ECL-005 | implemented | Worker alone writes settings/rules; blocking GET/SET/install/startup share one recoverable queue, reconcile durable preference with canonical actual rules, and avoid unnecessary rule rewrites. |
| ECL-006 | implemented | Legacy blocking migration preserves complete canonical ON without a saved preference, defaults absent rules OFF, and corrects partial/mismatched rules or invalid preference OFF with warning. Fresh install is OFF. Save migration before repair; preserve unrelated keys/IDs. |
| ECL-007 | implemented | Blocking SET verifies DNR before saving/verifying preference. Post-mutation failure attempts independent rule/preference rollback, always returns error, and permits later reconciliation. Interruption recovers toward durable preference; popup closure does not cancel. |
| ECL-008 | implemented | Popup disables pending/unknown controls, shows confirmed rather than optimistic state, performs one recovery query, retains visible failure after recovery and offers Retry if unknown. Focus/reopen revalidates. |
| ECL-009 | implemented | Explicit extraction opt-in covers every accessible HTTP(S) top-frame page, including ordinary sensitive sites, subject to Chrome site access/restrictions. No test-site allowlist or automatic access grant. Loaded OFF scripts must handshake before metadata/search inspection. |
| ECL-010 | implemented | Payload has exactly url, title, metaDescription, headings, searchQuery, searchProvider, capturedAt; no excerpts, word counts, body paragraphs or random sampling, even transiently for scoring. Reject legacy/extra fields. |
| ECL-011 | implemented | Field caps: URL 2,048; title 200; description 500; 15 distinct headings of 200 each; query 500 UTF-16 units; canonical 24-character ISO UTC timestamp. Normalize whitespace; metadata truncation preserves surrogate pairs. Missing title/heading/description is empty string/array/null, never invented prose. |
| ECL-012 | implemented | Description reads only first nonempty standard head description, then first usable OG fallback, otherwise null. These specific head attributes are the explicit non-rendered-content exception; no body/JSON-LD/network fallback. |
| ECL-013 | implemented | Headings are eligible visible native H1-H3 descendants in DOM order; prefer heading-bearing main, then article, then body. Exclude forms/editables/hidden/frame/UI/ancillary content; preserve meaningful article headers and eligible below-viewport content. |
| ECL-014 | implemented | Extraction work is bounded: shared 10,000 visited nodes, depth 256, 100 meta and 100 heading candidates, 1,000 source units per heading before normalization. Exhaustion never falls back to unsafe data. |
| ECL-015 | implemented | Sanitize URL to HTTP(S) origin/path; remove credentials/query/fragment, heuristically redact sensitive path remainder; oversized paths use valid origin fallback. Raw routes are transient; only opaque route fingerprint/generation is retained for identity. No exhaustive-secret-detection claim. |
| ECL-016 | implemented | Recognize only documented exact Google/Bing/DuckDuckGo/Yahoo/YouTube host/path/parameter combinations; reject spoof/unknown/repeated/oversized/malformed queries. No typing, arbitrary form submissions, country-domain expansion or inferred queries. |
| ECL-017 | implemented | Worker derives trusted top-frame tab/document identity from Chrome, verifies active current frame/raw route plus issued generation and current consent around writes. Reject stale/foreign/malformed/oversized captures; no cache disclosure to content scripts. |
| ECL-018 | implemented | Extraction mutations, capture writes, lifecycle and panel reads share a recoverable queue with synchronous invalidation barriers. Full navigation, same-URL new document, URL-changing SPA/history/fragment, errors, tab close/replacement invalidate obsolete records. Ignore subframes. |
| ECL-019 | implemented | Capture uses 350 ms bounded debounce and persisted-pageshow refresh. Identical same-generation metadata excludes timestamp from comparison; retries retain bounded payload/time. No polling/blanket mutation observer, no automatic injection/reload; same-URL late updates remain best effort. |
| ECL-020 | implemented | OFF rejects late captures, cancels reachable current/known-document captures with control-only acknowledgement, clears metadata and records stop intent. Cleanup is attempted even after save failure. No success until completed; fail closed and retry pending cleanup after worker suspension/next request. Blocking/unrelated storage remain intact. |
| ECL-021 | implemented | Durable data owned by the extension is only blockingEnabled/extractionEnabled; no page content in local/sync, logs, errors, prompts, telemetry or external transmission. No cookies/passwords/form values/editables/hidden body text/page storage/keystrokes/network responses/iframe collection. |
| ECL-022 | implemented | Latest-per-tab snapshots/navigation stay in trusted-context session storage: max 100 retained navigation identities and 48 KiB serialized UTF-8 record. Evict least-recent updated identity and snapshot together; quota failure gives recoverable no-data/error, no history or increased quota. |
| ECL-023 | implemented | Worker suspension preserves valid session records with identity revalidation; extension reload/browser restart clears ephemeral data, not settings. Reject obsolete body-bearing schema; discard obsolete extraction content without overwriting valid settings/unrelated records. |
| ECL-024 | implemented | Privileged control calls require exact own popup sender. Panel read requires a unique exact packaged initial-URL binding to its own Chrome window, verified SIDE_PANEL context, and matching requested window. Supplied sender document IDs/concrete context window IDs are cross-checked. When Chrome omits document ID or reports context window -1, the verified document binding relies on trusted packaged initialization, not independent worker window attestation. No external handler, arbitrary-tab getter or storage dump API. |
| ECL-025 | implemented | Popup pre-resolves its containing window; direct user-gesture sidePanel.open opens global native panel there. Keep action popup; no auto-open/navigation/install override or last-focused fallback. |
| ECL-026 | implemented | Panel reads only its own window's active tab, current frame/document/raw route/generation and seven-field schema. Check consent, pending opt-out, current-origin site access and identity after awaits; known Web Store/restricted/redirect pages return no data. No raw tab-title/URL fallback. |
| ECL-027 | implemented | Panel read is read-only even on first worker operation: no capture prepare, cache migration/purge/write, consent write, injection, permission request or force capture. Access checks use existing permissions.contains without new permission/grant. |
| ECL-028 | implemented | Panel invalidation immediately removes old fields/time and advances epoch; 75 ms event coalescing does not delay clearing. Reject superseded A-B-A, opt-out/access/navigation/window races; recheck selection after response. Ignore unrelated background/other-window updates. |
| ECL-029 | implemented | Ready displays only validated fields as inert text with non-clickable sanitized URL/stored UTC capture time. Disabled/loading/unavailable/no_snapshot/no_active_tab/error clear every old value. Honest missing-field placeholders; Refresh only retries read; clean up listeners/timers. |
| ECL-030 | implemented | No fetch of original redirected content or auto-close/reload/restore. Blocking is voluntary/browser-managed, not unbypassable; already-loaded pages may remain. Incognito/internal/restricted/unsupported surfaces are not acceptance scope. |
| ECL-040 | implemented | The desktop application is the only authority for sessions, tasks, rules and decisions. The extension enforces them and stores only a session copy of the policy. |
| ECL-041 | implemented | Order of rules: no session, blocklist, private sites, whitelist, accepted explanation, saved decision, AI, allow. The blocklist cannot be disputed. |
| ECL-042 | implemented | A page is read only during a session, with consent and an active task, in a visible tab of a normal window, and after every deterministic rule failed to decide. |
| ECL-043 | implemented | A page check sends title, description, headings, recognized search and at most 4,000 (default 1,000) characters of visible main text to the local application only. This is separate from the seven-field extraction in ECL-010, which is unchanged. |
| ECL-044 | implemented | Results for an earlier address, document, task, session or rule set never change a page. |
| ECL-045 | implemented | Pages stay usable when AI is off, missing, slow, paused or failing. Eclipse says that the page was not checked and never simulates a result. |
| ECL-046 | implemented | An accepted explanation covers one page, the current tasks and the current session, for a limited time. |
| ECL-047 | implemented | Quitting Eclipse ends all of its blocking. After a lost connection, AI blocks end at once and blocklist rules after at most 30 minutes. |
| ECL-048 | implemented | Any GGUF chat model supported by llama.cpp can be selected. System RAM and dedicated GPU memory are estimated and checked separately for each way to run it. Loading falls back from CUDA to Vulkan and, with the automatic setting only, to the CPU. Eclipse shows why a GPU is not used. A local log without page data records these decisions. |
| ECL-049 | implemented | Page text, full addresses and explanations are not written to disk or logs. No telemetry or remote inference exists. |
| ECL-050 | implemented | The local connection is restricted to the same user and authenticated on both sides. All messages are validated and bounded. |
| ECL-051 | unverified | Behavior on real Windows with Google Chrome, WebView2, GPU inference and Qwen3.5-4B. See [desktop acceptance](../tests/manual/desktop-acceptance.md). |

## Verification Gaps

| ID | Status | Required evidence |
| --- | --- | --- |
| ECL-031 | unverified | Execute native blocking/migration/restart/failure acceptance in a disposable Chrome profile, distinguishing actual DNR navigation from mock results. See [blocking](../tests/manual/blocking.md). |
| ECL-032 | unverified | Execute native opt-in, metadata filtering/limits, lifecycle, site-access and no-transmission checks with synthetic data. See [metadata](../tests/manual/metadata.md). |
| ECL-033 | unverified | Execute native gesture opening, runtime SIDE_PANEL own-window binding, two-window/race/access-revocation, visual/keyboard/accessibility checks. See [side panel](../tests/manual/sidepanel.md). |

The recorded pre-consolidation baseline is **332 passing mocked tests**, not a final consolidated test count and not native Chrome evidence. No browser checks were run for this documentation consolidation. Final automated evidence must be recorded only after actual execution by the integration owner.

## Review Items

These are visible contradictions/limitations requiring review, not authorization to add features.

| ID | Status | Review item |
| --- | --- | --- |
| ECL-034 | implemented | The block page names both current controls, the desktop blocklist and the popup switch, instead of the retired developer-only control. |
| ECL-035 | implemented | Historical blocking-only durable-storage and blanket hidden-content wording is superseded by the approved extractionEnabled setting and narrow head-description exception. These refinements are explicit in current requirements and AGENTS.md; no broader hidden-content inspection is authorized. |
| ECL-036 | unverified | Chrome cannot atomically lock selection/navigation/permissions/consent/storage across APIs. Barriers, final checks and UI epochs address observable races, not an absolute atomic guarantee. Actual runtime/access/event behavior remains a native verification item. |

## Future Direction

| ID | Status | Boundary |
| --- | --- | --- |
| ECL-037 | planned | Evaluate the classifier in the application with labeled data before making claims about its quality. |
| ECL-038 | implemented | Superseded by ECL-043, which was authorized with the desktop application. |
| ECL-039 | planned | Blocking of desktop applications, other browsers, macOS and mobile need separate scope and security review. Desktop and native messaging are covered by ECL-040 to ECL-051. |

## Historical Provenance

Git `73f44f0` retains the original six architecture documents and DNR ADR. Initial excerpt requirements, randomized sampling, old limits, former source-root ambiguity and chronological milestone instructions are superseded history, not unresolved feature requests. DNR rationale and applicable consent/recovery/lifecycle/privacy constraints have been retained in [chrome-extension.md](architecture/chrome-extension.md).
