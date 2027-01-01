# Roadmap

## Baseline And Authority

The application/package/manifest development baseline remains **0.4.1**, with Chrome minimum **116**. No version change, release tag or publication is assigned by this roadmap. The desktop browser integration is present; its existence is not acceptance on Windows, Chrome, WebView2 or real GPUs.

[Requirements](requirements.md) is the single behavior/status/data/defect/decision register. Architecture describes source boundaries; this roadmap records development stages and verification gates, not duplicate specifications. The initial Phase II implementation and stabilization work was merged into `main` at `cad9266`, with `c0b69ff` as the merged `phase-ii` tip. The branch began at `70c653a362eba31289b84cc8303d4418b3fab248`. Its approved scope included private browsing, more browsers, macOS application mechanisms, connection checks, model downloads and task history, but excluded UI redesign, automatic updates and distribution. Merge completion is not completion of every acceptance gate.

The [Phase II validation record](../tests/manual/phase-ii-validation.md) and [report](../tests/manual/phase-ii-report.md) are preserved historical evidence. Their earlier merge verdicts, branch state, environment descriptions and test totals describe their respective checkpoints, not the current repository or a new audit run. Listing work below does not authorize changes to code, permissions, dependencies, models or architecture. No release or completion date is assigned.

## Current Capability Map

