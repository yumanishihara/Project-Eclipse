# Desktop Architecture

The desktop application in `apps/desktop/` decides what a focus session allows, in Chrome and on the desktop, and keeps the daily limits. The Chrome extension reports pages and carries out decisions locally. Windows 11 x64 is the current product target; native Windows acceptance remains incomplete. This document describes source behavior, not proof that intended requirements are satisfied. [Requirements](../requirements.md) owns requirement status, defects and unresolved designs; the [roadmap](../roadmap.md) assigns later stages.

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
    Watch[Foreground window] <--> Engine
  end
  Host <-->|Named pipe| Engine
  Manager <-->|Loopback HTTP| Llama[llama-server]
```

| Path | Responsibility |
| --- | --- |
| `core/src/engine.rs` | Sessions, tasks, rules, assessments, disputes, policy revisions. The only authority |
| `core/src/engine/start.rs` | The way into a session: declared task, check by AI, waiting schedule |
| `core/src/engine/limits.rs`, `usage.rs` | Daily limits and today's counters |
| `core/src/engine/desktop.rs`, `activity.rs` | Judging and minimizing applications; program names, protected programs, cool-down |
| `core/src/rules.rs`, `schedule.rs` | Website patterns, private sites, time windows |
| `core/src/store.rs`, `cache.rs` | Atomic state file with backup; decision cache |
| `core/src/inference/` | Loading, memory limits, fallback, prompt, GGUF check, `llama-server` control |
| `core/src/ipc.rs`, `protocol.rs`, `framing.rs` | Authenticated local connection and message validation |
| `core/src/platform/` | Foreground window (`windows_desktop.rs`), OS transport, paths, resource samples and process primitives. Windows is the current target; Unix supports development/tests and portability groundwork, not accepted macOS support |
| `native-host/` | Bridge started by Chrome. It has no rules, storage or logs |
| `src-tauri/` | Windows, tray, dialogs, autostart, installer |
| `ui/` | HTML, CSS and TypeScript without a framework |

## Sessions And Background Operation

A session needs a current task and an end. A start by hand takes 1 to 1440 minutes. A schedule ends with its window.

```mermaid
stateDiagram-v2
  [*] --> NeedsTask: schedule begins without a task
  [*] --> Checking: start with a task
  NeedsTask --> Checking: task added
  Checking --> Session: task is clear, or AI cannot check it
  Checking --> Unclear: task is not clear or not productive
  Unclear --> Checking: task changed
  Unclear --> Session: "Keep it as it is"
  Session --> [*]: end, or "End session"
  NeedsTask --> [*]: "Skip this session"
  Unclear --> [*]: "Skip" or "Cancel"
