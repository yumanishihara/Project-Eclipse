# Roadmap

## Baseline And Authority

The application/package/manifest development baseline remains **0.4.1**, with Chrome minimum **116**. No version change, release tag or publication is assigned by this roadmap. The native side-panel compatibility patch and desktop browser integration are present; their existence is not acceptance on Windows, Chrome, WebView2 or real GPUs.

[Requirements](requirements.md) is the single behavior/status/data/defect/decision register. Architecture describes source boundaries; this roadmap assigns sequence and verification gates, not duplicate specifications. Stage 1 was documentation-only. **The project owner authorized Stages 1-5 of Phase II on the `phase-ii` branch**, created from `main` at `70c653a362eba31289b84cc8303d4418b3fab248`; UI redesign, additional browsers, automatic updates and distribution stay excluded. Progress and evidence are recorded in [Phase II validation](../tests/manual/phase-ii-validation.md). Beyond that authorization, listing a feature or defect is not authorization to change code, permissions, dependencies, models or architecture. No arbitrary completion dates are imposed.

## Current Capability Map

| Capability | State on `phase-ii` |
| --- | --- |
| Canonical applications | One extension in `apps/chrome-extension/`; Rust/Tauri desktop in `apps/desktop/` |
| Standalone extension | Manual DNR blocking, independent seven-field metadata capture and read-only own-window panel; native acceptance open |
| Browser integration | Sessions, rules, local inference, disputes, tray and installer; the defects of Stage 1 are corrected with regression tests |
| Sessions | Declared and checked task, chosen duration, schedules that wait for a task |
| Applications and limits | Implemented on Windows, tested with a simulated desktop; acceptance on a real desktop open |
| Background operation | Rust logic runs without a window or web view; no separate system service |
| Platforms | Windows 11 x64 target with incomplete native acceptance; the core compiles and is tested on macOS, without a supported application there |

## Sequential Stages

Stages 1 to 5 were implemented on the `phase-ii` branch. The gates below stay as the reference for review. What could not be verified without hardware is listed in [Phase II validation](../tests/manual/phase-ii-validation.md#not-verified). UI redesign was excluded from Stage 4 by the owner.

### Stage 1 - Governance And Requirements Reconciliation

Scope: reconcile governance, privacy/consent/data contracts, intended session/recreation behavior, status vocabulary, platform intent, setup instructions and later-stage priorities. Preserve requirement IDs, protected files and historical evidence. No production/test implementation, dependency, version or configuration changes.

Exit gate: maintained documents distinguish implemented/partial/planned/unverified behavior, known defects and unresolved decisions; requirements own authoritative contracts; links/setup/manual expectations agree with source; final diff remains documentation-only. Stage 1 completion does not assert native acceptance or fix any recorded defect.

### Stage 2 - Core Stabilization

Suggested implementation order, subject to separate approval:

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

### Stage 4 - New Functionality And UI Redesign

Implement remaining approved requirements, including task/duration start gates (ECL-052/ECL-053), safe desktop monitoring/enforcement, optional independent recreational limits and the UI redesign. Resolve D-01/D-02/D-03/D-05 through scoped review before selecting mechanisms. Do not add a recreational AI classifier or collect new monitoring data under browser consent.

Exit gate: agreed behavior/UX and minimal data/OS permissions are explicit, essential functionality/accessibility/recovery are preserved, backend decision authority remains intact, and feature regressions/updated architecture match the approved scope. No framework/service replacement is automatic.

### Stage 5 - Cross-Platform Compatibility And Acceptance

Validate Windows 11 with installed Chrome/native host, WebView2, tray/autostart, sleep/recovery, runtime and resource tests. Implement and validate macOS packaging, lifecycle, inference/monitoring/enforcement and browser integration, prioritizing Apple Silicon and the intended MacBook Neo minimum target. Identify/test real hardware before claiming compatibility.

Exit gate: platform-specific installation/browser/inference/resource/accessibility evidence, explicit supported versus unverified configurations, and recorded limitations. Additional browsers need separately scoped contracts and acceptance. Signing/publication/distribution choices remain D-05, not an assigned release.

### Phase III - macOS

Not authorized or started. The review in Stage 5 found this remaining work:

| Area | Exists | Missing |
| --- | --- | --- |
| Decisions, sessions, limits, storage, protocol | Shared code, tests run on macOS in CI | |
| Applications | Interface `activity::Desktop`; names without `.app` | An implementation with the macOS workspace API, bundle identifiers, hiding instead of minimizing, Accessibility permission for titles |
| Browser connection | Unix socket and host manifest folder | Check with installed Chrome, signed host |
| Inference | CPU and device discovery through llama.cpp; unified memory counts once | Metal build of the runtime, choice of the layer count for unified memory, measurements |
| Processes | Watching process ends the runtime after a crash | Check on real hardware, app sleep |
| Shell | Tauri code without Windows calls outside marked places | Menu bar behavior, autostart, WebKit check, packaging, signing and notarization |
| Hardware | | Everything for Apple Silicon with 8 GB, including the MacBook Neo minimum target |

## Cross-Stage Rules

- Review portability, essential access, independent consent and data minimization in every stage, not just Stage 5. Keep shared logic OS-independent and isolate necessary OS implementations.
- Run relevant Windows/native checks earlier when fixes depend on them; Stage 5's comprehensive acceptance is not permission to defer all verification until the end.
- Record command, revision, environment, counts/skips and manual expected/observed outcomes. Mock/source/CI configuration evidence is not deployed acceptance.
- Preserve the canonical layout, shared agent configuration, all unrelated work and protected `design-journal/`. Do not clean worktrees or historical evaluation evidence as part of a feature stage.
- Resolve design decisions in requirements, then update architecture with approved source changes; do not create parallel authoritative specifications.

## Evidence And Remaining Acceptance

The [repository-validation report](../tests/manual/repository-validation.md) records a historical 323-check consolidation run versus a 332-test pre-consolidation baseline, with migration accounting. Neither is a current total. Preserve these files unchanged as history.

Execute and record [blocking](../tests/manual/blocking.md), [metadata](../tests/manual/metadata.md), [side-panel](../tests/manual/sidepanel.md) and [desktop acceptance](../tests/manual/desktop-acceptance.md) on appropriate native environments. Requirements ECL-031/ECL-032/ECL-033/ECL-036/ECL-051 remain verification gaps; a corrected defect that appears again is a failure.

## Historical Provenance

The six original architecture specifications and accepted DNR rationale remain at Git `73f44f0`. Earlier sampling designs were replaced by metadata-only panel capture; independently consented local assessment is distinct. Native panel implementation superseded its earlier future-only status. Historical verification does not substitute for current native acceptance. No Web Store publication or future stage completion is evidenced here.
