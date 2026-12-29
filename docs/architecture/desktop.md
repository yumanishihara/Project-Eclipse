# Desktop Architecture

The desktop application in `apps/desktop/` decides which browser pages a focus session allows. The Chrome extension reports pages and carries out decisions locally. Windows 11 x64 is the current product target; native Windows acceptance remains incomplete. This document describes source behavior, not proof that intended requirements are satisfied. [Requirements](../requirements.md) owns requirement status, defects and unresolved designs; the [roadmap](../roadmap.md) assigns later stages. Desktop application monitoring and recreational time limits are not implemented.

## Components

```mermaid
flowchart LR
  subgraph Chrome
    Page[Content script: overlay and text sample] <--> Worker[Service worker]
    Worker --> DNR[Blocking rules]
  end
  Worker <-->|Native Messaging| Host[eclipse-native-host]
  subgraph Desktop[eclipse-desktop]
    Engine[Decision engine] <--> Store[(Local files)]
    Engine <--> Manager[Inference manager]
    UI[Main window, settings, tray] <--> Engine
  end
  Host <-->|Named pipe| Engine
  Manager <-->|Loopback HTTP| Llama[llama-server]
```

| Path | Responsibility |
| --- | --- |
| `core/src/engine.rs` | Sessions, tasks, rules, assessments, disputes, policy revisions. The only authority |
| `core/src/rules.rs`, `schedule.rs` | Website patterns, private sites, time windows |
| `core/src/store.rs`, `cache.rs` | Atomic state file with backup; decision cache |
| `core/src/inference/` | Loading, memory limits, fallback, prompt, GGUF check, `llama-server` control |
| `core/src/ipc.rs`, `protocol.rs`, `framing.rs` | Authenticated local connection and message validation |
| `core/src/platform/` | OS transport, paths, resource samples and process primitives. Windows is the current target; Unix supports development/tests and portability groundwork, not accepted macOS support |
| `native-host/` | Bridge started by Chrome. It has no rules, storage or logs |
| `src-tauri/` | Windows, tray, dialogs, autostart, installer |
| `ui/` | HTML, CSS and TypeScript without a framework |

## Sessions And Background Operation

`Engine::apply` accepts timed and open-ended manual starts without requiring a task. `tick_at` starts due schedules without a task-declaration gate; stopping dismisses currently due windows, and startup recovers eligible session/schedule state. Active unfinished tasks supply the classification context. The intended task/duration gates (ECL-052/ECL-053) and safe pending-task/recovery UX are not implemented; D-01 remains open. A taskless session can still apply deterministic blocking.

The Tauri shell starts Rust engine/IPC tasks and hides the main window on close. Schedules and inference supervision do not rely on frontend timers. Hidden startup still creates a WebView. This is a tray application, not an independently managed OS service; the mock-provider headless example is test/development infrastructure. A UI redesign need not move policy into the frontend or create a service.

## Decisions

The first matching row wins:

| Order | Rule | Result |
| --- | --- | --- |
| 1 | No session (unless strict blocking also applies outside sessions) | Allow |
| 2 | Blocklist | Block. No AI and no dispute |
| 3 | Private website | Allow without assessment content; password-page exclusion is a later content-script check, currently incomplete |
| 4 | Whitelist | Allow |
| 5 | Accepted explanation for this page, these tasks and this session | Allow until it expires |
| 6 | Saved decision | As saved |
| 7 | Session/task/consent/model eligible AI: `PRODUCTIVE`, `NEUTRAL`, `UNPRODUCTIVE` | Block `UNPRODUCTIVE`, and `NEUTRAL` if the user chose so |
| 8 | AI off, unavailable, too slow or invalid answer | Allow and say so |

The model only assigns a label. It never decides about enforcement, and it cannot change rules or settings.

Ordinary assessment applies deterministic rules first and requires AI enabled, page-reading consent and active tasks. No-session rules prevent ordinary classification outside focus sessions, even when strict blocking outside sessions is enabled. This is not yet proof of the complete session-only contract: pending work and disputes need cancellation/authorization hardening (S2-03/S2-08/S3-01). Runtime residency is a separate concern. The prompt currently includes only ten sorted task titles, an undisclosed context limitation recorded as S2-07.

A dispute sends the explanation with the same page to the model. An accepted one allows that page for a limited time. If AI is unavailable, the page is allowed for 10 minutes and marked as not checked.

