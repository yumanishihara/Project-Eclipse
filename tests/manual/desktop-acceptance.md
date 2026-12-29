# Desktop Acceptance on Windows

These checks require Windows 11 x64, Chrome and, for part 4, an explicitly authorized local model run. No completed native acceptance is recorded here. Use a disposable Chrome profile and synthetic tasks/pages/explanations only. Record date, application revision/version, OS/browser/runtime/model/device, relevant settings, expected/observed result and pass/fail/not-run/blocked for each case. Stage 1 updates procedures only; no unchecked item is evidence of success.

Requirements and defect IDs refer to the [canonical register](../../docs/requirements.md). Known defects must be recorded as failures/blocked cases, not silently converted to acceptable behavior. No resource-heavy run/model download is part of Stage 1. Do not attach real browsing content to diagnostics.

## 1. Installation

- [ ] The installer runs without administrator rights. The SmartScreen warning is as described in the [guide](../../docs/desktop-guide.md).
- [ ] The first start asks for permission to read pages. Both answers work.
- [ ] After loading the extension folder, Eclipse shows **Chrome connected** within 30 seconds.
- [ ] Installing again over a running Eclipse and Chrome keeps the settings and reconnects.

## 2. Window and Tray

- [ ] Closing the window keeps the tray icon. Clicking it opens the window again.
- [ ] Starting Eclipse a second time shows the existing window.
- [ ] **Quit Eclipse** ends the desktop/runtime processes and releases desktop-owned rules/overlays. Independent popup blocking (IDs 1-5) is unchanged. Record release/process-cleanup failures (S2-04/S3-04).
- [ ] Autostart starts Eclipse in the tray after signing in again.
- [ ] Both windows are usable at 100% and 200% scaling, in light and dark mode, with the keyboard, and with Narrator.
- [ ] The file dialog and the folder and website buttons open the right place.

## 3. Blocking

- [ ] With popup blocking OFF and **Also block outside sessions** OFF, a desktop blocklist fixture redirects during the session; after its end/release, re-enter the destination and verify a new load succeeds. No automatic original-page restoration is expected.
- [ ] Separately enable popup blocking, then quit/end the desktop session: manual rules remain. Separately test **Also block outside sessions**: deterministic blocking may continue without a session but must not start AI classification.
- [ ] Changes of the blocklist apply without a restart.
- [ ] On synthetic SPA video-like fixtures removed from the blocklist, test route changes, eligible late title changes, full screen and mini-player-like presentation. Same-address title checks currently have bounded reruns; do not claim every video/content change is detected. Record same-address/no-title limitations.
- [ ] With metadata extraction OFF, test synthetic privacy-listed, login/password and private-window surfaces: no assessment content. This is not a promise that independently enabled metadata skips ordinary sensitive sites. Never use a real mailbox for acceptance.
- [ ] End `eclipse-desktop.exe` in Task Manager: record overlay clearing, child-process cleanup, logical lease expiry and actual DNR removal/new-navigation outcome separately. Source uses session end/a 30-minute logical lease with one-minute alarms; no hard observed deadline is established. Test restart before/after session end and worker/browser restart separately. S2-04 failures are not passes.
- [ ] In separately prepared disposable fault instrumentation, fail desktop DNR read/update/verification and policy-copy writes; verify autonomous retry/release, canonical action/conditions and honest status. Test path boundaries, separators, ports and subdomains against Rust decisions. No production fault flag is provided.
- [ ] Sleep and wake up during a session, and across its end.
- [ ] A schedule starts and ends at the right time.

## Session And Privacy Regressions

