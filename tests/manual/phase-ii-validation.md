# Phase II Validation Record

Evidence for the Phase II stages on the `phase-ii` branch. The base commit is `70c653a362eba31289b84cc8303d4418b3fab248` on `main`, which contains the Stage 1 documentation audit (11 files). Only results that were observed are recorded here. Procedures for a physical computer are in [desktop acceptance](desktop-acceptance.md).

## Environment

Linux x86_64 container with 4 cores, 15 GB RAM and no GPU; Rust 1.100.1; Node.js 22.24.0; Chromium from Playwright. There is no Windows or macOS computer, no Chrome Stable, no Qwen3.5-4B file and no access to huggingface.co.

## Baseline Before Phase II Changes

| Check | Result |
| --- | --- |
| `npm test` | 395 passed, 0 failed, 0 skipped |
| `cargo test --locked -p eclipse-core -p eclipse-native-host --features eclipse-core/mock-provider` | 102 passed, 0 failed; three of them (`core/tests/llama.rs`) return early without a runtime and therefore prove nothing |
| `npm run test:browser` | 33 passed, 0 failed, 1 skipped (needs a model) |
| `python3 evaluations/test_evaluate_models.py` and `evaluations/cpu-only/test_evaluate_cpu.py` | 24 and 17 passed |
| `cargo fmt --all --check`, `cargo clippy ... -D warnings` for `eclipse-core` and `eclipse-native-host` | clean |
| `cargo check` of the same crates for `x86_64-pc-windows-msvc` and `aarch64-apple-darwin` | compiles; not executed |
| `npm run ui:build` | succeeds |

Not run for the baseline: the Tauri shell (WebKitGTK was missing), anything on real Windows, macOS, Chrome, GPU hardware or with the real model.

## Stage 2: Core Stabilization

| Finding | Regression coverage |
| --- | --- |
| S2-01 hidden text | `privacy.test.mjs`: 32 ways to hide text inside visible blocks, a missing `checkVisibility`, password fields, size and depth limits |
| S2-02 inactive tabs, S2-08 cancellation | `assessment-worker.test.mjs` (tab, window, closed); `privacy.test.mjs` (tab switch with a hanging model); `ipc.rs::a_cancelled_assessment_stops_at_once` |
| S2-03 disputes | `engine.rs::an_answer_to_a_dispute_never_applies_to_a_new_situation` (nine changes, including changes that are undone), `a_dispute_needs_consent_and_ai`; worker test for route, document, policy and connection |
| S2-04 blocklist rules | `desktop-enforcement.test.mjs`: refused and lost updates, limited retries, alarm before the first rule, repair of changed rules, invalid and outdated policies |
| S2-05 persistence | `engine.rs` and `store.rs`/`cache.rs` with writes that fail; deletions also reach the backup file |
| S2-06 limits | `the_largest_blocklist_fits_into_one_message` (1000 entries of 300 characters), unknown fields, identifiers in use, offline `open_app` |
| S2-07 tasks | `every_current_task_reaches_the_model_completely`, `tasks_from_an_earlier_version_are_set_aside_instead_of_ignored` |
| S2-09 status | connection states, `ECLIPSE_PAGE_STATE`, one announcement for each reason |
| URL parity | `tests/fixtures/url-matching.json` is used by Rust, the extension and Chrome's own rule engine (`testMatchOutcome`) |
| Incognito windows | `incognito.test.mjs` with real windows and the real switch in `chrome://extensions`; `engine.rs` and `ipc.rs` for storage, memory and messages; `llama.rs` for the prompt state of a real `llama-server` |

Results in the container described above: `npm test` 407 passed; Rust 118 passed (three of them return early without a runtime); `npm run test:browser` 44 passed, 1 skipped (needs a model); `cargo fmt`, `cargo clippy -D warnings` clean; Windows and macOS targets compile.