## Outdated Results

Ordinary assessment captures a policy `revision`; the engine rejects applying a result if that revision changes or inference is canceled. The service worker revalidates preflight/assessment document, address, connection and revision; content-run IDs reject superseded replies. Old-context labels may still be cached under their old key, not applied as current decisions.

Disputes have narrower checks: current blocked record, task/session identity and strict blocking are checked before/after inference, but a full revision/consent barrier and equivalent worker reply binding are missing (S2-03). Document/run checks do not cancel native work by themselves (S2-08). These are defects against ECL-044/ECL-055, not exceptions allowing stale results.

## Protocol

Version 1. JSON messages of at most 512 KiB, each with a 4-byte length, both between Chrome and the host and between the host and the application.

| Request | Purpose |
| --- | --- |
| `get_policy` | Current policy |
| `preflight {page}` | A decision without reading the page, or `assess` |
| `assess {context, page, content}` | Decision for the supplied text |
| `cancel {context}` | Stop a check |
| `dispute {context, assessmentId, explanation}` | Explain a blocked page |
| `open_app` | Show or start the application |

`page` has the sanitized address and a SHA-256 page key derived from a normalized address (not a reversible copy of the full raw address). `content` has title, description, headings, recognized search and text sample. Requests are `{v, id, type, payload}`, answers `{v, replyTo, ok, payload | error}`. The events `policy` and `host` are pushed. Framing and typed-body validation reject malformed/oversized requests, but unknown envelope fields are discarded, offline `open_app` skips full body validation, and accepted large policies can exceed the frame limit (S2-06).

## AI Runtime

`llama-server` is a separate process, so a crash does not end Eclipse. It listens on a random loopback port and requires a random key that is passed through its environment. A grammar allows only the three labels. The page is marked as untrusted data in the prompt, and characters that could form control tokens are replaced.

`runtime.json` pins the llama.cpp release/commit/checksum and Windows x64 Vulkan archive. `scripts/build-cuda.ps1` builds the additional CUDA backend; the bundle collector adds it when available, otherwise warns that CUDA is absent. The CPU backend remains available. Inclusion of a backend does not establish compatibility or measured inference on a GPU family. Models are user-selected files, not bundled or automatically downloaded. The current recommendation remains Qwen3.5-4B Q4_K_M; there is no default selected model path.

Before loading, the manager asks llama.cpp for its devices and estimates RAM and dedicated GPU memory for whole-GPU, split and CPU-only placement. Dedicated GPUs precede integrated GPUs and CUDA precedes Vulkan. Integrated GPUs and unified memory count as ordinary system RAM, not as an additional budget. The estimate uses the layout in the model header, the context length and measured working memory of the pinned release; it is not a guaranteed limit. On the CPU, Eclipse uses the faster arrangement of the weights if there is room for it and the compact one (`--no-repack`) otherwise.

llama.cpp identifies devices by its own index and a name, without a hardware address. Eclipse therefore finds the performance counters of a GPU by name. If two GPUs have the same name, the one with less free memory counts. If no counter fits, the free memory is unknown and is not guessed. Only the GPU in use is watched for memory pressure.

**Automatic** falls back to the CPU and says why. **GPU only** never runs on the CPU alone: llama.cpp must report layers or model memory on the GPU, otherwise the start fails. Zero GPU layers with this setting is refused as a contradiction. Repeated GPU failures lead to the CPU in Automatic and to an error with GPU only.

Memory options of the included llama.cpp:

| Option | Reason |
| --- | --- |
| `--gpu-layers all`, `--override-tensor` for `token_embd` | Used if the whole model fits. llama.cpp otherwise keeps the embeddings in RAM |
| `--fit on` | Used if it does not fit: llama.cpp chooses the number of layers |
| `--load-mode none` on a GPU, `dio` on the CPU | No memory-mapped second copy. Measured on the CPU: 3068 instead of 5136 MiB |
| `--no-repack` | Only if RAM is short. Saves about 340 MiB on processors with AMX and nothing on others |
| `--ctx-checkpoints 2` | Limits retained state checkpoints while enabling prompt reuse. None would save 78 MiB and slow down each request by half |
| `--cache-ram 0`, `--parallel 1` | One request at a time, no prompt cache in RAM |