- [ ] Record current taskless/manual/open-ended and scheduled starts as incomplete ECL-052/ECL-053 behavior. The future mandatory task/duration gate is a Stage 4 acceptance target, not an implemented test expectation. Review essential OS access, accessibility and stop/recovery before approving its mechanism.
- [ ] Test metadata and page-reading consent independently with synthetic pages: metadata OFF produces no snapshots but does not disable separately authorized assessment; assessment OFF prevents its content collection but does not disable opted-in metadata. Neither grants desktop-monitoring consent.
- [ ] Test session end, expiry, consent OFF, task/policy changes and tab hiding while preflight/content settling/inference is pending. No newly unauthorized collection, continuing classification or stale effect is acceptable. Record S2-02/S2-08/S3-01 gaps, including outside-session inference rather than only whether an overlay disappears.
- [ ] Test CSS-hidden descendants, editable/form content, unavailable visibility APIs, a visible password input after many hidden ones, and large/deep synthetic DOMs. No excluded text/input values may enter assessment. S2-01 is not fixed by Stage 1.
- [ ] Delay ordinary/dispute responses across route/document/task/session/consent/policy changes, including A-B-A. Verify originating activity binding and no stale overrides (S2-03).
- [ ] Using a disposable data directory and fault harness, verify save/cache-deletion failures report durable outcomes and recover across restart (S2-05). Test maximum accepted policy size/schema and effective task context (S2-06/S2-07).

## 4. Real Model

- [ ] Qwen3.5-4B `Q4_K_M` loads. Note the backend shown, the loading time and the memory used.
- [ ] On available GPU hardware, compare the reported backend/device with llama.cpp offload diagnostics and per-process GPU counters. Record full versus split placement and reasons for fallback; requested GPU status alone is not proof of GPU inference.
- [ ] Measure loading/steady/idle/unloaded system RAM and dedicated VRAM separately, with model/context/settings and other workloads recorded. Shared/unified memory is ordinary RAM, not a second capacity budget. No fixed minimum free-memory amount or successful load is assumed.
- [ ] End a session and observe the configured idle-unload delay (source default 60 seconds), actual child exit and resource release. Repeat five sessions; record growth/variance rather than asserting zero change. Stage 3 may change residency only after measurement.
- [ ] On an appropriate disposable/no-GPU configuration, **GPU only** must not silently run CPU-only; **Automatic** may fall back if resources permit. Include advanced zero layers (known S3-02), unavailable offload confirmation and multi-GPU device/sample identity (S3-03). Do not disable essential display hardware to perform this check.
- [ ] Under a safe, reversible synthetic memory-pressure workload, record pause/recovery and effects on the rest of the system. Do not intentionally exhaust memory or close/change unrelated programs. GPU/CPU/unified-memory paths need separate evidence.
- [ ] Ten pages that fit a task and ten that do not: note every label and the time per page.
- [ ] A sensible explanation is accepted and a meaningless one is rejected.
- [ ] Compare task-relevant/irrelevant synthetic pages with/without instruction-like text and record label/false-block changes. Treat results as model evaluation, not proof of immunity to prompt injection; the model must not gain authority to change policy or run commands.
- [ ] **CPU only** works. With a memory-heavy program, AI pauses and resumes later.
- [ ] End `llama-server.exe` in Task Manager: the page stays open and AI recovers.
- [ ] A text file renamed to `.gguf` is refused with a clear message.

- [ ] During slow discovery/loading and repeated runtime crashes, test cancel/quit/opt-out and observe bounded completion, child PID termination and honest failure messages. Idle/failed states must not repeatedly inspect the model unnecessarily; measure rather than infer S3-04 resolution.

## 5. Removal

- [ ] Uninstalling removes the program folder, the autostart entry and the messaging host registration.
- [ ] Data is deleted only if chosen.

## What Automated Tests Cover

The browser suite is designed to run extension/host/headless-engine workflows in Chromium, normally with a simulated classifier; UI tests substitute Tauri invocation. Rust Windows tests cover named-pipe mechanisms. CI configures Windows CPU runtime tests with a random Qwen-architecture model, CUDA-library loading and installer smoke checks. This describes coverage/configuration, not a newly executed result. It does not establish the installed Google Chrome-to-host path, WebView2/tray behavior, real GPU pressure/cleanup or production-model accuracy. Existing real-runtime tests can skip without configured files; record skips explicitly.

## Future Platform Acceptance

Stage 5 must provide native macOS/Apple Silicon installation, browser/native registration, WebKit UI, lifecycle/child cleanup, inference and unified-memory evidence, including the intended MacBook Neo minimum target on identified hardware. No macOS result is established by Unix test code. Windows checks should also run during earlier relevant stabilization work, not wait exclusively for Stage 5. Recreational limits and desktop-monitoring acceptance require D-02/D-03 decisions first; no mechanism or additional data permission is implied by this checklist.