Limits: Chromium runs headless, so focus changes between real windows and other applications were tested with a simulated browser only. Chrome's rules cannot express "any port" for an entry with a path; the overlay covers such pages after they load.

## Stage 3: Inference and Memory

| Finding | Regression coverage |
| --- | --- |
| S3-01 use outside sessions | `manager.rs::nothing_is_classified_without_a_session`; `engine.rs::ai_is_used_during_focus_sessions_only`, `answers_after_the_end_of_a_session_are_dropped` |
| S3-02 GPU only | `gpu_only_with_zero_layers_is_a_contradiction_and_not_the_cpu`, start-log tests in `llama.rs`, `the_gpu_is_used_if_there_is_one` with a real runtime |
| S3-03 device identity | `gpus_are_recognized_by_name`, `only_the_memory_of_the_gpu_in_use_counts` (integrated and two dedicated GPUs, simulated) |
| S3-04 processes | `interrupted_starts_leave_no_process` with a real runtime: seven quick starts and stops, never two copies; watcher test for macOS; `looking_for_gpus_can_be_interrupted` |
| Repeated inspection | `an_unchanged_file_is_read_once`, `the_model_file_is_not_read_again_and_again` |

### Measured Memory

**Measured**, but not with the recommended model file: Hugging Face is not reachable from the container. A model with the exact layers, sizes and quantization of Qwen3.5-4B Q4_K_M (2386 MiB) and random weights was used, because memory and speed depend on the shape and not on the values. Linux, 4 threads, CPU only, llama.cpp b13735, context 2048. Peak resident memory of `llama-server`; seconds for a further request of about 460 tokens.

| Setting, processor with AMX | Peak MiB | Seconds |
| --- | --- | --- |
| Current (`dio`, batch 512) | 3068 | 3.75 |
| Default of llama.cpp (`mmap`) | 5136 | 3.95 |
| `--no-repack` | 2731 | 3.6 |
| No context checkpoints | 2990 | 5.7 |
| Batch 256 | 3062 | 6.6 |
| Context 1024, batch 128 | 3016 | 7.9 |
| Context quantized to 8 bits, batch 128 | 3021 | 7.0 |

With AVX2 only (the usual case on PCs) the peak was 2728 MiB with and 2726 MiB without rearranged weights. Loading took 3 to 5 s. A first request with a new prompt of 458 tokens took 10 s there, a further one of 409 tokens 4 s.

**Reported by llama.cpp**: context 64 MiB (32 MiB for 1024 tokens), recurrent state 50 MiB, computing 63 MiB.

**Estimated, not measured**: unified memory and a model shared between GPU and CPU. For the whole model on a dedicated GPU see the next section.

### Memory with a Dedicated GPU

Measured by the project owner on a Windows 11 laptop with 8 GB of dedicated GPU memory and Qwen3.5-4B Q4_K_M, all processes of Eclipse together:

| State | RAM, about |
| --- | --- |
| Without the model | 250 MB |
| Peak while the model loads | 800 to 850 MB |
| Checking websites on the GPU | 350 MB |

Loading therefore adds 600 MB at most, and most of it is given back. An earlier, single reading during checks was 780 MB.

| Free RAM needed to load the whole model onto a dedicated GPU | MB |
| --- | --- |
| First: 640 for the runtime, 768 in reserve | 1408 |
| Later: 640 and 384. Never tested on a real computer | 1024 |
| Now, by decision of the owner: no reserve, and no limit afterwards | 600 |

**Not measured by the project: the application with CUDA or a real Vulkan driver.** The container has no GPU. The parts below come from three sources.

