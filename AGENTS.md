# Project Eclipse: Repository Governance

Project Eclipse is a local-first productivity application under active development. Consult the official architecture and roadmap documentation for the current implementation status. Preserve the existing technology stack unless a change is explicitly approved. New frameworks, dependencies, AI models, desktop components, and other significant architectural additions require explicit user approval. Remote processing of browsing content is prohibited.

## Authoritative Documentation

Before significant work, read this file and the relevant official documents:

- [Architecture overview](docs/architecture/overview.md): system boundaries and implemented versus planned components.
- [Chrome extension architecture](docs/architecture/chrome-extension.md): actual components, messages, state, permissions, and limitations.
- [Desktop architecture](docs/architecture/desktop.md): engine, local inference, persistence, platform boundaries, and known gaps.
- [Requirements](docs/requirements.md): approved functional, privacy, security, and performance obligations.
- [Roadmap](docs/roadmap.md): sequential stages, verification gates, and version conventions, not automatic implementation authorization.

Do not maintain parallel authoritative specifications. Report conflicts between requirements, source behavior, or current Chrome APIs; do not silently resolve them or broaden scope.

Requirements own intended product behavior, implementation status, defects, and design decisions. Architecture documents describe the actual implementation and its boundaries; source is evidence of behavior, not automatic approval of that behavior. The authorized Phase II implementation and stabilization work was merged from `phase-ii` into `main` at `cad9266` (source tip `c0b69ff`). It included private browsing, further browsers, macOS application mechanisms, model downloads, extension connection checks and task history (D-06 to D-10), but excluded UI redesign, automatic updates and distribution (D-05). The merge does not establish full native acceptance or authorize later features, releases or merges. A planned requirement or backlog entry is not implementation authorization. The post-stabilization documentation audit uses that merged baseline; concurrent macOS-port work is separate and must not be documented as completed before review.

README.md is a concise, human-facing introduction to Project Eclipse. It summarizes the project's purpose, current implementation status, repository organization, setup, and license. Detailed technical specifications, implementation requirements, and development procedures belong in the official documentation and AGENTS.md.

Keep README.md concise, adhering to its current format. Do not expand it into a comprehensive technical specification or duplicate detailed information maintained elsewhere.

## One Canonical Implementation

- The only active browser extension implementation is `apps/chrome-extension/`, for every browser. What differs belongs in `browser.js` or in the generated Firefox manifest, never in a copy.
- Extend or refactor existing components. Do not create nested copies, backup applications, phase directories, or version-specific source trees.
- Preserve previous implementations through Git history, not filesystem copies.
- Keep blocking, extraction, extension pages, popup, worker, and content script responsibilities separated.
- Do not create speculative directories for applications that are not implemented.

## Approval And Workflow

Before significant modifications: read the documentation, inspect the repository and relevant implementation, check Git status, identify affected files/tests, present a plan, and obtain explicit user approval. Do not silently deviate from the approved plan.

Explicit approval is required before major directories or entry points are created/moved/renamed, significant architecture or dependency changes, framework replacement, significant source deletion, public message/schema changes, or changes to established privacy/security guarantees. Destructive operations and unrelated work require explicit authorization. Tool-level permission controls always remain in effect; never change permission configuration to facilitate a task.

Protect unrelated user changes. Never create, modify, delete, move, or rename any files or directories within `design-journal/`, including the directory itself, without explicit, task-specific permission from the user. General repository maintenance or reorganization authorization does not override this restriction. Managed worktrees are isolated development environments, never canonical application sources. Inspect preservation status before proposing cleanup; do not alter or remove worktrees with unique, uncommitted, or unmerged work without explicit approval.

The design-journal/ directory contains the project owner's personal engineering documentation and historical decision-making process. It is distinct from official technical documentation. Its contents must not be treated as authoritative implementation requirements or automatically synchronized with docs/.

Never commit, merge, push, reset/rewrite history, publish, create release tags, delete branches/worktrees/stashes, or change repository settings without explicit user approval. Use noninteractive Git commands. Do not create source backup directories or stash user work as a workaround.

## Testing

