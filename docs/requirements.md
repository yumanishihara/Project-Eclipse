# Requirements

Scope: the Chrome MV3 extension in `apps/chrome-extension/` and desktop application in `apps/desktop/`, version `0.4.1`, minimum Chrome `116`. Windows 11 x64 is the current desktop target, not a completed acceptance claim. This register owns intended behavior, current status, defects, data governance, and decisions, including planned macOS support. IDs remain stable; do not reuse retired IDs. Source establishes current behavior, not intended behavior or approval.

Status vocabulary: **implemented** means present in inspected source, not proven native acceptance; **partial** means mechanisms exist but do not satisfy the complete requirement; **planned** means intended behavior without a complete implementation; **unverified** means acceptance evidence is missing; **retired** means deliberately removed, with the ID kept so that it is not used again. Corrected defects and design decisions are listed separately below. A planned requirement or staged backlog entry is not implementation authorization. Architecture details live in [chrome-extension.md](architecture/chrome-extension.md) and [desktop.md](architecture/desktop.md). The [roadmap](roadmap.md) owns sequence and gates, not duplicate requirements. Phase II (Stages 1 to 5) is implemented on the `phase-ii` branch; its evidence is in the [validation record](../tests/manual/phase-ii-validation.md).

## Current Behavior

| ID | Status | Requirement and acceptance expectation |
| --- | --- | --- |
| ECL-001 | implemented | One supported extension root, `apps/chrome-extension/`; vanilla local JS/HTML/CSS, no framework, dependency or build step. Manifest/package version is 0.4.1; Chrome minimum 116. |
| ECL-002 | implemented | Permission set is exactly DNR-with-host-access, storage, webNavigation, nativeMessaging and alarms, with host access to all HTTP(S) sites so that any website on the user's blocklist can be redirected. Only the blocking page's HTML/CSS/JS are web-accessible. No extra privileges. |
| ECL-003 | implemented | The desktop application owns the settings of blocking and page reading. The popup shows the state and opens Eclipse. The five-website switch of earlier versions appears there only while it is on or its state is unknown, and can be moved to the desktop blocklist without a gap in protection. Fresh installations have it OFF. |
| ECL-004 | implemented | Kept only for users who turned the older switch on: dynamic IDs 1-5 redirect new eligible main-frame requests for YouTube, Instagram, X, TikTok and Facebook plus subdomains to the local block page. Unrelated rules/sites remain untouched. |
| ECL-005 | implemented | Worker alone writes settings/rules; blocking GET/SET/install/startup share one recoverable queue, reconcile durable preference with canonical actual rules, and avoid unnecessary rule rewrites. |
| ECL-006 | implemented | Legacy blocking migration preserves complete canonical ON without a saved preference, defaults absent rules OFF, and corrects partial/mismatched rules or invalid preference OFF with warning. Fresh install is OFF. Save migration before repair; preserve unrelated keys/IDs. |
| ECL-007 | implemented | Blocking SET verifies DNR before saving/verifying preference. Post-mutation failure attempts independent rule/preference rollback, always returns error, and permits later reconciliation. Interruption recovers toward durable preference; popup closure does not cancel. |
| ECL-008 | implemented | Popup disables pending/unknown controls, shows confirmed rather than optimistic state, performs one recovery query, retains visible failure after recovery and offers Retry if unknown. Focus/reopen revalidates. |
| ECL-009 | implemented | The extraction pipeline is available on every accessible HTTP(S) top-frame page, subject to site access of the browser. Being loaded is not permission: outside sessions the page is asked for nothing, and only the address (blocklist) and the identifiers of limits in use leave the worker. Content is read only for a check that ECL-042 allows. |
| ECL-010 | implemented | A check carries exactly title, description, headings and a bounded text sample from the page. The worker refuses other fields and adds address and recognized search itself, from what the browser reports. |
| ECL-011 | implemented | Field caps: URL 2,048; title 200; description 500; 15 headings of 200 each; query 500; text sample 4,000 UTF-16 units. Whitespace is normalized and surrogate pairs are preserved. Missing values stay empty, never invented. |
| ECL-012 | implemented | Description reads only first nonempty standard head description, then first usable OG fallback, otherwise null. These specific head attributes are the explicit non-rendered-content exception; no JSON-LD or network fallback. |
| ECL-013 | implemented | Headings are eligible visible native H1-H3 descendants in DOM order; prefer heading-bearing main, then article, then body. Exclude forms/editables/hidden/frame/UI/ancillary content; preserve meaningful article headers and eligible below-viewport content. |
| ECL-014 | implemented | Extraction work is bounded: shared 10,000 visited nodes, depth 256, 100 meta and 100 heading candidates, 1,000 source units per heading before normalization. Exhaustion never falls back to unsafe data. |
| ECL-015 | implemented | Sanitize URL to HTTP(S) origin/path; remove credentials/query/fragment, heuristically redact sensitive path remainder; oversized paths use valid origin fallback. Raw routes are transient. No exhaustive-secret-detection claim. |
| ECL-016 | implemented | Recognize only documented exact Google/Bing/DuckDuckGo/Yahoo/YouTube host/path/parameter combinations; reject spoof/unknown/repeated/oversized/malformed queries. No typing, arbitrary form submissions, country-domain expansion or inferred queries. |
| ECL-017 | implemented | The worker derives tab, frame, document and private mode from the browser, never from the page, and checks them again after each wait. Stale, foreign, malformed and oversized captures are refused. Nothing captured is stored or given back to pages. |
| ECL-018 | retired | Queue and snapshots of the metadata lane. The owner had the side panel removed in Phase II, and nothing else used it. |
| ECL-019 | retired | Capture timing of the metadata lane. Page checks are described in ECL-044 and the architecture. The owner had the side panel removed in Phase II, and nothing else used it. |
| ECL-020 | retired | Opt-out cleanup of the metadata lane. The owner had the side panel removed in Phase II, and nothing else used it. |
| ECL-021 | implemented | The only durable setting of the extension is blockingEnabled; no browsing content in local/sync, logs, errors, telemetry or remote prompts. No cookies/passwords/sensitive form values/editables/hidden body text/page storage/keystrokes/network responses/iframe collection. Necessary authorized assessment content may enter the local application prompt only under ECL-042/ECL-043. The assessment sampler excludes hidden and editable text and pages with a password field (S2-01, corrected). |
| ECL-022 | retired | Limits of the snapshot store. The owner had the side panel removed in Phase II, and nothing else used it. |
| ECL-023 | retired | Recovery of the snapshot store. The owner had the side panel removed in Phase II, and nothing else used it. |
| ECL-024 | implemented | Changing the older switch requires the exact popup of the extension as sender. No external message handler and no interface that returns page content exist. |
| ECL-025 | retired | Opening the side panel. The owner had the side panel removed in Phase II, and nothing else used it. |
| ECL-026 | retired | Reading in the side panel. The owner had the side panel removed in Phase II, and nothing else used it. |
| ECL-027 | retired | Read-only panel requests. The owner had the side panel removed in Phase II, and nothing else used it. |
| ECL-028 | retired | Panel invalidation. The owner had the side panel removed in Phase II, and nothing else used it. |
| ECL-029 | retired | Panel presentation. The owner had the side panel removed in Phase II, and nothing else used it. |
| ECL-030 | implemented | No fetch of original redirected content or auto-close/reload/restore. Blocking is voluntary/browser-managed, not unbypassable; already-loaded pages may remain. Internal/restricted/unsupported surfaces are not acceptance scope. Incognito windows are ECL-065. |
| ECL-040 | implemented | The desktop application is the only authority for sessions, tasks, rules and decisions. The extension enforces them and stores only a session copy of the policy. |
| ECL-041 | implemented | Order of rules: blocklist, used-up daily limit, no session, private sites, whitelist, waiting scheduled session, accepted explanation, saved decision, AI, allow. The blocklist and limits cannot be disputed. Applications follow the same order. |
| ECL-042 | implemented | Assessment collection requires an active focus session, independent pageReadingConsent, a declared valid task, the tab in use of a normal focused window, current authorization and no deterministic decision. All of this is checked again after each wait. |
| ECL-043 | implemented | An authorized page check may send necessary title, description, headings, recognized search and a bounded visible-main-text sample to the local application only. The sample has at most 4,000 characters (default 1,000); this is not permission for hidden text. Traversal is bounded. |
| ECL-044 | implemented | Results for an earlier address, document, task, session, consent or policy state never affect the current activity. Pages, disputes, applications and task checks compare a monotonic revision, so a change that was undone counts too. |
| ECL-045 | implemented | AI failure, off, loading or pressure leaves pages and applications usable with an honest not-checked status, not a simulated decision. Independent deterministic rules remain applicable. |
| ECL-046 | implemented | Users can explain why a page or application blocked by AI is necessary for their task. An override is limited to that page or application, the tasks, the session and an expiry. Blocklists and limits are not AI disputes. |
| ECL-047 | implemented | Quit releases desktop-owned enforcement; loss of connection removes AI overlays and releases desktop DNR rules by a bounded recovery policy: end of the session, at most 30 minutes, checked by a one-minute alarm. Chrome controls the alarm, so this is not a hard wall-clock guarantee. Independent popup rules (IDs 1-5) are not affected. Behavior in Google Chrome on Windows is unverified (ECL-051). |
| ECL-048 | partial | Retain user-selected local GGUF support with llama.cpp; compatibility depends on application validation and runtime support, not a guarantee for every GGUF. Estimate RAM and dedicated VRAM separately; select GPU, split or CPU execution accurately, report fallback and failures without content. GPU-only never becomes CPU-only. Implemented; every GPU path is unverified on hardware. |
| ECL-049 | implemented | Page text, full addresses and explanations are not written to disk or logs. No telemetry or remote inference exists. |
| ECL-050 | implemented | The local connection is restricted to the same user and authenticated on both sides. Every accepted configuration fits the wire contract; oversized, malformed and unknown fields are refused on all request paths. |
| ECL-051 | unverified | Behavior on real Windows with Google Chrome, WebView2, GPU inference and Qwen3.5-4B. See [desktop acceptance](../tests/manual/desktop-acceptance.md). |

