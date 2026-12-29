# Phase II Report

Branch `phase-ii`, based on `main` at `70c653a362eba31289b84cc8303d4418b3fab248`. Evidence and measurements: [validation record](phase-ii-validation.md). Checks for a real computer: [desktop acceptance](desktop-acceptance.md).

## Verdict

**Not ready to merge yet.** No known defect is open, and every automated suite passes. But nobody has used this version on a real Windows computer with Chrome, with a GPU or with the recommended model. See [before merging](#9-before-merging).

## 1. Stages

| Stage | Status | Main places |
| --- | --- | --- |
| 1 Baseline and decisions | Completed and verified | `docs/requirements.md` (D-01 to D-05), `tests/manual/phase-ii-validation.md` |
| 2 Core stabilization | Implemented but requires native validation (Chrome on Windows) | `apps/chrome-extension/assessment/`, `desktop/`; `apps/desktop/core/src/engine.rs`, `store.rs`, `cache.rs`, `ipc.rs`, `protocol.rs` |
| 3 Inference and memory | Implemented but requires hardware validation (GPU, real model) | `core/src/inference/`, `core/src/platform/` |
| 4 New functions | Implemented but requires native validation (real desktop) | `core/src/engine/start.rs`, `limits.rs`, `desktop.rs`; `usage.rs`, `activity.rs`, `platform/windows_desktop.rs`; `chrome-extension/desktop/activity.js`; `src-tauri/`, `ui/` |
| 5 Integration | Partially completed: automated validation, reviews and documents are done, the physical tests are not | `core/tests/`, `tests/integration/browser/`, `docs/` |

New for the user:

- A session needs a task and an end. AI checks whether the task is clear when the session starts; the user can always keep the task. Without AI the session starts and says so.
- A schedule without a task opens Eclipse and waits. It can always be skipped.
- With two separate permissions, Eclipse sees the program in front and its title, and minimizes programs that do not fit. It never closes one.
- Daily limits for websites and programs, without AI.
- Earlier tasks are suggested while typing and can be deleted together.
- Closing a window releases its web view; everything else continues.

## 2. Audit Findings

All were found by reading the source. "Reproduced" means that a test showed the wrong behavior before the correction or would show it now. None was reproduced on Windows with Chrome.

| Finding | Defect and cause | Correction | Regression coverage | Open |
| --- | --- | --- | --- | --- |
| S2-01 Privacy: hidden text (`page-content.js`) | Only the outer block was checked for visibility, and only 20 inputs for passwords | Each text is checked, unknown means hidden, any password field excludes the page, work is bounded | 32 ways of hiding, password and size cases in Chromium | Unusual websites |
| S2-02 Privacy: background pages (`content.js`, `worker.js`) | Visibility was checked once, before waiting | Tab, window and focus are checked around each wait | Worker tests, tab switch in Chromium | Window focus on Windows |
| S2-03 Disputes (`engine.rs`, `worker.js`) | A late answer was not compared with the present situation | Bound to revision, session, tasks, consent, page and entry | Nine changes, also ones that were undone | |
| S2-04 Enforcement (`enforcement.js`, `rules.rs`) | A failed rule change ended all later ones, no result was read back, and URL matching differed from Chrome | Alarm first, results compared completely, retries, honest status, one shared list of matching cases | Refused, lost and changed rules; Chrome's own rule engine | Chrome on Windows; alarms are not exact |
| S2-05 Persistence (`engine.rs`, `cache.rs`) | Changes were published although saving failed | Saved first or undone; ending a session works anyway and is saved later | Failing disk, backup file | |
| S2-06 Communication (`protocol.rs`, `framing.rs`, host) | The largest accepted blocklist did not fit into a message; unknown fields were dropped | Limits agree, every path validates | Largest list with 1000 entries and 100 limits | |
| S2-07 Task context (`prompt.rs`) | Ten titles, shortened without notice | At most ten current tasks, all complete, said in the application | Test of the full prompt | |
| S2-08 Cancellation | Ignoring an answer did not stop the work | Navigation, tab change, closing and timeouts cancel in the runtime | Host, engine and Chromium tests | |
| S2-09 Status | Reasons for not checking were lost | Shown once on the page, always in the popup | Extension tests | |
| S3-01 AI outside sessions | The gate did not cover every path | One gate in front of the model; running requests end with the session | See [borders of a session](phase-ii-validation.md#borders-of-a-focus-session) | |
| S3-02 GPU only (`manager.rs`) | Zero layers meant CPU | Refused; the start log must confirm the GPU | Simulated, and a CPU runtime that must fail | Real GPU |
| S3-03 GPU identity (`windows.rs`, `resources.rs`) | The largest GPU was measured, not the one in use | The device is found by name; equal names use the lower value | Simulated computers with several GPUs | Real computers with several GPUs |
| S3-04 Processes (`manager.rs`, `platform/`) | Repeated reading of the model, starts that could not be stopped, processes that could remain | Read once, stoppable, never two processes, ends with Eclipse on each system | Seven quick starts and stops with a real `llama-server`; Windows and macOS tests in CI | Crash on real computers |

Found during Phase II, not in the audit: leaving a tab after a navigation did not stop its check, and an answer that arrived out of view was lost (Stage 3). An update of Eclipse could meet a locked file, because the extension restarts the messaging host (Stage 4; found by reading, not reproduced).

## 3. Memory

**Phase II lowers the real peak only in one case**, when RAM is short on a processor with AMX. The largest savings were already in the base commit. On most PCs, Phase II helps because Eclipse now knows more precisely what the model needs, and because nothing runs twice or longer than necessary.

Already in the base commit, now measured:

| Setting | Reduces | Evidence |
| --- | --- | --- |
| No memory-mapped copy (`--load-mode`) | Peak while loading, active, steady | **Measured** 3068 instead of 5136 MiB on a processor with AMX |
| Two state checkpoints | Active, steady | **Measured** none would save 78 MiB more, but takes half as long again |
| Whole model on the GPU, including the embeddings | RAM in all states | **Estimated** about 640 MB of RAM remain |
| Model released after a session, no preloading | Idle | Tested; the process ends |

New in Phase II:

| Change | Cause it corrects | Reduces | Evidence |
| --- | --- | --- | --- |
| Need calculated from the model header | A fixed 896 MiB was added to every model, so AI refused to start although there was enough RAM | No memory. AI needs about 450 MiB less free RAM to start with the recommended model in the compact form | Calculated from measured values |
| `--no-repack` when RAM is short | The weights for faster calculation exist twice | Peak, active, steady | **Measured** 337 MiB less with AMX, nothing with AVX2 |
| Memory of the GPU in use | The largest GPU was measured | No memory; correct choice and pause | Simulated |
| No model use outside sessions, and starts that can be stopped | Some paths ignored the session; a second process could overlap | Idle, short peaks of two processes | Tested with a real runtime |
| Closed windows release their web view | Hidden windows stayed loaded | Idle | Windows CI: one web view with the window, none without it. The amount of memory was not measured |
| Model file and devices read once | Each start read them again | Computation, not peak | Tested |

- Measured on Linux with 4 threads, no GPU, and a file with the exact shape of Qwen3.5-4B Q4_K_M but random weights. With AVX2 the peak was 2728 MiB.
- Eclipse estimates RAM and dedicated GPU memory separately from the model header, the context and measured working memory, and shows what was estimated and what was measured.
- Context: stay with 2048. All prompts without page text fit into 561 tokens, a normal page needs about 743, ten long tasks 1113, a Japanese page 1668. Halving the context saves 32 MiB.
- Smaller batches and a quantized context were measured and rejected: at most 50 MiB for twice the time.
- GPU, dedicated and unified memory: **nothing measured**.

## 4. Production Inference

**The recommended model was not run.** Hugging Face cannot be reached from the environment, and there is no GPU. There are therefore no numbers for accuracy, wrong blocks, wrong allowances or real speed, and the older Ollama results do not replace them. This includes the new prompts for tasks and applications.

What was run: the complete production pipeline (`core/examples/pipeline.rs`) with a real `llama-server` b13735 and a tiny model with random weights, 40 cases, context 2048. This shows that prompt, grammar, timeout and decision work together, and nothing about quality.

To measure it, on a computer with the model, in `apps/desktop`:

```powershell
cargo run --release --locked -p eclipse-core --example pipeline -- --runtime "<folder>\llama-server.exe" --model "<file>.gguf" --backend gpu --output result.json ../../evaluations/test_cases.json
```

## 5. macOS

Phase III can proceed mainly by adding platform code. A rewrite is not necessary.

- Shared: decisions, sessions, schedules, limits, storage, protocol, inference control.
- Windows only: `platform/windows.rs`, `platform/windows_desktop.rs`, the installer, registry entries.
- Prepared: the interface `activity::Desktop`, program names without `.app`, a watching process that ends the runtime, memory that counts unified memory once.
- Missing: watching and hiding applications, Accessibility permission, a Metal build of the runtime, menu bar, packaging, signing, and every measurement. The full list is in the [roadmap](../../docs/roadmap.md#phase-iii---macos).
- Risk: an 8 GB Mac shares its memory between macOS, Chrome and the model, which needs about 3 GB. Whether that works is unknown.

## 6. Tests

| Suite | Where | Kind | Result |
| --- | --- | --- | --- |
| Extension: unit and contract tests (`npm test`) | Linux | Simulated Chrome | 413 passed |
| Rust core, unit | Linux | Unit | 94 passed |
| Rust engine (`tests/engine.rs`) | Linux | Simulated AI, desktop and disk errors | 54 passed |
| Rust connection (`tests/ipc.rs`) | Linux | Real local connection | 11 passed |
| Messaging host | Linux | Unit | 1 passed |
| Runtime (`tests/llama.rs`) | Linux | Real `llama-server`, random model, CPU | 4 passed |
| Browser: privacy, enforcement, windows, sessions | Linux, Chromium | Real extension, host and core, simulated AI | 11 + 24 + 13 + 4 passed |
| Browser with AI (`llama.test.mjs`) | Linux, Chromium | Everything real except the model | 1 passed |
| Evaluation scripts | Linux | Unit | 24 + 17 passed |
| `clippy` without warnings | Linux; for Windows including the Tauri application; for macOS without it | Compilation only | Passed |
| Windows CI, `231c349` | Windows | All Rust suites; includes naming, reading and minimizing a real window, and a real `llama-server` on the CPU | 94 + 54 + 11 + 1 passed, runtime 3 passed |
| macOS CI, `231c349` | macOS (Apple Silicon runner) | Rust suites without `llama-server` | 94 + 54 + 11 + 1 passed, runtime tests not executed |
| Installer CI, `9006da1` | Windows | Install, start, close the window, install over the running copy, uninstall | Passed |
| CUDA backend | CI | Compilation or stored result | Passed; never run on a GPU |

No test is skipped or failing locally. Tests that need a runtime end early and count as passed when none is configured; the results above are from runs with one.

Earlier failures in CI: the browser tests of the commits for Stages 2 to 5 failed on the runner. One cause was a real defect, corrected in Stage 3. The others were in the tests: one reached the internet (corrected in `1126617`), one read a field before the window had been updated (corrected in the last commit). Two macOS jobs got no computer from GitHub and did not run.

Not executed: everything under [Not verified](phase-ii-validation.md#not-verified).

## 7. Git

- New branch `phase-ii`, pushed. No pull request was opened, and nothing was merged. Older branches, `design-journal/`, `CLAUDE.md` and `evaluations/` are unchanged.
- No new dependency. Only features of the existing `windows` crate were added.

| Commit | Content |
| --- | --- |
| `c624cb6` | Phase II Stage 1: record baseline and design decisions |
| `221d9f1` | Phase II Stage 2: stabilize privacy, enforcement and persistence |
| `c9b18d4` | Phase II Stage 3: limit AI to sessions and make memory use predictable |
| `9006da1` | Phase II Stage 4: task gate, daily limits and application monitoring |
| `1126617` | Keep browser tests off the internet |
| `231c349` | Phase II Stage 5: session-boundary tests and reconciled documentation |

Review one commit after the other. Start with the decisions D-01 to D-04 in `docs/requirements.md`, then `core/src/engine.rs` and `core/src/engine/`.

```bash
git fetch origin phase-ii && git log --stat 70c653a..origin/phase-ii
```

## 8. Physical Tests

[Windows 11 and Apple Silicon checklists](desktop-acceptance.md).

## 9. Before Merging

These parts of the Windows checklist are required, about one to two hours:

1. **Installation**: install, connect Chrome, install again with Chrome open.
2. **Browser**: block, cover, switch tabs, end `eclipse-desktop.exe` and see that blocking is released.
3. **Sessions**: a schedule without a task, with Task Manager and settings still usable; skip; quit.
4. **Applications**: minimize a program with unsaved text, and restore it several times.
5. **Limits**: one website and one program with 2 minutes.
6. **Model**: load the real model, on the CPU and on the GPU, note RAM and GPU memory, and see the process end after the session.
7. The accuracy run above. If the new task check rejects many good tasks, its prompt needs work.

After merging: several GPUs, Store applications, Narrator, sleep across a schedule, and memory pressure.

Risks: a small model may misjudge applications by their short titles; the list of protected programs is certainly incomplete; the installer is not signed.

Not part of Phase II: visual redesign, other browsers, automatic updates, signing and distribution, and the macOS application.