1. *Software GPU*: the official Vulkan build of b13735 on Linux with the real model file, options of the application, and Mesa's llvmpipe, whose "GPU memory" is a separate kind of memory in the process. Its limit for one buffer was reported as 4 GiB, as real drivers do; with its own limit of 128 MiB, llama.cpp calculates with the embeddings on the CPU and needs 515 MiB more RAM. This shows what llama.cpp itself puts into RAM and GPU memory. It says nothing about a real driver or about speed.
2. *CPU*: the same file without GPU drivers.
3. *Historical*: Ollama's `llama-server` with CUDA on an RTX 5050 Laptop GPU, 4096 tokens, embeddings in RAM (`evaluations/results/qwen3.5-4b`).

| RAM of `llama-server`, whole model on the GPU | MiB | Source | Necessary |
| --- | --- | --- | --- |
| Program, vocabulary, request handling | about 110 | 2 | yes |
| Two copies of the model state | 100 | 1, 2 | yes, for speed: with one, the end of each page replaces the instructions, which are then read again |
| Buffers for transfers and results | 13 | 1 | yes |
| Weights, context, embeddings | 0 | 1 | |
| Extra peak while loading | 0 | 1 | |
| GPU driver and CUDA | about 300 to 360 | 3 | mostly; the drivers of unused interfaces are not |
| Needed to load, as decided | 600 | | |

From source 3, without the 552 MiB of host buffers that Eclipse keeps on the GPU: 491 MiB at the end of loading, 584 MiB after the first request. It then rose to 870 MiB during 60 cases. Ollama keeps more state copies than the two of Eclipse, which would explain it, but this was not checked. The 600 MB rest on the measurements of one computer with one model. Other drivers or larger models may need more; llama.cpp then takes it from the page file or reports that memory was refused.

GPU memory reported by llama.cpp: weights 2603.5 MiB with the embeddings once, context 64, state 50, calculating 58. Eclipse counted the embeddings twice (515 MiB); that is corrected. The new estimate is 3446 MiB. With the 742 MiB that CUDA took besides the buffers in source 3, the need is about 3517 MiB; the separate margin of 768 MiB covers the difference.

| Loading the whole model, source 1 | RAM at the end | Peak above it | GPU memory for weights |
| --- | --- | --- | --- |
| Current: `--load-mode none`, embeddings on the GPU | 303 | 0 | 2603.5 |
| `dio` | 304 | 5 | 2603.5 |
| `mmap` | 303 | 2364 | 2603.5 |
| `none`, embeddings where llama.cpp puts them | 805 | 0 | 2603.5 |

So the earlier options still work, and there are no staging buffers left to reduce: llama.cpp uses four of 1 MiB.

**Unused GPU interfaces.** llama.cpp loads every GPU backend and asks each for its memory, which with CUDA creates a context, also for the CPU. A start now hides the interfaces it does not use. On the CPU here, with the Vulkan drivers of Mesa, this was 2991 instead of 3055 MiB. The saving on Windows is **not measured**.

**Stability.** 166 checks in a row with the real model on the CPU: 3662 MiB after loading, 3664 at the end. Twelve requests with the tiny model on the software GPU: constant, except for one step when a longer prompt needed further shaders.

**Accuracy.** Prompts and options that influence answers did not change. The 166 cases of `test_cases.json`, `supplemental_test_cases.json` and `political_test_cases.json` gave the same totals as before on the CPU: 164 right decisions, 159 exact labels, 1 wrongly blocked, 1 wrongly allowed, no failure, median 4.7 s, longest 8.9 s.