Smaller batches and a quantized context were measured and not adopted: they save at most 50 MiB and take twice as long. The measurements are in `tests/manual/phase-ii-validation.md`. Historical Ollama measurements under `evaluations/` are not measurements of this production runtime.

The window shows the expected memory (estimate), what llama.cpp reports, and the memory of the process as measured by the system, each named as such. `ai.log` in the data folder also records the GPUs found, free memory, failures and measurements. It is limited to about 128 KB and contains nothing about pages, tasks or folders.

The model is loaded when a session needs it and released when the session ends, unless the user sets a delay. During the session it stays loaded. While loading, RAM starvation stops the attempt; a loaded runtime is supervised for sustained memory pressure and can pause and retry with backoff. Without a session the engine makes no AI decision, whether or not the model is still in memory: requests are refused, running ones are canceled, and saved labels are deleted.

The model file is read again only if its path, size or time changed. Looking for devices, loading and requests have time limits and stop when they are no longer needed. A new runtime starts only after the previous process has ended. If Eclipse crashes, the runtime ends too: by a job object on Windows, a parent-death signal on Linux and a watching process on macOS.

GGUF use depends on application header validation and the selected llama.cpp runtime. No universal model compatibility, accuracy, latency or hardware claim is made. See ECL-057 to ECL-060 for intended runtime obligations.

## Loss of the Connection

- Eclipse is quit: it publishes an empty desktop policy before shutdown to release desktop-owned rules/overlays. Delivery and rule mutation must succeed; release failure is not silently acceptable. Independent popup rules remain unchanged.
- The connection is lost: AI overlays are cleared; desktop strict rules use session end/a 30-minute logical lease and one-minute alarms. Chrome scheduling and S2-04 recovery defects mean this is not a verified hard wall-clock removal guarantee. Policy session storage and persistent DNR rules have different restart lifetimes.
- Eclipse starts again: it continues a session that has not ended.

## Privacy and Security

- There is no telemetry and no remote service. The application connects only to its own `llama-server`. The WebView2 installer may download the Microsoft runtime if it is missing.
- Assessment requires a session, independent page-reading consent and an active task; private-window assessment is rejected. Separately opted-in metadata extraction has a different lane and can operate outside sessions, including ordinary sensitive sites.
- Required exclusions include form/sensitive input values, editables, hidden body text and frames. The sampler's descendant visibility/password exclusions and asynchronous active-tab checks are incomplete (S2-01/S2-02); do not describe them as verified protections. No defect authorizes collecting those data.
- Addresses lose credentials, query and fragment before they leave the extension.
- Raw page text and explanations are transient, not written to disk/logs. Saved decisions contain keyed labels/timestamps; state/backup files hold tasks, lists, schedules, session recovery, settings and bounded temporary overrides. Connection credentials and content-free diagnostics have separate purposes. The authoritative [data inventory](../requirements.md#data-governance) specifies retention/boundaries; save/deletion reporting defects are S2-05.
- The named pipe accepts only the same Windows user and no remote clients. Both sides prove that they know a key from the private data folder. Other programs of the same user are not a boundary: they could also read that key.
- Chrome starts the host only for the extension IDs in its registration, and the application checks the ID again.
- The web view has a strict content security policy and can call only the commands in `src-tauri/src/main.rs`. File paths come from native dialogs.
- Eclipse can be quit, uninstalled or disabled at any time. This is intentional.

## Known Limits

- Chrome only. Other browsers and desktop applications are not monitored.
- The list of private websites cannot be complete.
- A page can remove or cover the overlay with enough effort. The overlay is an aid for the user, not a security boundary.
- Same-address content without a title change is not checked again.
- Websites can detect the extension through its block page.

## Platform Boundaries

Platform-independent decisions, schedules, protocol models and inference supervision remain in `core/`; OS primitives stay explicit in `platform/` and shell/build/installer code. Windows named pipes, registry registration, job objects, NSIS and DLL collection are current Windows implementations, not portable contracts.

macOS, especially Apple Silicon and the intended MacBook Neo minimum target, remains unverified. Unix sockets/data paths are groundwork, not completed product support. Runtime library collection, native registration/distribution, macOS lifecycle/child cleanup, unified-memory measurement and WebKit UI acceptance need Stage 5 work. Computers without discrete GPUs require CPU/integrated-device validation, not an assumption that dedicated VRAM exists. Cross-platform design review applies to each stage; no new monitor, permission, service or framework is authorized by these expectations.
