# Desktop Architecture

The Windows application in `apps/desktop/` decides which pages a focus session allows. The Chrome extension reports pages and carries out the decisions. Everything runs on the user's computer.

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
| `core/src/platform/` | Everything specific to an operating system. Windows is supported; Unix exists for development and tests |
| `native-host/` | Bridge started by Chrome. It has no rules, storage or logs |
| `src-tauri/` | Windows, tray, dialogs, autostart, installer |
| `ui/` | HTML, CSS and TypeScript without a framework |

## Decisions

The first matching row wins:

| Order | Rule | Result |
| --- | --- | --- |
| 1 | No session (unless strict blocking also applies outside sessions) | Allow |
| 2 | Blocklist | Block. No AI and no dispute |
| 3 | Private website, or a login page with a password field | Allow without reading |
| 4 | Whitelist | Allow |
| 5 | Accepted explanation for this page, these tasks and this session | Allow until it expires |
| 6 | Saved decision | As saved |
| 7 | AI: `PRODUCTIVE`, `NEUTRAL`, `UNPRODUCTIVE` | Block `UNPRODUCTIVE`, and `NEUTRAL` if the user chose so |
| 8 | AI off, unavailable, too slow or invalid answer | Allow and say so |

The model only assigns a label. It never decides about enforcement, and it cannot change rules or settings.

A dispute sends the explanation with the same page to the model. An accepted one allows that page for a limited time. If AI is unavailable, the page is allowed for 10 minutes and marked as not checked.

## Outdated Results

Every change that can affect a page increases the policy `revision`. The engine drops a result if tasks, session or rules changed while the model worked. The service worker drops it if the revision, tab, document or address changed. The content script drops it if a newer check started. The extension asks again after such a change.

## Protocol

Version 1. JSON messages of at most 256 KiB, each with a 4-byte length, both between Chrome and the host and between the host and the application.

| Request | Purpose |
| --- | --- |
| `get_policy` | Current policy |
| `preflight {page}` | A decision without reading the page, or `assess` |
| `assess {context, page, content}` | Decision for the supplied text |
| `cancel {context}` | Stop a check |
| `dispute {context, assessmentId, explanation}` | Explain a blocked page |
| `open_app` | Show or start the application |

`page` has the sanitized address and a SHA-256 of the full one. `content` has title, description, headings, search query and text sample. Requests are `{v, id, type, payload}`, answers `{v, replyTo, ok, payload | error}`. The events `policy` and `host` are pushed. Unknown fields, wrong types and oversized values are rejected.

## AI Runtime

`llama-server` is a separate process, so a crash does not end Eclipse. It listens on a random loopback port and requires a random key that is passed through its environment. A grammar allows only the three labels. The page is marked as untrusted data in the prompt, and characters that could form control tokens are replaced.

The installer contains one llama.cpp release with several backends: CUDA for NVIDIA GPUs from the RTX 20 series on, Vulkan for other GPUs, and the CPU. `ggml-cuda.dll` is compiled in CI by `scripts/build-cuda.ps1` with native code for the RTX 30, 40 and 50 series; the rest is the official Windows release. A backend whose driver is missing is skipped.

Before loading, the manager asks llama.cpp for its GPUs and estimates system RAM and dedicated GPU memory separately for each way to run the model. It skips those that do not fit and tries the others in this order:

| Way | System RAM | Dedicated GPU memory |
| --- | --- | --- |
| Whole model on a GPU | 640 MiB for llama.cpp and the driver | Weights, a second copy of the embeddings if the output layer shares them, 1 GiB for working buffers |
| Shared between GPU and CPU | 640 MiB, the embeddings and the layers that do not fit | The other layers, 1 GiB for working buffers |
| CPU alone | Weights and 896 MiB | None |

The 640 MiB follow from the runs of Qwen3.5-4B on an RTX 5050 in `evaluations/results`: 907 to 1,011 MiB, of which 515 MiB were embeddings. In addition, 768 MiB of RAM and of GPU memory stay free. Dedicated GPUs come before integrated ones, whose memory is ordinary RAM and counts as such, and CUDA before Vulkan. Shared GPU memory is never counted as GPU memory.

**Automatic** includes the CPU. **GPU only** never uses the CPU alone; it shows an error instead. The settings show the device in use and why the GPU was not used. After two crashes on the GPU, **Automatic** uses only the CPU and **GPU only** stops, until the user tries again.

Memory options of the included llama.cpp:

| Option | Reason |
| --- | --- |
| `--gpu-layers all`, `--override-tensor` for `token_embd` | Used if the whole model fits. llama.cpp otherwise keeps the embeddings in RAM |
| `--fit on` | Used if it does not fit: llama.cpp chooses the number of layers |
| `--load-mode none` on a GPU, `dio` on the CPU | No mapping, so no second copy of the weights in RAM (5.2 to 3.2 GiB with a synthetic 4B model on the CPU). `none` needs 4 MiB for transfers to the GPU, `dio` 256 MiB |
| `--ctx-checkpoints 2` | Copies of the model state in RAM, 50 MiB each with Qwen3.5-4B. Two are enough to reuse the instructions between pages |
| `--cache-ram 0`, `--parallel 1` | One request at a time, no prompt cache in RAM |

The context cache is on the GPU by default. Memory is never locked. The batch size stays at the default: with a 4B model, a quarter of it saves less than 50 MiB of GPU memory and almost no RAM.

`ai.log` in the data folder records the setting, the GPUs found, free and estimated memory, the layers and buffers on each device and every failure. It is limited to about 128 KB and contains nothing about pages, tasks or folders.

While a model is loading, the manager stops it if RAM is almost used up. Later it pauses when memory stays below the limits; for a model that is completely on the GPU, half of the RAM limit counts, because unloading it frees little RAM. It waits before it resumes, and unloads the model after a session. Repeated failures lead to longer waits and finally to an error that the user can retry.

Any GGUF chat model that llama.cpp supports can be used. Results depend on the model; Eclipse makes no accuracy claim.

## Loss of the Connection

- Eclipse is quit: it first sends an empty policy, so nothing stays blocked.
- The connection is lost: AI blocks disappear at once. Blocklist rules stay until the planned end of the session, for at most 30 minutes, so that a crash does not end a session.
- Eclipse starts again: it continues a session that has not ended.

## Privacy and Security

- There is no telemetry and no remote service. The application connects only to its own `llama-server`. The WebView2 installer may download the Microsoft runtime if it is missing.
- Pages are read only during a session, after consent, with an active task. Private windows are never read.
- Not read: form fields, editable text, hidden text, frames, pages with a visible password field.
- Addresses lose credentials, query and fragment before they leave the extension.
- Page text is never written to disk or logs, including `ai.log`. Saved decisions are keyed digests with a label. The state file holds tasks, lists, schedules, settings, and the host names of temporarily allowed pages.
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