| Capability | Stabilized `main` baseline (`cad9266`) |
| --- | --- |
| Canonical applications | One extension in `apps/chrome-extension/`; Rust/Tauri desktop in `apps/desktop/` |
| Extension alone | Holds the last rules for a limited time; the older blocking switch continues until it is moved to the application |
| Browser integration | Sessions, rules, local inference, disputes, tray and installer; the defects of Stage 1 are corrected with regression tests |
| Sessions | Declared and checked task, chosen duration, schedules that wait for a task |
| Browsers | Chromium browsers and Firefox; a browser without the extension can be kept minimized during sessions. Safari open |
| Models | Seven evaluated models can be downloaded, two of them small and clearly weaker; fit is estimated, not guaranteed native compatibility |
| Task history | Search, summary and exceptions per task |
| Applications and limits | Implemented mechanisms on Windows and macOS; owner manually confirms reliable enforcement against unrelated desktop applications during focus sessions. Application classification is less accurate than website classification; broader native acceptance and limit checks remain open |
| Background operation | Rust logic runs without a window or web view; no separate system service |
| Platforms | Windows 11 x64 with incomplete native acceptance; an unsigned application for Apple Silicon without any |
| Open findings | Privacy cleanup, task-result guarding, persistence/cache races, monitoring-purpose and crash-binding gaps, plus licensing verification concerns, remain in [requirements](requirements.md#open-audit-findings); stabilization does not mean defect-free |

## Phase II Stages

Implementation and stabilization were merged; Stage 5 hardware acceptance remains incomplete. The historical scopes and gates below remain references for review, not instructions to restart implementation. Remaining evidence gaps are in [requirements](requirements.md#verification-gaps) and [Phase II validation](../tests/manual/phase-ii-validation.md#not-verified). UI redesign was excluded from Stage 4 by the owner.

### Stage 1 - Governance And Requirements Reconciliation

Scope: reconcile governance, privacy/consent/data contracts, intended session/recreation behavior, status vocabulary, platform intent, setup instructions and later-stage priorities. Preserve requirement IDs, protected files and historical evidence. No production/test implementation, dependency, version or configuration changes.

Exit gate: maintained documents distinguish implemented/partial/planned/unverified behavior, known defects and unresolved decisions; requirements own authoritative contracts; links/setup/manual expectations agree with source; final diff remains documentation-only. Stage 1 completion does not assert native acceptance or fix any recorded defect.

### Stage 2 - Core Stabilization

Implemented stabilization areas, in the original review order:

1. Assessment hidden-text/password/traversal exclusions and asynchronous authorization/visibility (S2-01/S2-02).
2. End-to-end dispute/current-policy binding and obsolete-request cancellation (S2-03/S2-08).
3. Desktop DNR recovery, release, canonical verification, restart and matcher parity (S2-04).
4. Truthful durable save/deletion outcomes and policy/protocol size/schema boundaries (S2-05/S2-06).
5. Explicit effective task context and honest not-checked notices (S2-07/S2-09).

Exit gate: focused regression coverage for each corrected invariant, applicable JS/Rust/browser checks with actual pass/fail/skip counts, documented remaining native limitations, and unchanged independent consent/rule ownership. Do not weaken tests to match defects. New monitoring and UI features remain outside this stage.

### Stage 3 - AI Inference And Memory Optimization

Complete focus-session-only classification across ordinary checks, disputes, expiry/opt-out and in-flight work (S3-01); retain existing gates rather than assuming none exist. Separately measure residency/loading/unloading/preloading and unnecessary model inspection. Fix backend/device identity, pressure handling, cancellation and process cleanup (S3-02 to S3-04).

Retain llama.cpp and current user-selected model/recommendation absent a separately justified approval. Validate the production prompt/task context/disputes, not just historical Ollama scores. Keep evaluation data synthetic and preserve historical outputs; verify comparison/resume provenance before new experiments.

Exit gate: measured RAM/dedicated-VRAM/unified-memory behavior and CPU/GPU/split selection, repeated lifecycle/pressure/cleanup evidence on available hardware, honest failures and scoped classification results. No invented numerical budget, fixed residency policy, accuracy claim or hardware guarantee. Unavailable hardware remains unverified.

### Stage 4 - Sessions, Applications And Limits

Implemented task/duration start gates (ECL-052/ECL-053), desktop monitoring/enforcement and optional independent recreational limits under D-01/D-02/D-03. UI redesign and distribution/signing decisions (D-05) were excluded. No recreational AI classifier or additional collection under browser consent was authorized.

Exit gate: agreed behavior/UX and minimal data/OS permissions are explicit, essential functionality/accessibility/recovery are preserved, backend decision authority remains intact, and feature regressions/updated architecture match the approved scope. No framework/service replacement is automatic.

### Stage 5 - Cross-Platform Compatibility And Acceptance

Validate Windows 11 with installed Chrome/native host, WebView2, tray/autostart, sleep/recovery, runtime and resource tests. Implement and validate macOS packaging, lifecycle, inference/monitoring/enforcement and browser integration, prioritizing Apple Silicon and the intended MacBook Neo minimum target. Identify/test real hardware before claiming compatibility.

Exit gate: platform-specific installation/browser/inference/resource/accessibility evidence, explicit supported versus unverified configurations, and recorded limitations. Additional browsers need separately scoped contracts and acceptance. Signing/publication/distribution choices remain D-05, not an assigned release.

### macOS

The application, monitoring of applications and the Metal runtime were added to Phase II. Open:

| Area | Missing |
| --- | --- |
| Real computer | Every check in [desktop acceptance](../tests/manual/desktop-acceptance.md#macos), first of all on 8 GB, the MacBook Neo minimum target |
| Unified memory | Measurements. Today the estimate counts it once |
| Distribution | Apple developer account, signature, notarization, disk image |
| Safari | An extension inside the application: Xcode, native code in Swift, signature |
| Intel | Not planned; the runtime is for Apple Silicon only |

### Browsers

Open: a run in Google Chrome, Brave, Opera and Vivaldi on real computers, and entries in the extension stores. Firefox keeps the extension permanently only with a signature by Mozilla.

## Post-Stabilization Priorities

These are candidate workstreams, not new binding requirements or implementation approval. Scope and acceptance criteria require a separate decision; preserve the current stack and privacy boundaries.

| Workstream | Proposed next step and boundary |
| --- | --- |
| UI/UX redesign and settings overhaul | Review information architecture, consent clarity, status and recovery flows before implementation; excluded from Phase II |
| Desktop classification | Improve task-relative judgments with the existing permitted program/name/title context; reduced accuracy is a classifier limitation, not failure of minimization. No additional sensors or data collection are authorized |
| macOS compatibility | Review the separately developed `feat/macos-port` implementation when available, then update documentation and perform native acceptance. This audit neither inspects that worktree nor claims its unfinished work is in `main` |
| Pilot testing | Define a consented test protocol and supported configurations after acceptance prerequisites; do not introduce telemetry or export browsing content |
| Specialized model distillation | Research feasibility, licensing, synthetic data and evaluation methodology before approving a training pipeline or changing the recommended model |
| Hardware acceleration | Measure existing CPU, CUDA, Vulkan and Metal paths first. NPU and Apple Neural Engine support are exploratory, not implemented backends or compatibility promises |

The immediate documentation baseline is the merged stabilization source, not the concurrent macOS port. Native browser/platform acceptance, resource-pressure measurements and accessibility checks remain necessary alongside any future workstream.

## Cross-Stage Rules

- Review portability, essential access, independent consent and data minimization in every stage, not just Stage 5. Keep shared logic OS-independent and isolate necessary OS implementations.
- Run relevant Windows/native checks earlier when fixes depend on them; Stage 5's comprehensive acceptance is not permission to defer all verification until the end.
- Record command, revision, environment, counts/skips and manual expected/observed outcomes. Mock/source/CI configuration evidence is not deployed acceptance.
- Preserve the canonical layout, shared agent configuration, all unrelated work and protected `design-journal/`. Do not clean worktrees or historical evaluation evidence as part of a feature stage.
- Resolve design decisions in requirements, then update architecture with approved source changes; do not create parallel authoritative specifications.

## Evidence And Remaining Acceptance

The [repository-validation report](../tests/manual/repository-validation.md) records a historical 323-check consolidation run versus a 332-test pre-consolidation baseline, with migration accounting. Neither is a current total. Preserve these files unchanged as history.

Execute and record [blocking](../tests/manual/blocking.md) and [desktop acceptance](../tests/manual/desktop-acceptance.md) on appropriate native environments. Requirements ECL-031/ECL-032/ECL-036/ECL-051 remain verification gaps; a corrected defect that appears again is a failure.

## Historical Provenance

The six original architecture specifications and accepted DNR rationale remain at Git `73f44f0`. The metadata side panel was removed in Phase II. Historical verification does not substitute for current native acceptance. No Web Store publication or future stage completion is evidenced here.
