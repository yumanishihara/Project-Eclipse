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

**Estimated, not measured**: every value for GPUs, dedicated memory and unified memory. With the whole model on a GPU the estimate is about 640 MB of RAM and the model size plus working memory on the GPU.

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

A context of 512 is too small for any page with text, 768 for most longer pages, and 1024 or 1536 for some. Halving the context saves 32 MiB. The default therefore stays at 2048. Whether shorter page samples keep the accuracy needs the real model.

### Production Pipeline

`core/examples/pipeline.rs` runs the evaluation cases with the prompt, options, grammar and decision of the application. It ran here with a real `llama-server` and a tiny model with random weights. This shows that the pipeline works and **says nothing about accuracy**. The accuracy of the recommended model in the production pipeline has not been measured.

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
- Applications are identified by a lowercase name without path, `.exe` or `.app`. Two programs with the same file name are not distinguished. A macOS version should prefer bundle identifiers, which the same field can hold.
- Memory is described as RAM and dedicated GPU memory. Unified memory counts as RAM only.
- The protocol between Chrome, host and application is the same everywhere. Registration and the local connection are specific to each system.
- The remaining macOS work is in the [roadmap](../../docs/roadmap.md#phase-iii---macos).

## Not Verified

None of this could be checked in the container or in CI:

- Google Chrome on Windows with the installed messaging host, its blocking rules, alarms and private windows.
- Tray, autostart, sign-out, sleep, scaling and Narrator on a real Windows desktop.
- Observing and minimizing other programs: Store applications, full screen, administrator rights, several screens. Only a window of the test itself was minimized.
- Any computation on a GPU, dedicated GPU memory, several GPUs, and real memory pressure.
- The recommended model: loading, memory with its real weights, speed on a PC, accuracy of the prompts, including the new ones for tasks and applications.
- Everything on Apple Silicon beyond compiling and testing the core.

The procedures are in [desktop acceptance](desktop-acceptance.md).
