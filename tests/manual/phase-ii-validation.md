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