## Verification Gaps

| ID | Status | Required evidence |
| --- | --- | --- |
| ECL-031 | unverified | Execute native blocking/migration/restart/failure acceptance in a disposable Chrome profile, distinguishing actual DNR navigation from mock results. See [blocking](../tests/manual/blocking.md). |
| ECL-032 | unverified | Execute opt-in, filtering, lifecycle and site-access checks of page reading with synthetic data in installed browsers. See [desktop acceptance](../tests/manual/desktop-acceptance.md). |
| ECL-033 | retired | Acceptance of the side panel. |

The recorded pre-consolidation baseline is **332 passing mocked tests**. The [repository-validation report](../tests/manual/repository-validation.md) records a separate historical consolidation run of **323 checks** with migration accounting. Neither is a current suite count or native acceptance. New evidence must name the exact command, revision/environment, passed/failed/skipped counts and scope; Stage 1 documentation does not establish product acceptance.

## Review Items

These are visible contradictions/limitations requiring review, not authorization to add features.

| ID | Status | Review item |
| --- | --- | --- |
| ECL-034 | implemented | The block page names the desktop blocklist, the limits and the older popup switch instead of the retired developer-only control. |
| ECL-035 | implemented | Stage 1 reconciles metadata-only extraction, separately authorized local assessment and distinct desktop persistence under Data Governance. The head-description exception remains narrow. This clarification does not approve hidden-body collection, expand browser permissions or fix known defects. |
| ECL-036 | unverified | Chrome cannot atomically lock selection/navigation/permissions/consent/storage across APIs. Barriers, final checks and UI epochs address observable races, not an absolute atomic guarantee. Actual runtime/access/event behavior remains a native verification item. |

