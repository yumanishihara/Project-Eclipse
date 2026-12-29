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
| Private windows | `privacy.test.mjs` with the incognito permission set in the test profile: the page is not read or reported, a listed site is not contacted |

Results in the container described above: `npm test` 407 passed; Rust 118 passed (three of them return early without a runtime); `npm run test:browser` 44 passed, 1 skipped (needs a model); `cargo fmt`, `cargo clippy -D warnings` clean; Windows and macOS targets compile.

Limits: Chromium runs headless, so focus changes between real windows and other applications were tested with a simulated browser only. Chrome's rules cannot express "any port" for an entry with a path; the overlay covers such pages after they load.