[Desktop acceptance](desktop-acceptance.md#memory-with-a-dedicated-gpu) has the steps that are still needed on a real GPU, with a program that measures each state.

### Context Length

Prompts of the application, counted with the tokenizer of Qwen3.5. The model adds 1 token of output.

| Prompt | Tokens |
| --- | --- |
| Instructions alone | 396 |
| 166 evaluation cases without page text | median 528, at most 561 |
| Page with 1000 characters of text | 743 |
| Two tasks, 1000 characters and a dispute | 959 |
| Ten tasks of 200 characters | 1113 |
| 15 long headings and a long description | 1118 |
| Japanese page with 1000 characters | 1668 |

A context of 512 is too small for any page with text, 768 for most longer pages, and 1024 or 1536 for some. Halving the context saves 32 MiB. The default therefore stays at 2048. Whether shorter page samples keep the accuracy was not measured.

### Production Pipeline

`core/examples/pipeline.rs` runs the evaluation cases with the prompt, options, grammar and decision of the application. It ran with a real `llama-server` b13735 and the recommended Qwen3.5-4B Q4_K_M, which Eclipse had downloaded completely and checked (2,740,937,888 bytes). CPU only: 4 cores of a server processor (Xeon, 2.1 GHz, with AMX), context 2048, prompt version `prompt-2`, one run each.

| Cases | Exact label | Right decision to block or allow | Wrongly blocked | Wrongly allowed | Median | Longest |
| --- | --- | --- | --- | --- | --- | --- |
| `test_cases.json` | 53 of 60 | 58 of 60 | 1 | 1 | 5.5 s | 7.6 s |
| `supplemental_test_cases.json` | 12 of 12 | 12 of 12 | 0 | 0 | 6.3 s | 7.3 s |
| `political_test_cases.json` | 94 of 94 | 94 of 94 | 0 | 0 | 5.9 s | 7.3 s |
| `production_test_cases.json` | 43 of 46 | 44 of 46 | 0 | 2 | 3.5 s | 18.6 s |

No check ran out of time (limit 20 s). `production_test_cases.json` is new, with answers fixed before the run: 28 of 28 tasks, 9 of 12 applications and 6 of 6 pages with text were labelled as expected. For applications, 10 of 12 decisions to block or allow were right. In the application, a task that is not PRODUCTIVE leads to a question.

All 212 cases together: 208 right decisions (98.1%) and 202 exact labels (95.3%). Of 120 cases that should be allowed, 1 was blocked (0.8%). Of 92 that should be blocked, 3 were allowed (3.3%). Without the 28 tasks, which are never blocked or allowed: 180 of 184, 174 of 184, 1 of 97 and 3 of 87.

- Errors: five unclear pages were taken for useful ones and one for a useless one (TC-58, a video without a topic). TC-45 took industrial music for the Industrial Revolution. Steam and Spotify without a specific activity were NEUTRAL, which is allowed by default, and Windows Terminal without a title was PRODUCTIVE.
- A page with 1000 characters of text took about 9 s, and 18.6 s when the beginning of the prompt was not in memory yet. A slower processor can therefore exceed the limit of 20 s. The page then stays open.
- `llama-server` used 3578 MiB; Eclipse had estimated 3559 MiB.
- The older result of 60 of 60 comes from another prompt in Ollama. The settings now say that it is from outside Eclipse.
- The new cases are few, synthetic, and written by the same author as the prompts. They are no measure for real browsing.

### Correction to Stage 2

The browser test for leaving a tab passed in Stage 2 for the wrong reason: it did not wait until the model was busy. A stricter test found two defects, both corrected here. After a navigation the worker no longer knew which tab was in use, so leaving that tab did not stop the check. And a result that arrived while the page was not in view was dropped without a new check on return. The corrected test passed 14 of 14 times.

## Stage 4: Applications, Sessions and Limits

| Area | Regression coverage |
| --- | --- |
| Task gate | `engine.rs`: `a_session_needs_a_task_that_makes_sense`, `an_unclear_task_never_starts_a_session_silently`, `a_start_can_be_cancelled_or_confirmed_while_it_waits`, `without_ai_a_session_starts_and_says_so`, `tasks_of_a_running_session_count_only_after_their_check` |
| Schedules | `a_schedule_without_a_task_waits_and_can_always_be_skipped`, `a_schedule_continues_with_a_task_and_after_a_restart` (also sleep), `a_schedule_does_not_interrupt_a_session_and_takes_over_afterwards` (also overlaps and removal), `setting_the_clock_back_does_not_prolong_a_session` |
| Limits | `website_limits_work_without_session_task_or_ai`, `limits_count_only_what_a_browser_reports_now`, `application_limits_work_outside_sessions_and_know_only_names`, `limits_are_checked_for_mistakes`, `usage.rs` (day change, sleep), `sessions.test.mjs` with real Chromium |
| Applications | `applications_are_judged_by_what_the_user_does_in_them`, `desktop_permissions_are_separate_and_start_switched_off`, `essential_and_private_applications_stay_usable_and_unread`, `enforcement_on_the_desktop_does_not_loop`, `a_waiting_schedule_covers_applications_too`, all with a **simulated** desktop |
| Windows API | `windows_desktop.rs`: names, reads and minimizes a real window of the test process. Runs on Windows only |
| Task history | `finished_tasks_are_a_history_that_can_be_deleted`, `desktop-ui.test.mjs` |
| Connection | `desktop-activity.test.mjs`, `desktop-enforcement.test.mjs`, `sessions.test.mjs` (interruption with a used-up limit) |

### Installer Review

Reviewed: registration of the messaging host, components, runtimes, missing models, existing settings. Registration is repeated by the installer, by each start and by **Repair connection**. A missing or unsuitable model or runtime is named in the settings, and the selected model is never replaced. Settings survive an update.

One defect was found by reading and corrected: during an update the installer stopped the messaging host, but the extension starts it again within a second, which can lock the file while it is replaced. The installer now removes the registration first and adds it again afterwards. CI installs over a running copy, but without Chrome, so the race itself was not reproduced.

## Stage 5: Integration

### Borders of a Focus Session

| Requirement | Test |
| --- | --- |
| AI only during a session or its start, with permission | `ai_is_used_during_focus_sessions_only`, `an_unclear_task_never_starts_a_session_silently` (nothing is judged before the start), `desktop_permissions_are_separate_and_start_switched_off` |
| Ending or canceling stops running requests | `answers_after_the_end_of_a_session_are_dropped`, `a_late_answer_about_a_task_changes_nothing`, `a_late_answer_about_an_application_changes_nothing`, `ipc.rs::a_cancelled_assessment_stops_at_once` |
| Late answers have no effect | the same, and `an_answer_to_a_dispute_never_applies_to_a_new_situation` |
| Changing websites and programs outside a session asks nothing | `ordinary_use_never_reaches_the_model`; `sessions.test.mjs` with Chromium and all permissions given |
| Limits never load the model | `website_limits_work_without_session_task_or_ai`, `application_limits_work_outside_sessions_and_know_only_names`, `sessions.test.mjs` |
| User rules and AI decisions stay separate | `website_limits_work_without_session_task_or_ai`, `strict_sites_cannot_be_disputed`, `desktop-enforcement.test.mjs` (manual, blocklist and limit rules) |
| The model is released afterwards | `ai_is_used_during_focus_sessions_only`, `llama.rs` with a real runtime |

### Results

The results of all suites are in the [report](phase-ii-report.md#6-tests).

The browser tests of the commits for Stages 2, 3 and 4 had failed in CI. Two causes were found. One was the defect described under [Correction to Stage 2](#correction-to-stage-2). The other was in the tests: private windows of Chromium try HTTPS first, so on a computer with internet access an invented host name reached a real server. The tests now cannot leave the computer.

### Cross-Platform Review

- Shared code (`core` without `platform/`) contains no call to an operating system. Windows calls are in `platform/windows.rs` and `platform/windows_desktop.rs`, macOS and Linux calls in `platform/unix.rs`.
- Applications are identified by a lowercase name without path, `.exe` or `.app`. Two programs with the same file name are not distinguished.
- Memory is described as RAM and dedicated GPU memory. Unified memory counts as RAM only.
- The protocol between Chrome, host and application is the same everywhere. Registration and the local connection are specific to each system.
- The remaining macOS work is in the [roadmap](../../docs/roadmap.md#macos).

## Completion of the Requirements

After Stage 5 the owner asked for private browsing, more browsers, macOS applications, a check of the extension connection, model downloads and a task history. The section [Results](phase-ii-report.md#6-tests) of the report has the counts. "Real" below means the real program, "simulated" a stand-in.

### Audit

The status before this work was taken from the source and tests at `231c349`, not from documents. The final status counts what was executed.

| Issue | Before | After | Main evidence |
| --- | --- | --- | --- |
| 1 Switching tabs | Implemented, insufficiently verified: Chromium only | Fully implemented and verified by automation | `desktop.test.mjs`, `incognito.test.mjs` (tabs and windows during a check) in Chromium and Edge |
| 2 Dynamic content | Fully implemented and verified | Same, also in Firefox | `desktop.test.mjs` (address, late title, hostile page), `firefox.test.mjs` |
| 3 Private browsing | Partially: outside the consent and the rules of the owner | Fully implemented and verified by automation | [Private browsing](#private-browsing) |
| 4 Background operation | Implemented, insufficiently verified | Same: CI closes the window on Windows; tray, sleep and sign-out need a real computer | Installer job in CI, `sessions.test.mjs` |
| 5 RAM and VRAM | Implemented, insufficiently verified | Same: compared with real use on the CPU for five models; no GPU | [Models](#models), `resources.rs` |
| 6 Model installation | Not implemented (choosing a file only) | Fully implemented; complete downloads and real GPUs insufficiently verified | `tests/library.rs`, `models.rs`, `desktop-ui.test.mjs`, Hugging Face |
| 7 Several browsers | Not implemented | Partially: seven of the Chromium family and Firefox; run in Chromium, Edge and Firefox. Safari is blocked by the need for a signed macOS application | [Browsers](#browsers) |
| 8 Applications | Partially: Windows only | Implemented for Windows and macOS, insufficiently verified on real desktops | `engine.rs`, `windows_desktop.rs`, `tests/macos.rs` |
| 9 Simpler extension | Partially: side panel and own switch | Fully implemented and verified by automation. DNR stays as the mechanism (D-07) | `desktop-enforcement.test.mjs`, `privacy.test.mjs` |
| 10 Connection | Partially: a message when no browser is connected | Implemented, insufficiently verified on real desktops | `engine.rs`: `a_browser_without_its_extension_waits_during_a_session`, `an_extension_that_stops_answering_counts_as_missing`, `desktop-ui.test.mjs` |
| 11 Task history | Partially: titles, simple suggestions | Fully implemented and verified by automation | `task-suggestions.test.mjs`, `an_accepted_page_can_be_kept_for_one_task_only` |
| 12 Sessions and limits | Fully implemented and verified by automation | Same | Stage 4, `sessions.test.mjs` |
| 13 AI only in sessions | Fully implemented and verified by automation | Same | [Borders of a focus session](#borders-of-a-focus-session) |

"Verified by automation" is not acceptance on a real computer. That is open for every issue.

### Private Browsing

Each path that keeps something was read. The left column is the prohibition in ECL-065.

| Must not happen | Why it cannot | Test |
| --- | --- | --- |
| Saved or shared decisions, in either direction | `engine/incognito.rs` never calls the cache | `decisions_about_incognito_pages_never_enter_or_leave_the_cache` |
| Kept explanations | No override is created; the page opens until it is left | `an_accepted_explanation_for_an_incognito_page_leaves_nothing_behind` (reads every file afterwards), `an_exception_from_a_regular_window_is_not_used_in_an_incognito_window` |
| Traces in the task history | Only overrides can be kept for a task | `an_answer_without_ai_or_from_a_private_page_cannot_be_kept` |
| State that outlives the page | One entry per document and tab, removed by eight events | `the_decision_about_an_incognito_page_ends_with_its_situation`, `an Incognito page that is left or closed is forgotten` (browser) |
| Late answers with an effect | The ticket of the entry is compared | `a_late_answer_about_an_incognito_page_changes_nothing` |
| Reuse in llama.cpp | `cache_prompt: false`, and the slot is overwritten before the next request | `the_runtime_holds_nothing_of_an_incognito_page_when_the_next_request_starts`, `an_incognito_page_shares_no_prompt_state` (real `llama-server`) |
| Traces in logs, files or extension storage | Logs have no such field; the storage holds only the policy | `nothing about Incognito pages is written to a file` (browser, reads all files and both storage areas) |
| Loss of the designation | A request without it counts as private | `a_page_of_unknown_origin_counts_as_incognito` |

Regular pages still use saved decisions, and both kinds of windows share one limit counter: `both kinds of windows use one daily limit, without session or AI`.

### Browsers

| Browser | Version | Where | Result |
| --- | --- | --- | --- |
| Chromium of Playwright | 1.63.0 | Linux, here and in CI | All browser suites |
| Microsoft Edge | 159.0.4402.72 | Linux, here | `desktop` 25 of 25 and `incognito` 16 of 16, at `e959f33` |
| Firefox | 162.0, geckodriver 0.37.1 | Linux, here; the version of the runner in CI | 6 of 6 |
| Google Chrome, Brave, Opera, Vivaldi, Safari | | | **Not run** |

### Models

The downloader ran against Hugging Face on 29 December 2026: all five models are offered with the expected license, file name, size and SHA-256. Of each, a few megabytes were received, the download was stopped, continued and deleted. No complete model was downloaded. The complete path, with errors, damaged files and a full check, is tested with a local server.

The real header of each file, with its tokenizer, was joined with empty weights and loaded by `llama-server` b13735 on the CPU, 2048 tokens. This shows that Eclipse and the runtime know the architecture and how much memory they use. It **says nothing about answers**.

| Model | Estimate, MiB | Used, MiB |
| --- | --- | --- |
| Qwen3.5-4B | 3559 | 3579 |
| Qwen3.5-9B | 5865 | 5949 |
| Qwen3-4B-Instruct-2507 | 3358 | 3167 |
| Granite 4.1 8B | 5804 | 5668 |
| Granite 4.1 3B | 2747 | 2522 |

Processor with AMX, 4 threads. Used is the peak of the process, which was reached while loading and did not change afterwards.

### Correction to the Browser Tests

In CI the Incognito tests once ran until the end of the job. A request to a page that had just been closed was never answered, and the test waited for it. The tests now give up after 15 seconds, and each file after 5 minutes. No expectation was changed.

## Acceptance Defects

Found by hand with the Windows build of `49aa66d`: websites were no longer blocked, and nothing showed that applications were checked. IDs refer to the [register](../../docs/requirements.md#corrected-implementation-defects).

With a healthy, fast model that build blocked as intended, on Linux and in a new CI job on Windows. The failure needs a slow or failing model. Reproduced with that build:

- After three answers that took too long, the model was unloaded. The next pages stayed open without any note (S5-01).
- Qwen3.5-4B on a processor with 2 threads: each application check was followed by a page check that ran out of time (S5-02).

Time from the request to the answer, with the instructions of the application and 440 tokens of synthetic page, Qwen3.5-4B Q4_K_M, 2 threads of a server processor, seconds:

| Request | One slot | Two slots |
| --- | --- | --- |
| Page after an application | 24.0, 29.3 | 12.8, 13.4, 11.9 |
| Second and later application | 12.1 | 3.2, 3.2 |
| Highest memory of the process (MiB) | 3532 | 3715 |

The complete chain with Chromium, this model and the usual limit of 20 seconds, application and page in turn: before, every page ran out of time. Afterwards the unsuitable pages and programs were blocked and the suitable ones stayed open, 6 to 9 seconds each. This is a check of the mechanism with a few invented pages, not a measurement of accuracy. Prompts and options that influence decisions did not change.

Which of these causes applied on the computer of the report is not known. Its `ai.log` would show it.

`tests/integration/browser/protection.test.mjs` covers these cases with the real extension. The label for applications was tested with a real window on Windows in CI.

## Not Verified

None of this could be checked in the container or in CI:

- Google Chrome, Edge, Brave, Opera, Vivaldi and Firefox on Windows or a Mac, with the installed messaging host, its blocking rules, alarms and private windows.
- Tray, autostart, sign-out, sleep, scaling and Narrator on a real Windows desktop.
- Observing and minimizing other programs: Store applications, full screen, administrator rights, several screens. Only a window of the test itself was minimized.
- Any computation on a real GPU (only the virtual one of a Mac in CI, with a tiny model), dedicated GPU memory, several GPUs, and real memory pressure.
- The recommended model on a PC or a GPU: speed and memory, except for the values a user reported from one PC. Its accuracy was measured only with synthetic cases on a server processor.
- A browser without its extension being minimized on a real desktop.
- The macOS application on a real Mac: permissions, menu bar, sleep, Metal, memory.

The procedures are in [desktop acceptance](desktop-acceptance.md).

## Desktop Applications and the Current Task

Reported in acceptance testing: Visual Studio Code and GitHub Desktop stayed open during "Writing emails". Reproduced with Qwen3.5-4B Q4_K_M on the CPU of the container, through the real engine with a simulated desktop.

| Stage | Before | Result |
| --- | --- | --- |
| Task | Complete and current in each question | Correct |
| Metadata | `Application: Code`, `Application: Githubdesktop`: the file name with a capital letter | **Defect** |
| Instructions | `NEUTRAL` "if only the name of a program with many uses is known" | **Defect** |
| Answer | Strict grammar and parser; no wrong conversion | Correct |
| Saved decisions | Asked again for another task or title | Correct |
| Minimizing | Followed every answer | Correct |
| Notice | `NEUTRAL` allows, and nothing said so. The same without a clear task | **Defect** |

| Cases | Correct before | after | False allows before | after | False blocks before | after |
| --- | --- | --- | --- | --- | --- | --- |
| `desktop_test_cases.json` | 40 of 69 | 69 of 69 | 29 of 38 | 0 of 38 | 0 of 31 | 0 of 31 |
| `desktop_holdout_test_cases.json` | 17 of 30 | 30 of 30 | 13 of 14 | 0 of 14 | 0 of 16 | 0 of 16 |

| `production_test_cases.json` (tasks, applications and pages) | 44 of 46 | 45 of 46 | 2 | 0 | 0 | 1 |

The prompt was adjusted with the first set and once because of an application in the third (Notepad without a title), so these results are optimistic. The second set was not used for that. Both are small, synthetic and written by the author of the change. No answer failed. In both sets, before and after, the window always followed the answer, and every minimized window had its notice.

The false block is Discord without a title during an essay. Among the ambiguous cases, Spotify during an essay and WhatsApp without a title during a tax return are now blocked. The user can explain or allow them.

The holdout set gave the same result without the names from the version information, with the file names alone (measured before the last change of the prompt). For Visual Studio Code, the change of the task, the return to the first one and another title each gave the right decision, with a new question only where one was needed. A reasonable explanation was accepted and "just let me in" was not.

**Websites:** all 166 prompts are identical to the earlier ones, byte for byte. Run again: 164 of 166 decisions, 159 exact labels, no failure, as before.

With a real window (`engine.rs::an_unrelated_window_is_really_minimized`, simulated answers): passed under Wine. The Windows job of CI prints whether it ran there. It stays open while it fits, is minimized after its title changes, and again after it returns.

**Not run:** the real programs on a Windows PC, a GPU, and titles in other languages.
