# Phase II Report

Branch `phase-ii`, based on `main` at `70c653a362eba31289b84cc8303d4418b3fab248`. Evidence and measurements: [validation record](phase-ii-validation.md). Checks for a real computer: [desktop acceptance](desktop-acceptance.md).

## Verdict

**Not ready to merge yet.** No known defect is open, and every automated suite passes. But nobody has used this version on a real Windows computer or Mac, with Chrome, with a GPU or with the recommended model. See [before merging](#9-before-merging).

## 1. Stages

| Stage | Status | Main places |
| --- | --- | --- |
| 1 Baseline and decisions | Completed and verified | `docs/requirements.md` (D-01 to D-05), `tests/manual/phase-ii-validation.md` |
| 2 Core stabilization | Implemented but requires native validation (Chrome on Windows) | `apps/chrome-extension/assessment/`, `desktop/`; `apps/desktop/core/src/engine.rs`, `store.rs`, `cache.rs`, `ipc.rs`, `protocol.rs` |
| 3 Inference and memory | Implemented but requires hardware validation (GPU, real model) | `core/src/inference/`, `core/src/platform/` |
| 4 New functions | Implemented but requires native validation (real desktop) | `core/src/engine/start.rs`, `limits.rs`, `desktop.rs`; `usage.rs`, `activity.rs`, `platform/windows_desktop.rs`; `chrome-extension/desktop/activity.js`; `src-tauri/`, `ui/` |
| Completion | Implemented; private browsing, history and extension verified by automation, the rest needs real computers | [Below](#completion-of-the-requirements) |
| 5 Integration | Partially completed: automated validation, reviews and documents are done, the physical tests are not | `core/tests/`, `tests/integration/browser/`, `docs/` |

New for the user:

- A session needs a task and an end. AI checks whether the task is clear when the session starts; the user can always keep the task. Without AI the session starts and says so.
- A schedule without a task opens Eclipse and waits. It can always be skipped.
- With two separate permissions, Eclipse sees the program in front and its title, and minimizes programs that do not fit. It never closes one.
- Daily limits for websites and programs, without AI.
- Earlier tasks are suggested while typing and can be deleted together.
- Closing a window releases its web view; everything else continues.

### Completion of the Requirements

After Stage 5 the owner asked for more. The status of each of the 13 issues, before and after, is in the [audit](phase-ii-validation.md#audit).

- **Private browsing** follows the same rules once the user allows the extension there. No decision about such a page is kept anywhere (ECL-065, D-06).
- **Extension**: the side panel is gone, and the desktop application decides about all blocking (D-07). DNR stays as the tool of the browser, because covering a page from a script would let the request reach the website.
- **Browsers**: one extension for Chrome, Edge, Brave, Opera, Vivaldi and Firefox, found and connected by Eclipse. [What was run where](phase-ii-validation.md#browsers). Safari is blocked by the need for a signed application with native code.
- **Missing extension**: such a browser is minimized during a session, never closed (D-08).
- **macOS**: an unsigned application with monitoring of applications and Metal.
- **Models**: five evaluated models can be downloaded, with a statement whether they fit the computer (D-09).
- **Task history** with better search, summaries and exceptions per task (D-10).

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
| Whole model on the GPU, including the embeddings | RAM in all states | **Measured** on a software GPU: 502 MiB less RAM and the same GPU memory. A user reported about 530 MB for everything a session adds |
| Model released after a session, no preloading | Idle | Tested; the process ends |

New in Phase II:

| Change | Cause it corrects | Reduces | Evidence |
| --- | --- | --- | --- |
| Need calculated from the model header | A fixed 896 MiB was added to every model, so AI refused to start although there was enough RAM | No memory. AI needs about 450 MiB less free RAM to start with the recommended model in the compact form | Calculated from measured values |
| `--no-repack` when RAM is short | The weights for faster calculation exist twice | Peak, active, steady | **Measured** 337 MiB less with AMX, nothing with AVX2 |
| Memory of the GPU in use | The largest GPU was measured | No memory; correct choice and pause | Simulated |
| No model use outside sessions, and starts that can be stopped | Some paths ignored the session; a second process could overlap | Idle, short peaks of two processes | Tested with a real runtime |
| The reserve for a start on a dedicated GPU is the one that applies while it runs | 1408 MB had to be free, although 1024 MB are enough | No memory. AI starts with 384 MB less free RAM | Calculated from measured values; [details](phase-ii-validation.md#memory-with-a-dedicated-gpu) |
| Unused GPU interfaces are hidden from the runtime | Their drivers were loaded, and CUDA created a context even for the CPU | Loading, active, steady | **Measured** 64 MiB on Linux; not measured on Windows |
| The embeddings count once for GPU memory | They were counted twice | No memory. The whole model fits with 515 MB less free GPU memory | **Measured** size of the weights on the GPU |
| Closed windows release their web view | Hidden windows stayed loaded | Idle | Windows CI: one web view with the window, none without it. The amount of memory was not measured |
| Model file and devices read once | Each start read them again | Computation, not peak | Tested |

- Measured on Linux with 4 threads, no GPU, and a file with the exact shape of Qwen3.5-4B Q4_K_M but random weights. With AVX2 the peak was 2728 MiB.
- Eclipse estimates RAM and dedicated GPU memory separately from the model header, the context and measured working memory, and shows what was estimated and what was measured.
- Context: stay with 2048. All prompts without page text fit into 561 tokens, a normal page needs about 743, ten long tasks 1113, a Japanese page 1668. Halving the context saves 32 MiB.
- Smaller batches and a quantized context were measured and rejected: at most 50 MiB for twice the time.
- Dedicated GPU memory: measured with a software GPU only. Real drivers and unified memory: **nothing measured**. The Metal GPU of a virtual Mac was used with a tiny model, which says nothing about memory.

## 4. Production Inference

**The recommended model was run on the CPU** after its complete download by Eclipse: 164 of 166 decisions to block or allow were right in the existing cases (159 exact labels), and 44 of 46 in new cases for tasks, applications and pages with text (43 exact labels). One page was blocked wrongly and three pages or applications were allowed wrongly. No check exceeded 20 s, but the longest took 18.6 s, so a slow processor can. The [validation record](phase-ii-validation.md#production-pipeline) has the numbers and limits. Nothing was run on a real GPU.

To repeat it, on a computer with the model, in `apps/desktop`:

```powershell
cargo run --release --locked -p eclipse-core --example pipeline -- --runtime "<folder>\llama-server.exe" --model "<file>.gguf" --backend gpu --output result.json ../../evaluations/test_cases.json
```

## 5. macOS

The application can be built for Apple Silicon and starts on a virtual Mac in CI. It observes the application in front, hides it or minimizes its window, and runs llama.cpp with Metal. It is not signed. Open work is in the [roadmap](../../docs/roadmap.md#macos).

Risk: an 8 GB Mac shares its memory between macOS, the browser and the model, which needs about 3.6 GB. Whether that works is unknown.

## 6. Tests

State of `0a2edd1`. Edge, the evaluation scripts and `clippy` for Windows and macOS from Linux ran at `e959f33`:

| Suite | Where | Kind | Result |
| --- | --- | --- | --- |
| Extension and interface, unit and contract tests (`npm test`) | Linux | Simulated browser | 185 passed. The 413 of Stage 5 included the tests of the removed side panel and its data |
| Rust core, unit | Linux | Unit | 103 passed |
| Rust engine (`tests/engine.rs`) | Linux | Simulated AI, desktop and disk errors | 69 passed |
| Rust connection (`tests/ipc.rs`) | Linux | Real local connection | 12 passed |
| Model downloads (`tests/library.rs`) | Linux | Local server; Hugging Face on request | 6 passed, also with Hugging Face |
| Messaging host | Linux | Unit | 1 passed |
| Runtime (`tests/llama.rs`) | Linux | Real `llama-server`, random model, CPU | 5 passed |
| Browser: privacy, enforcement, private windows, sessions, windows of Eclipse | Linux, Chromium | Real extension, host and core, simulated AI | 10 + 25 + 16 + 4 + 18 passed |
| Browser with AI (`llama.test.mjs`) | Linux, Chromium | Everything real except the model | 1 passed |
| Enforcement and private windows | Linux, Microsoft Edge | The same | 25 + 16 passed |
| Firefox | Linux | The same | 6 passed |
| Evaluation scripts | Linux | Unit | 24 passed; CPU-only: 16 or 17 of 17, see below |
| `clippy` without warnings | Linux; for Windows including the application; for macOS without it | Compilation only | Passed |
| Linux CI, `0a2edd1` | Ubuntu runner | All suites above except Edge, evaluation scripts and real runtime | Passed, including Firefox |
| Windows CI, `0a2edd1` | Windows runner | Rust suites, a real window, and a real `llama-server` on the CPU | 103 + 69 + 12 + 6 + 4 + 1 passed, runtime 4 passed |
| Installer CI, `0a2edd1` | Windows runner | Install, registration for Chrome, Edge and Firefox, start, close the window, install over the running copy, uninstall | Passed. One web view with the window, none without |
| macOS CI, `0a2edd1` | Virtual Mac, Apple Silicon | Rust suites, a real application hidden and brought back, building and starting the application, `llama-server` with Metal and the random model | 103 + 69 + 12 + 6 + 4 + 1 passed, runtime 4 passed on GPU and CPU |

CI found these errors, all corrected: the settings could save half of what was being typed, or lose it, while the window was drawn again; the CPU library of macOS was listed as a GPU; the application for macOS could not be built with Node 24. Three failures were in the tests themselves, which did not wait long enough or waited without end.

`test_low_memory_during_a_run_unloads_and_keeps_results` of `evaluations/cpu-only` fails in most runs on this computer and passes in others. Neither the script nor the test was changed in Phase II, and the application does not use them. The cause was not examined.

Tests that need a runtime, Firefox or Hugging Face end early if it is not configured. The results above are from runs with them.

Not executed: everything under [Not verified](phase-ii-validation.md#not-verified).

## 7. Git

- New branch `phase-ii`, pushed. No pull request was opened, and nothing was merged. Older branches, `design-journal/`, `CLAUDE.md` and `evaluations/` are unchanged.
- New dependencies for the completion: the `objc2` crates, for macOS only. Of existing ones, further features are used: `windows`, `reqwest` (TLS of the system, for downloads) and `sysinfo` (free disk space).
- `95b4c3d` contained build output by mistake (712 files, 318 MiB). `afa5edf` removes it, but the history keeps it, so a clone is larger. Removing it completely would rewrite history and is the decision of the owner.

| Commit | Content |
| --- | --- |
| `c624cb6` | Phase II Stage 1: record baseline and design decisions |
| `221d9f1` | Phase II Stage 2: stabilize privacy, enforcement and persistence |
| `c9b18d4` | Phase II Stage 3: limit AI to sessions and make memory use predictable |
| `9006da1` | Phase II Stage 4: task gate, daily limits and application monitoring |
| `1126617` | Keep browser tests off the internet |
| `231c349` | Phase II Stage 5: session-boundary tests and reconciled documentation |
| `beb9c67` | Add the Phase II report and fix a race in a browser test |
| `95b4c3d` | Cover Incognito windows without ever keeping a decision about them |
| `afa5edf` | Remove build output that was committed by mistake |
| `275bf77` | Remove the side panel and move blocking to the desktop policy |
| `2d75a82` | Cover several browsers and watch their extensions |
| `1e0e0e5` | Cover applications on macOS |
| `84bf35c` | Download evaluated models and say which suit the computer |
| `e837147` | Keep a useful history of tasks |
| `e25d253` | Keep a closed page from stopping the browser tests |
| `e959f33` | Use the real sizes of the models and check more of the installer |
| `2c61da2` | Describe the completed Phase II |
| `898c82b` | Save what is typed while the settings are drawn again |
| `48465a6` | Copy the libraries for macOS without cpSync |
| `e853ce2` | Draw the newest state last, and let UI tests wait for it |
| `0a2edd1` | Do not take the CPU library of macOS for a GPU |

Review one commit after the other. Start with the decisions D-01 to D-04 in `docs/requirements.md`, then `core/src/engine.rs` and `core/src/engine/`.

```bash
git fetch origin phase-ii && git log --stat 70c653a..origin/phase-ii
```

## 8. Physical Tests

[Windows 11 and macOS checklists](desktop-acceptance.md).

## 9. Before Merging

These parts of the Windows checklist are required, about one to two hours:

1. **Installation**: install, connect Chrome, install again with Chrome open.
2. **Browser**: block, cover, switch tabs, end `eclipse-desktop.exe` and see that blocking is released.
3. **Sessions**: a schedule without a task, with Task Manager and settings still usable; skip; quit.
4. **Applications**: minimize a program with unsaved text, and restore it several times.
5. **Limits**: one website and one program with 2 minutes.
6. **Private browsing and connection**: one blocked page in an Incognito window with and without the permission; turn the extension off during a session, see the browser minimized, and set it up again.
7. **Model**: download the recommended model in Eclipse, load it, on the CPU and on the GPU, note RAM and GPU memory, and see the process end after the session.
8. **Speed**: note how long the first check of a long page takes on the CPU. Above 20 s, the page stays open without a decision.

After merging: the other browsers, the macOS application, several GPUs, Store applications, Narrator, sleep across a schedule, and memory pressure.

Risks: a small model may misjudge applications by their short titles; the list of protected programs is certainly incomplete; the installer is not signed.

Not part of Phase II: visual redesign, automatic updates, Safari, signing and distribution.