## Future Direction

| ID | Status | Boundary |
| --- | --- | --- |
| ECL-037 | planned | Evaluate the classifier in the application with labeled data before making claims about its quality. |
| ECL-038 | implemented | Superseded by ECL-043, which was authorized with the desktop application. |
| ECL-039 | planned | Additional browsers require scoped implementation/security review; macOS intent is ECL-061/ECL-062. Mobile is not an approved delivery target. Desktop applications on Windows are ECL-063. Existing desktop browser integration is ECL-040 to ECL-051. |

## Product Requirements

These requirements establish intended behavior, not a claim that the corresponding UI, OS enforcement or recovery flow exists.

| ID | Status | Requirement and current boundary |
| --- | --- | --- |
| ECL-052 | implemented | Users can schedule focus sessions. When a schedule begins, a productive task must be declared before normal computer use proceeds, subject to ECL-054. Mechanism: D-01. Behavior with real windows is unverified. |
| ECL-053 | implemented | A manual focus session requires a declared productive task and a user-selected duration of 1 to 1440 minutes. Open-ended sessions are removed. |
| ECL-054 | partial | Session/task gates and enforcement preserve essential OS functionality, assistive technology, an accessible stop/recovery path and recovery from crashes or failed assessment. No unbypassable system lock, forced process termination or denial of essential access is implied. Implemented with a list of protected programs, minimizing only, and Skip/End/Quit at any time; the list and the assistive technology need a check on real computers. |
| ECL-055 | implemented | Productivity classification, including dispute and task checks, happens only during an active focus session or its explicit start, with current consent. Outside sessions nothing is started or continued; running requests are canceled and saved labels are deleted. |
| ECL-056 | implemented | Optional daily limits operate independently of focus sessions, require no task declaration and never involve AI. Users need not label all activity productive/recreational. Mechanism: D-02. |
| ECL-057 | implemented | Keep inference local and retain llama.cpp plus the current recommendation unless a separately approved stage justifies a change. Qwen3.5-4B Q4_K_M is the current recommendation; models are user-selected, not bundled/preselected/downloaded by Eclipse. Historical Ollama scores do not validate the production prompt or promise accuracy; that evaluation is still open (ECL-037). |
| ECL-058 | implemented | Manage residency separately from eligibility: the model is loaded for a session and released at its end, without preloading (D-04). The delay is configurable. |
| ECL-059 | partial | Correctly distinguish system RAM, dedicated VRAM and unified/shared memory without double-counting. Support CPU/GPU/split placement and pressure handling on machines with or without discrete GPUs. Implemented; CPU memory was measured with a model of the same shape, everything about GPUs and unified memory is an estimate. Estimates are not guaranteed caps or minimum specifications. |
| ECL-060 | implemented | Pending inference is canceled when authorization or context ends, child processes end on stop, crash and reconfiguration, and resource limitations are reported. Verified with a real llama-server on Linux and, on the CPU, by CI on Windows; not under real memory pressure. |
| ECL-061 | unverified | Windows 11 is the current desktop target. Ultimately support macOS, particularly Apple Silicon, including systems without discrete GPUs and limited unified memory. MacBook Neo is an intended minimum compatibility target, subject to identification of actual hardware and performance/acceptance testing, not an established supported configuration. No RAM, latency or model-accuracy guarantee is assigned. |
| ECL-062 | partial | Preserve platform-independent decision logic and explicit OS-specific inference, monitoring, enforcement, packaging and lifecycle implementations. The core compiles and its tests run on macOS in CI; that does not prove a supported distribution. Remaining macOS work is in the [roadmap](roadmap.md#phase-iii---macos). |
| ECL-063 | partial | Task-relative assessment and disputes also cover desktop applications on Windows, with two permissions of their own and the ECL-054/ECL-055 safeguards. Mechanism: D-03. The decisions are tested with a simulated desktop and the Windows calls with a real window in CI; the whole behavior on a real desktop is unverified. macOS is planned. |
| ECL-064 | implemented | Acknowledgments of save/deletion reflect durable outcomes. A change that cannot be saved is refused and undone. Ending a session and withdrawing consent take effect anyway, and the user learns that they are not saved yet. |
| ECL-065 | implemented | **Private browsing.** With the permission of the browser, private windows have the same monitoring, checks, blocking, disputes, lists and daily limits as others; without it Eclipse says that they are not covered and never tries to get around it. **Decisions derived from private browsing are never cached or saved**, on disk or in memory, and saved decisions or exceptions are never used for private pages. This covers labels, accepted explanations, digests and inference state. A page whose mode is unknown counts as private. Mechanism: D-06. |

## Data Governance

Scripts may load and display an overlay without permission to collect page content. A successful assessment preflight is not a permanent grant; consent, task/session, visibility, identity and policy must remain current across asynchronous work. Desktop monitoring has two controls of its own (D-03) and is not covered by the permission to read pages.

| Data / location | Authorized purpose and limit |
| --- | --- |
| Extension `storage.local` | Only the owned `blockingEnabled` setting; preserve unrelated keys. No page content in any extension storage. |
| Private pages / transient memory only | The state of the page in use as defined in D-06, and its text during a check. Nothing in `storage.session`, `decisions.json`, `state.json`, backups, the lists in the window, history, suggestions or `ai.log`, also not as a digest. |
| Desktop policy / trusted extension session storage | `desktopPolicy` contains policy plus contact time for enforcement/reconnect. It is a temporary copy, not a new durable setting or content history. Chrome dynamic rules persist separately and require explicit reconciliation. |
| Assessment / transient local memory | Only necessary authorized metadata, bounded eligible visible main text and a user explanation for the relevant check/dispute. Send solely through local native messaging/IPC to local inference. Cancel/clear when consent/context/session ends; no raw-content persistence or remote processing. Task titles and, with permission, the name and title of an application are handled in the same way. |
| Desktop `state.json` and backup/recovery files | User tasks, schedules, active-session/recovery and dismissal state, lists, settings/consent/model paths, installation digest key, and limited expiring overrides (keyed page/task/session identity, hostname, timestamps). For operation/recovery only, not an activity timeline. Expired overrides must not authorize access; review cleanup/recovery copies in later validation. |
| Desktop `decisions.json` | Bounded keyed decision labels/timestamps/expiry for reuse, no raw page address/content or explanation. At most 2,000 entries. They are bound to one session and deleted at its end. |
| Desktop `ipc.key` | Local connection authentication credential in the private data folder, retained for that connection purpose, never logs/test artifacts. Same-user access is not protection from malicious programs running as that user. |
| Desktop `ai.log` | Bounded, approximately 128 KB, content-free runtime/device/resource diagnostics. No browsing content, tasks, explanations or identifying file paths. No permanent activity history. |
| Desktop `usage.json` | Seconds used today for each limit, under the random identifier of the limit. Deleted with the limit and replaced each day. No history. |
| Application in front / memory | Program name, and the window title with a further permission, as described in D-03. Only the current one is kept, plus the blocked entries of the running session. No screenshots, other window text, keystrokes or sensitive inputs. |

Never collect password/sensitive form values, editable text, hidden body text, cookies, authentication tokens, keystrokes, page storage, network responses or iframe content. Password-field presence may be detected without its value to skip assessment. Designated head-description attributes are the sole non-rendered-content exception. Treat all captured content as untrusted; render inertly and do not follow embedded instructions. Only consented local application inference may receive live assessment content; coding-agent prompts, diagnostics, tests and evaluation datasets must remain synthetic. Model/runtime downloads and installer prerequisites are distinct from transmission of browsing data.

## Corrected Implementation Defects

Found by source inspection in Stage 1 and corrected in Phase II. "Corrected" means that the code was changed and an automated regression test exists. The [validation record](../tests/manual/phase-ii-validation.md) names each test. The last column is still open.

| ID | Defect and correction | Not verified |
| --- | --- | --- |
| S2-01 | Hidden descendants could be read and only 20 password inputs were considered. Visibility is now checked for each text, unknown visibility counts as hidden, any password field excludes the page, and the work is bounded. | Unusual real websites |
| S2-02 | Pages in the background could be read. The worker and the page now check the tab in use before and after each wait. | Real window focus on Windows |
| S2-03 | A late answer to a dispute could apply to a new situation. It is now bound to revision, session, tasks, consent, page and entry. | |
| S2-04 | Failed changes of blocking rules could stay unnoticed. An alarm now exists before the first rule, results are read back, failures are repeated and shown, and URL matching is the same in Rust, the extension and Chrome. | Google Chrome on Windows |
| S2-05 | Failed saves and deletions were reported as success. See ECL-064. | |
| S2-06 | Large blocklists did not fit into one message, and unknown fields were ignored. See ECL-050. | |
| S2-07 | Only ten shortened task titles reached the model. At most ten tasks can now be current, and all of them reach it completely. | |
| S2-08 | Leaving a page did not stop its check. Navigation, tab changes, closing and timeouts now cancel it in the runtime. | |
| S2-09 | Reasons for not checking a page were lost. They are shown once on the page and always in the popup. | |
| S3-01 | Some AI use was possible without a session. See ECL-055. | |
| S3-02 | GPU-only could run on the CPU. It now fails with an explanation. | Real GPUs |
| S3-03 | GPU memory was measured on the largest GPU instead of the one in use. The device is now identified. | Computers with several GPUs |
| S3-04 | The model file was read repeatedly, starts could not be interrupted, and child processes could remain. Files are read once, starts are cancelable, and the runtime ends with Eclipse on each system. | Crash of Eclipse on real Windows and macOS |

Open work without a known defect: evaluation of the production prompt with the real model (ECL-037), real memory pressure, and the native acceptance items below. Preserve historical evaluation files; before new comparisons, review their runtime and hardware provenance.

## Design Decisions

D-01 to D-04 were unresolved when Phase II started. The project owner's Phase II instruction defines the intended behavior; the mechanisms below are the smallest reversible ones that satisfy it. The owner can revise them. Native acceptance is separate (ECL-051, ECL-061).

| ID | Decision |
| --- | --- |
| D-01 | **Task gate.** Starting a session, by hand or by schedule, is an explicit step with at least one active task. Empty or meaningless declarations are refused deterministically. Local AI then judges whether each task is clear and productive, as part of this step only. A task that AI does not accept can be edited, or confirmed by the user, because a small model makes mistakes; it never activates silently. If AI is off, missing, loading too long or failing, the session starts and the task is shown as not checked. Manual sessions need a duration; open-ended sessions are removed. When a schedule begins without a declared task, Eclipse waits: it opens its window, applies the blocklist and covers ordinary websites (and, with desktop authorization, minimizes ordinary applications) until a task is declared or the user skips the session. Private and whitelisted sites, system tools, accessibility tools and Eclipse stay available, and skipping or quitting is always possible. A running session is not interrupted by a schedule. If one window ends inside another, the declared tasks carry over. If the last task is finished or removed during a session, only the blocklist applies until another task is declared. |
| D-02 | **Usage limits.** The user picks one website pattern or one application and a number of minutes per day. Matching is deterministic, with the same matcher as the blocklist. Only active foreground time counts, at most once per limit and moment. Counters reset at local midnight and are kept for the current day only. A used-up limit blocks its target until the reset, also during a focus session, because it is an explicit user rule; it ranks directly after the blocklist and cannot be disputed. If tracking is not possible, Eclipse says so and does not guess. No AI, task or explanation is involved. |
| D-03 | **Desktop monitoring.** Off until the user allows it, separately from the permission to read pages. Fields: the executable file name and a display name derived from it. The title of the foreground window is read only with a further permission, only during a focus session with a task, and never for exempt or privacy-sensitive applications. Outside sessions, only the executable name is read, and only while an application limit exists. Nothing is recorded except limit counters and keyed AI labels. Enforcement minimizes the window and shows a notice, with a cool-down. It never closes programs. Only Windows is implemented. |
| D-04 | **Model residency.** The model is loaded when a session is being started, stays loaded during the session and is released when it ends. There is no preloading. Memory estimates separate RAM, dedicated GPU memory and unified memory. Measured values are labeled as such. Hardware acceptance, including MacBook Neo, stays open and no compatibility is claimed. |
| D-05 | Unresolved and outside Phase II: detailed UI redesign, additional-browser scope and distribution/signing choices. Preserve the current stack. |
| D-06 | **Private browsing.** One extension worker serves both kinds of windows (`spanning`), because a second one would mean a second connection and two owners of the same browser rules. A cached decision and the state of the current page are different things. A *cached decision* could answer a later request; for private pages it does not exist. The *current state* only keeps the page in use blocked and lets the user explain it: it belongs to one document in one tab, can answer no request, and ends when the page is left, its tab or window is not in use, the session, tasks, rules or consent change, or the browser disconnects. An unchanged page in use is not checked again and again. The runtime computes private requests without prompt reuse and is cleared before the next request. Only the seconds of a daily limit remain, without a sign that they came from a private window. |
| D-07 | **Blocking authority.** The desktop application decides, the browser carries out. Blocklist and used-up limits are sent as a versioned policy, and the extension turns them into rules of the browser (DNR). DNR stays as the mechanism, after a review of the alternative. Covering a page from its own script instead would let the request reach the website and the page start to load, would miss pages where scripts are not allowed, and would end at once when the worker sleeps. The page check covers what DNR cannot: pages already open, addresses changed without loading, and unusual ports. The switch in the popup was the only rule outside this authority; it is replaced by a move to the desktop blocklist and stays only until the user made that move, because turning it off silently would remove protection. |

## Historical Provenance

Git `73f44f0` retains the original six architecture documents and DNR ADR. Initial excerpt requirements, randomized sampling, old limits, former source-root ambiguity and chronological milestone instructions are superseded history, not unresolved feature requests. DNR rationale and applicable consent/recovery/lifecycle/privacy constraints have been retained in [chrome-extension.md](architecture/chrome-extension.md).