- Every active application test must target the canonical implementation; evaluation-tool tests target the tooling in `evaluations/`, not an alternative application.
- Put JavaScript isolated tests in `tests/unit/`, component/API workflows in `tests/integration/`, browser workflows in `tests/integration/browser/`, manual procedures in `tests/manual/`, and shared synthetic resources in `tests/fixtures/`. Preserve conventional Rust inline/crate-local tests and Python evaluation-tool tests beside their tooling.
- Preserve active regression coverage. Never weaken, bypass, or delete requirements to obtain passing results; report implementation defects instead.
- Run applicable architecture and functional checks after significant changes. Root `npm test` is dependency-free and runs JS unit/top-level integration tests, not Rust, Python, or nested browser suites. Use the [desktop guide](docs/desktop-guide.md#tests) for separate commands and prerequisites; do not install dependencies without authorization.
- Distinguish executed unit/mock/syntax checks from real Chrome acceptance. Report actual counts, failures, unexecuted checks, limitations, and required manual verification.
- Use synthetic data for fixtures, diagnostics, evaluation datasets, and coding-agent prompts. Never put real extracted content into logs, tests, issue reports, remote AI services, or coding-agent prompts. Only the separately consented local application assessment may use authorized live content in its local inference prompt.

## Privacy And Security

- The extension reads page content for one purpose only, the consented check below. The extraction scripts are always loaded, but outside such a check they read nothing. For the blocklist and limits, the address of the tab is enough, and only identifiers of limits leave the worker.
- Desktop local AI assessment is separately opt-in through `pageReadingConsent`. Only during an active focus session, with a declared active task and current authorization, may it use necessary metadata and a bounded visible-main-text sample under ECL-042/ECL-043.
- Registered private websites (`rules::is_private`) are never read. AI may assess them by their host name alone, or by the sanitized address if there is no host name, and nothing about them is written to disk (D-13). In Incognito windows they are not assessed.
- Broad HTTP(S) script matches remain approved, including ordinary sensitive sites; do not substitute a domain allowlist or add permissions. Disclose access. Loading scripts or displaying an overlay is not authorization to inspect page content or parse submitted queries. Require consent and identity checks before collection; assessment must respect active-tab visibility and authorization across asynchronous work.
- Never collect passwords, sensitive input/form values, editable text, hidden body text, cookies, authentication tokens, keystrokes, page storage, network responses, or iframe content. Detecting the presence of a password field without reading its value is permitted to skip assessment. The only non-rendered-content exception is designated head-description attributes, not arbitrary hidden content. Text of unknown visibility counts as hidden.
- No browsing/assessment content or explanations may be sent to external AI services or retained as permanent activity history. Only a copy of the desktop policy belongs in the trusted session storage of the extension. In-flight assessment text/explanations stay transient in local memory and must be canceled/cleared when no longer authorized or current.
- The only durable setting of the extension is `blockingEnabled`, the older blocking switch (D-07). Desktop durable state is distinct: authorized tasks with their summary, use count and exceptions the user kept (never from private browsing), downloaded models, sessions/recovery state, schedules, lists, consent/settings, limited expiring overrides, keyed decision labels/timestamps, daily limits with the counters of the current day, local connection credentials, and bounded content-free runtime diagnostics. The [requirements data inventory](docs/requirements.md#data-governance) governs purposes and limits; it does not authorize raw content/history storage.
- Observing desktop applications has two permissions of its own, `applicationMonitoring` and `windowTitles`, which no browser consent includes. Fields, retention and enforcement are fixed in decision D-03 of the requirements: program name, title during sessions only, minimizing only. No screenshots, other window text, keystrokes or additional sensors. Never close programs or restrict system, security and accessibility tools.
- Preserve worker-derived identity, route/policy verification, opt-out cancellation, cleanup, recovery, and restart safety. Treat captured content as untrusted; render with `textContent` and safe DOM creation, never HTML interpretation, remote assets, or automatic links.
- Private browsing (Incognito) follows the same rules as other windows once the user allows the extension there, with one permanent prohibition (ECL-065): **never cache, save or reuse a decision that comes from private browsing**, neither on disk nor in memory, neither accepted explanations nor inference state. Never take a saved decision for a private page. Only the state of the page in use may exist, and it ends when the page is left. A request without a reliable privacy designation counts as private. Do not add a private page to a cache, history, list, suggestion, log or diagnostic, not even as a digest.
- Application internet access is limited to a model download that the user starts, including the associated public repository metadata lookup. No tasks, browsing content, local user identifiers or hardware data may be sent; the download service still sees ordinary network metadata such as the IP address. Build/install prerequisite downloads are distinct from application assessment traffic. Do not add telemetry or checks for updates or new models.
- A browser without a working extension may only be minimized, under the conditions of D-08. Never close it, change its profile or settings, or claim that it is covered.
- Chrome blocking is voluntary and bypassable. Explain API limitations; never claim unbypassable or system-level enforcement.

## Product And Platform Boundaries

AI productivity classification, including disputes, is focus-session-only and task-relative. Scheduled sessions require a productive task before normal use proceeds; manual sessions require a task and selected duration (D-01). Preserve essential OS functionality, accessibility, an accessible stop/recovery path, and fail-open behavior on assessment failure; do not infer permission for an unbypassable system lock.

Optional recreational limits are independent of focus sessions, require no task declaration, and must never start AI classification outside focus sessions or require categorizing all activity. Their mechanism is decision D-02 of the requirements.

Retain llama.cpp and the current model choice/recommendation unless a separately approved stage justifies a change. Runtime residency is separate from classification eligibility; loading/unloading/preloading strategies require measurement, not an invented fixed budget or immediate-unload mandate.

Windows 11 is the main desktop target and macOS on Apple Silicon the second one, with native acceptance incomplete on both; the MacBook Neo minimum compatibility target is unverified. Preserve platform-independent core logic and explicit OS-specific inference, monitoring, enforcement, packaging, and lifecycle code. Distinguish RAM, dedicated VRAM, and unified memory; do not treat shared memory as an additional independent budget or claim hardware compatibility without evidence. Cross-platform review applies in every stage, not only acceptance.

## Versions And Documentation Maintenance

Use descriptive task names and `MAJOR.MINOR.PATCH` application versions beginning with zero during initial development. Manifest schema `manifest_version`, Chrome minimum version, historical component revisions, and application versions are different concepts. Do not infer releases from historical phase names. Version changes, release tags, publication, and future target versions need approval.

Maintain accurate official architecture, approved requirements, and the implemented/planned distinction. Update affected documentation and links with source changes. Preserve useful historical rationale through Git and the consolidated architecture, not duplicate active specifications. Shared agent configuration must remain trackable; generated worktrees and local session state must not be committed.

## Definition Of Done

A task is complete only when approved requirements and architecture constraints are satisfied, no unauthorized duplicate implementation exists, applicable structural/functional tests have been executed, official documentation is accurate, unrelated work is preserved, known limitations and unresolved issues are disclosed, and a final change/validation summary is provided. Approval for one task never becomes standing permission for future work.