```

- AI checks a task only after the user started a session or a scheduled one began. The result is saved with the task until its title changes. AI that is off, missing, failing or slower than 60 seconds does not prevent a session: the task counts as "not checked" and is checked at the next start.
- The user has the last word: a task can always be kept as it is, and a session can always be skipped, canceled or ended.
- While a **scheduled** session waits for a task or a clearer one, ordinary websites and applications wait too. Private websites, the whitelist, allowed applications and everything in the list of protected programs stay usable. A start by hand restricts nothing until the session begins.
- A task that is added or changed during a session counts after its check. If no valid task is left, only rules of the user apply until there is one.
- A schedule does not interrupt a running session. It takes over afterwards if its window is still open, with the same tasks. Ending a session skips every window that is open at that moment.
- `tick_at` runs every second. After sleep or a restart it looks only at the current time: a session whose end has passed is over. If the clock is set back, the session moves with it and does not become longer. Sessions without an end from version 0.4 receive the default length.

All of this runs in Rust and does not need a window. Closing a window destroys its web view and releases its memory. The tray icon creates the window again. With `--hidden`, which autostart uses, no web view is created. This is a tray application, not a system service:

| Event | Result |
| --- | --- |
| Window closed | Eclipse continues |
| **Quit Eclipse** | Releases every restriction, ends the AI runtime and the process |
| Sign-out or shutdown | Windows ends the process. The session continues after the next start if its end has not passed |
| Crash | The AI runtime ends with the process. The extension releases its rules after the lease. Minimized windows can be restored as usual |

## Decisions

The first matching row wins:

| Order | Rule | Result |
| --- | --- | --- |
| 1 | Blocklist, during sessions or always if the user chose so | Block. No AI and no dispute |
| 2 | Daily limit used up | Block until midnight. No AI and no dispute |
| 3 | No session, and no scheduled one waits | Allow |
| 4 | Private website, or a protected or private application | Allow without reading it |
| 5 | Whitelist or allowed application | Allow |
| 6 | A scheduled session waits for a task | Block |
| 7 | Accepted explanation for this page or application, these tasks and this session | Allow until it expires |
| 8 | Saved decision of this session | As saved |
| 9 | AI: `PRODUCTIVE`, `NEUTRAL`, `UNPRODUCTIVE` | Block `UNPRODUCTIVE`, and `NEUTRAL` if the user chose so |
| 10 | AI off, not permitted, unavailable, too slow or invalid answer | Allow and say so |

The model only assigns a label. It never decides about enforcement, and it cannot change rules or settings.

AI needs a session, a valid task, the setting **Check pages with AI**, and the permission for what it judges: page reading for websites, application monitoring for applications. Every current task reaches the prompt completely; the number of current tasks is limited to ten and the application says so.

### Daily Limits

A limit is a website pattern or a program name and a number of minutes. Limits work with and without a session and never involve AI, a task or an explanation. The extension reports every five seconds which limits the tab in use belongs to, by identifier and without an address. The engine counts the time between two ticks once per limit, no matter how many browsers report it. Gaps of more than three seconds, such as sleep, are not counted. `usage.json` holds the counters of the current day only.

If the source of the activity is missing, the limit shows why it is not tracked. Eclipse does not guess and does not treat a closed browser as an attempt to avoid a limit. Known imprecision: time counts while the page or window is in front, also if nobody is at the computer and if a session covers the page.

### Applications

Off by default. With permission, Eclipse sees the file name of the program in front, and only during sessions, while a scheduled session waits, or while an application limit exists. The window title has a further permission and is read only during a session, never for protected or private programs and browsers. It is not saved.

Windows reports a change of the foreground window as an event (`SetWinEventHook`); a look every second covers the rest. A window is judged after it stayed in front for two seconds. Counters in titles are ignored. The answer is kept for the session like that of a page, and dropped if the situation changed meanwhile.

The only action is to minimize the window. Eclipse never closes a program, so no unsaved work is lost. If a window returns, Eclipse waits 3 seconds, and 30 seconds after three times within two minutes. It explains itself at most once a minute. Programs with administrator rights are not affected, because Windows does not allow it.

`activity.rs` lists the protected programs: the Windows shell, sign-in and security dialogs, Task Manager, settings, uninstallers, accessibility tools, and Eclipse itself. They can neither be blocked nor limited. Password managers and similar programs are private. Browsers are left to the extension.

A dispute sends the explanation with the same page to the model. An accepted one allows that page for a limited time. If AI is unavailable, the page is allowed for 10 minutes and marked as not checked.

### Incognito Windows

The order of the rules is the same, without rows 7 and 8: an Incognito page gets neither a saved decision nor an earlier exception. `engine/incognito.rs` handles these pages separately, so that the paths that save something are not involved at all. The prohibition is ECL-065, the design D-06.

| Path | Regular page | Incognito page |
| --- | --- | --- |
| `decisions.json` and its copy in memory | Label under a keyed digest, for the session | Neither read nor written |
| Accepted explanation | Exception in `state.json` until it expires | Opens the page in use, until it is left |
| List of blocked pages in the window | Host and time during the session | Not listed. The dispute is on the page itself |
| Extension session storage | Policy only | Policy only |
| `ai.log` | No content | No content and no sign that it was an Incognito page |
| Prompt state in `llama-server` | The common beginning is reused by the next request | `cache_prompt: false`, and the slot is overwritten before the next request, also after a cancellation |
| `usage.json` | Seconds for each limit | The same counter |

The state of the page in use is `Current`: one entry for one document in one tab. It has a ticket, and an answer counts only if its ticket is still there. The worker reports with `cancel` when the page is left or its tab or window is not in use any more. A cover that is visible at that moment stays, but becomes neutral; the next visit starts with a new check. A message without the designation counts as Incognito.

Chrome lets only the user allow an extension in Incognito windows. Eclipse explains it during setup, in the settings, in the status and in the popup. Chrome restarts the extension when this changes, so pages that are already open have to be reloaded. Chrome does not show pages of a spanning extension in an Incognito tab, therefore a website on the blocklist shows Chrome's own message. The website is not contacted.

## Outdated Results

The engine captures the policy `revision` and the situation (session, tasks, consent, blocked entry) before each request to the model, for pages, disputes, applications and tasks. A result is dropped if anything changed meanwhile, even if it changed back. Leaving a page, a tab or the session also cancels the request in `llama-server`.

The service worker compares document, address, connection and revision again before a page receives an answer. Runs in the content script reject answers to earlier runs.

## Protocol

Version 1. JSON messages of at most 512 KiB, each with a 4-byte length, both between Chrome and the host and between the host and the application.

| Request | Purpose |
| --- | --- |
| `get_policy` | Current policy |
| `preflight {page, incognito}` | A decision without reading the page, or `assess` |
| `assess {context, page, content, incognito}` | Decision for the supplied text |
| `cancel {context}` | Stop a check. For an Incognito page, also end its current state |
| `browser {incognitoAccess}` | Whether the browser allows the extension in Incognito windows |
| `dispute {context, assessmentId, explanation}` | Explain a blocked page |
| `activity {limits}` | Which daily limits the tab in use belongs to |
| `open_app` | Show or start the application |

`page` has the sanitized address and a SHA-256 page key derived from a normalized address (not a reversible copy of the full raw address). `content` has title, description, headings, recognized search and text sample. Requests are `{v, id, type, payload}`, answers `{v, replyTo, ok, payload | error}`. The events `policy` and `host` are pushed. Malformed, oversized and unknown fields are refused, also by the host while the application is not running. The largest configuration that can be saved fits into one message. The fields `gate` and `limits` of the policy are optional for the extension, so that it still works with version 0.4 of the application.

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

- Eclipse is quit: it first publishes a policy without rules, and the extension releases them. Independent popup rules remain unchanged.
- The connection is lost: overlays of AI and of a waiting session are cleared. The blocklist stays until the end of the session and at most 30 minutes. Used-up limits stay at most 30 minutes and not longer than the day. An alarm checks this once a minute, so the release can be up to about a minute late, or later while the computer sleeps.
- Chrome refuses a change of its rules: the extension repeats it after 1, 5 and 15 seconds and then once a minute. The popup says so.
- Eclipse starts again: it continues a session that has not ended.
- During a session without a connection, the window of Eclipse says that websites are not covered. It does not blame the user, because a closed Chrome is normal.

## Privacy and Security

- There is no telemetry and no remote service. The application connects only to its own `llama-server`. The WebView2 installer may download the Microsoft runtime if it is missing.
- Reading a page requires a session, a valid task and the permission for it. This includes [Incognito windows](#incognito-windows) if the user allows the extension there; no decision about their pages is ever saved or used again. Permissions for page reading, page extraction, applications and window titles are independent of each other. Separately opted-in metadata extraction has a different lane and can operate outside sessions, including ordinary sensitive sites.
- Not read: form values, editable and hidden text, frames, and pages with a password field. Only the page in the tab in use is read.
- Addresses lose credentials, query and fragment before they leave the extension.
- Raw page text and explanations are transient, not written to disk/logs. Saved decisions contain keyed labels/timestamps; state/backup files hold tasks, lists, schedules, session recovery, settings and bounded temporary overrides. Connection credentials and content-free diagnostics have separate purposes. The authoritative [data inventory](../requirements.md#data-governance) specifies retention/boundaries. A deletion is confirmed only after it reached the disk.
- The named pipe accepts only the same Windows user and no remote clients. Both sides prove that they know a key from the private data folder. Other programs of the same user are not a boundary: they could also read that key.
- Chrome starts the host only for the extension IDs in its registration, and the application checks the ID again.
- The web view has a strict content security policy and can call only the commands in `src-tauri/src/main.rs`. File paths come from native dialogs.
- Eclipse can be quit, uninstalled or disabled at any time. This is intentional.

## Known Limits

- Chrome only. Other browsers are recognized as browsers but not covered. Applications are covered on Windows only, by program and title, not by content.
- The list of private websites cannot be complete.
- A page can remove or cover the overlay with enough effort. The overlay is an aid for the user, not a security boundary.
- Content that changes without a new address or title is checked again after some seconds, and less often on pages that change all the time.
- Websites can detect the extension through its block page.

## Platform Boundaries

Platform-independent decisions, schedules, protocol models and inference supervision remain in `core/`; OS primitives stay explicit in `platform/` and shell/build/installer code. Windows named pipes, registry registration, job objects, NSIS and DLL collection are current Windows implementations, not portable contracts.

The foreground window has a trait (`activity::Desktop`) with an implementation for Windows only. Without one, the settings say that applications cannot be seen.

macOS, especially Apple Silicon and the intended MacBook Neo minimum target, remains unverified. Unix sockets/data paths are groundwork, not completed product support. Runtime library collection, native registration/distribution, macOS lifecycle/child cleanup, unified-memory measurement and WebKit UI acceptance are listed under [Phase III](../roadmap.md#phase-iii---macos). Computers without discrete GPUs require CPU/integrated-device validation, not an assumption that dedicated VRAM exists. Cross-platform design review applies to each stage; no new monitor, permission, service or framework is authorized by these expectations.
