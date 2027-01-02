# Desktop Architecture

The desktop application in `apps/desktop/` decides what a focus session allows, in browsers and on the desktop, and keeps the daily limits. The browser extension reports pages and carries out decisions locally. Windows 11 x64 is the main target, macOS on Apple Silicon the second one; native acceptance remains incomplete on both. This document describes the branch `phase-iii`. Source behavior is not proof that intended requirements are satisfied. [Requirements](../requirements.md) owns requirement status, evidence, defects and unresolved designs; the [roadmap](../roadmap.md) records stages and proposed priorities.

## Components

```mermaid
flowchart LR
  subgraph Browser
    Page[Content script: overlay and text sample] <--> Worker[Service worker]
    Worker --> DNR[Blocking rules]
  end
  Worker <-->|Native Messaging| Host[eclipse-native-host]
  subgraph Desktop[eclipse-desktop]
    Engine[Decision engine] <--> Store[(Local files)]
    Engine <--> Manager[Inference manager]
    UI[Chatbar, covers, indicator, settings, tray] <--> Engine
    Watch[Foreground window] <--> Engine
  end
  Host <-->|Named pipe or Unix socket| Engine
  Manager <-->|Loopback HTTP| Llama[llama-server]
```

| Path | Responsibility |
| --- | --- |
| `core/src/engine.rs` | Sessions, tasks, rules, assessments, disputes, policy revisions. The only authority |
| `core/src/engine/start.rs` | The way into a session: declared task, check by AI, waiting schedule, 30 second rule, leisure periods |
| `core/src/engine/limits.rs`, `usage.rs` | Daily limits and today's counters |
| `core/src/engine/desktop.rs`, `activity.rs` | Judging and minimizing applications; program names, protected programs, cool-down |
| `core/src/browsers.rs`, `engine/browsers.rs` | The known browsers; which of them are connected, and what happens to one that is not |
| `core/src/library.rs`, `engine/models.rs` | Downloading evaluated models; which of them fit this computer |
| `core/src/engine/setup.rs` | Progress of the setup, and the test of the model |
| `core/src/cleanup.rs` | The setup file and the folder of an update |
| `core/src/rules.rs`, `schedule.rs` | Website patterns, private sites, time windows |
| `core/src/store.rs`, `cache.rs` | Atomic state file with backup; decision cache |
| `core/src/inference/` | Loading, memory limits, fallback, prompt, GGUF check, `llama-server` control |
| `core/src/ipc.rs`, `protocol.rs`, `framing.rs` | Authenticated local connection and message validation |
| `core/src/platform/` | Foreground window (`windows_desktop.rs`, `macos_desktop.rs`), OS transport, paths, resource samples and process primitives. Linux is only for development and tests |
| `native-host/` | Bridge started by the browser. It has no rules, storage or logs |
| `src-tauri/src/windows.rs` | Creates, places and closes the windows; tray and, on macOS, menu bar |
| `src-tauri/src/updates.rs` | Looking for, verifying and installing updates |
| `src-tauri/` | Commands for the windows, dialogs, autostart, installer |
| `ui/` | HTML, CSS and TypeScript without a framework. One page for each window, and one module for each page of the settings |

## Windows

| Window | Shown | Content |
| --- | --- | --- |
| `bar` | Always after the first start, above the middle of the taskbar or Dock | The chevron, or the chatbar: settings, task or dispute, duration, send, status light with details |
| `message` | While a request is checked, and 1 or 3 seconds with its result | Loading, accepted or rejected with a reason |
| `shade-…` | On each screen while a scheduled session waits for a task | A cover over everything except the taskbar and the chatbar, with **Skip this session** |
| `session` | During a session, if the indicator is on. Not on macOS, where the menu bar has the time | Task and remaining time, at the bottom right, and above the notice of a check while there is one. Only dragging moves it elsewhere, where it then stays. It leaves while another program fills the screen |
| `settings` | When opened | Seven pages, or the [setup](#setup) |

Every window gets the same state from the engine and draws itself from it. Only the settings window takes a place in the taskbar. The others stay above other windows, and all of them except the chatbar and the settings cannot take the focus. The screening box that names what AI looks at is described under [Applications](#applications).

A request from the chatbar has an identifier. Canceling or replacing it cancels the work in the runtime, and a late answer is refused.

**Locks.** During a focus session the engine refuses what would make it weaker: removing entries of the blocklist or limiting them to sessions, changing the running schedule, model, runtime, device, context, time limits and the reset of settings. The window shows the same controls as disabled, but the engine decides. Adding entries stays possible. Ending the session unlocks everything.

**Consent.** Before the first agreement nothing is observed or restricted. Who used an earlier version and had not allowed everything that is now always on sees the agreement again, instead of being widened without a word.

### Setup

`ui/src/settings/setup.ts` takes the place of the settings until it is finished or postponed. It is loaded only then, in a file of its own. Its steps are functions of the state of the engine, such as a connected browser or a permission, so nothing polls and nothing is confirmed twice. Only the current step, finished lessons and the tested model are stored, in `state.json`. Where there is no such entry but an earlier agreement, the setup counts as finished.

- **Illustrations** (`scenes.ts`) are inline SVG in the colors of the theme. Their ordinary style is the last moment of the animation, so with reduced motion nothing is missing. Animations run a few times and end.
- **Tutorial** (`practice.ts`) draws the same controls as the chatbar and the schedule form and has its own state. It never calls the backend; the setup only notes that a lesson is finished.
- **Test of the model.** `TestModel` loads the model through the normal inference manager, with its memory limits, and sends one invented task. Any valid answer passes: it shows that the model works, not that it is good. It is unloaded after the usual 30 seconds and refused during a session. During the setup, it follows a download by itself.

**Cleanup.** There is no separate downloader. What an installation leaves behind:

| What | Result | Why |
| --- | --- | --- |
| Setup file or disk image that the user downloaded | Deleted only with the button at the end of the setup | It is the user's file |
| Folder of the updater in the temporary folder (Windows) | Deleted 20 seconds after a start, once the setup is finished | Only Eclipse uses it, and the installer may still be closing |
| Temporary model files | Deleted once the model is complete and checked | A finished download is renamed, so usually there are none |
| Unfinished model downloads | Stay | To continue them |
| Application, data, models, uninstaller, updater, setup | Stay | They are in use; the setup can be opened again without the internet |

The Windows installer writes path, size and time of its own file into the entry of the installation (`hooks.nsh`); macOS names the file of an open disk image. A file is deleted only if it is an ordinary file, outside the folders of Eclipse, with the name of a package, and on Windows with the same size and time. An interrupted cleanup is repeated at the next start. If the disk image was closed before, Eclipse does not know its file and offers nothing.

## Sessions And Background Operation

A session needs a current task and an end. A start by hand takes 1 to 1440 minutes. A schedule ends with its window.

```mermaid
stateDiagram-v2
  [*] --> NeedsTask: schedule begins without a task
  [*] --> Checking: start with a task
  [*] --> Session: schedule with an assigned task
  NeedsTask --> Checking: task added
  Checking --> Session: task is clear, or AI cannot check it
  Checking --> Unclear: task is not clear or not productive
  Unclear --> Checking: task changed
  Unclear --> Session: "Use this task anyway"
  Session --> [*]: end, or "End session"
  NeedsTask --> [*]: "Skip this session"
  Unclear --> [*]: "Skip" or "Cancel"
```

- AI checks a task only after the user started a session or a scheduled one began. The result is saved with the task until its title changes. Model-readiness waiting has a 60-second budget; inference itself uses the configured assessment timeout. AI that is off, unavailable, failing or too slow does not prevent a session: the task is "not checked" and is checked at the next start. A result counts only if nothing changed since the question was asked.
- The user has the last word: a task can always be kept as it is, and a session can always be skipped, canceled or ended.
- When a task ends while its schedule goes on, Eclipse waits for the next one: 30 seconds after the last input in the chatbar, the cover appears. A schedule that begins without a task covers the screen at once.
- While a **scheduled** session waits for a task or a clearer one, ordinary websites and applications wait too. Private websites and everything in the list of protected programs stay usable. A start by hand restricts nothing until the session begins.
- A task that is added or changed during a session counts after its check. If no valid task is left, only rules of the user apply until there is one.
- A schedule can bring its task along (`Schedule.task`). `assign` in `start.rs` then makes it the only current task, confirmed by the user, so the session begins at once. `Session.assigned_task` holds its identifier, and `refuse_weakening` refuses every action that would change, finish, remove or replace it. Both fields are optional, so files of earlier versions load unchanged.
- Of several open schedules, one with a task comes first. If schedules overlap, the next one continues the session: with its own task if that is the same one, and without the lock if it has none. With another task it begins a session of its own.
- A schedule does not interrupt a running session. It takes over afterwards if its window is still open, with the same tasks or with the one assigned to it. Ending a session skips every window that is open at that moment.
- `tick_at` runs every second. After sleep or a restart it looks only at the current time: a session whose end has passed is over. If the clock is set back, the session moves with it and does not become longer. Sessions without an end from version 0.4 receive the default length.

- **Keep AI evaluation active outside focus sessions** (off) also asks for a task outside of them. A productive one starts a focus session. A recreational one starts a leisure period: what does not belong to it is blocked, but nothing is locked, and entries that are only for focus sessions do not apply. The screen is never covered for it.

All of this runs in Rust and does not need a window. Closing the settings destroys their web view and releases its memory; the web view of the chatbar stays. With `--hidden`, which autostart uses, no settings are opened. This is a tray application, not a system service:

| Event | Result |
| --- | --- |
| Settings closed | Eclipse continues |
| **Quit Eclipse** outside of a session | Releases every restriction, ends the AI runtime and the process |
| **Quit Eclipse** during a session, also while a schedule waits for a task | Nothing ends. The item of the tray icon is disabled and says why; Command-Q and the Dock show an explanation for four seconds |
| Sign-out, restart or shutdown | Never held up, also not during a session. The session continues after the next start if its end has not passed |
| Crash, Task Manager or Force Quit | Windows and overlays disappear with the process, and nothing starts it again before the next sign-in. Runtime termination depends on successful OS lifetime binding; startup currently permits binding failure (AUD-10). The extension releases rules after its lease. Minimized windows can be restored as usual |

`Engine::can_quit` decides alone, from the same state that enforces the session, and `close` in `src-tauri/src/main.rs` is the only ordinary way out. On macOS, the Dock and scripts do not use the menu of Eclipse, so Eclipse answers the question of macOS before quitting (`core/src/platform/macos_quit.rs`). macOS adds a reason to that question when the user signs out, restarts or shuts down; then the answer is always yes.

## Decisions

For websites, the first matching row wins. Essential desktop programs have an earlier exemption, before application blocklists and limits; the shared table does not override that safeguard.

| Order | Rule | Result |
| --- | --- | --- |
| 1 | Blocklist. Each entry applies always or only during focus sessions | Block. No AI and no dispute |
| 2 | Daily limit used up | Block until midnight. No AI and no dispute |
| 3 | No session, and no scheduled one waits | Allow |
| 4 | Protected or private application, private website in a private window, or private website while row 6 applies | Allow without reading it |
| 5 | An entry from an earlier version that is always allowed | Allow. New ones cannot be added |
| 6 | A task has to be declared first | Block |
| 7 | Accepted explanation for this page or application, these tasks and this session | Allow until it expires |
| 8 | Saved decision of this session | As saved |
| 9 | AI: `PRODUCTIVE`, `NEUTRAL`, `UNPRODUCTIVE` | Block `UNPRODUCTIVE`, and `NEUTRAL` if the user chose so |
| 10 | AI off, not permitted, unavailable, too slow or invalid answer | Allow and say so |

The model only assigns a label. It never decides about enforcement, and it cannot change rules or settings.

AI needs a session, a valid task and the agreement of the first start. AI that was turned off in an earlier version stays off until the user turns it on. Every current task reaches the prompt completely; the number of current tasks is limited to ten and the application says so.

### Private Websites

Mail, banking, health and sign-in websites are registered in `rules.rs`, together with entries of earlier versions (`privacyList`) and addresses in the local network. Their pages are never read, but they follow the same rules as other websites:

- The extension asks with the sanitized address, as for every page, because entries can name a path. For a registered website the answer is `private` instead of `assess`. The page script then reads nothing, not even the title or whether there is a password field, and the worker sends empty content and no search. The application ignores content for such a page in any case.
- `visible_address` reduces the address to the host name. Only an address without one, such as `http://192.168.0.2:8080/admin`, is used as a whole, without credentials, query and fragment; the extension has cut the path at anything like a token. The rest of the address is dropped.
- `Subject::PrivateSite` has a prompt of its own. Missing details are no reason for `UNPRODUCTIVE`. `NEUTRAL` never blocks a private website, also if uncertain pages are blocked otherwise.
- One decision covers all private pages of a host. An accepted explanation does too. Both exist only in memory: they are in neither `decisions.json` nor `state.json`, a restart forgets them, and they cannot be kept for a task.
- In private windows such websites are not assessed, as before.

An extension from before this change does not know the answer `private`, so it leaves the page open without reading it.

### Daily Limits

A limit is a website pattern or a program name and a number of minutes. Limits work with and without a session and never involve AI, a task or an explanation. The extension reports every five seconds which limits the tab in use belongs to, by identifier and without an address. The engine counts the time between two ticks once per limit, no matter how many browsers report it. Gaps of more than three seconds, such as sleep, are not counted. `usage.json` holds the counters of the current day only.

If the source of the activity is missing, the limit shows why it is not tracked. Eclipse does not guess and does not treat a closed browser as an attempt to avoid a limit. Known imprecision: time counts while the page or window is in front, also if nobody is at the computer and if a session covers the page.

### Applications

After the agreement, Eclipse sees the file and name of the program in front at any time, because the blocklist, limits and the [restriction of browsers](#missing-extension) apply at any time. Titles are read only during a session with tasks, never for protected/private programs or browsers. They are not durably saved.

Windows reports a foreground change through `SetWinEventHook`; a one-second check covers the rest. A window is judged after two seconds in front. Title normalization removes all ASCII digits and several punctuation/symbol ranges, not just counters. This loses context and can make distinct titles share a cache identity. Answers are session/task-bound and rejected when their checked situation changes.

The model gets every current task, the name, the file name and, with permission, the title:

```text
Tasks:
- Writing emails

BEGIN WINDOW
Application: Visual Studio Code
Program file: Code.exe
Window: main.cpp - Example - Visual Studio Code
END WINDOW
```

On Windows, the name is the description in the version information of the program file, as in Task Manager; on macOS, the name of the application. Without one, the file name is used. The instructions ask for relevance to the tasks, not for productivity: what the title shows counts first, then the main purpose of the program. `NEUTRAL` is for programs that serve any topic, such as a chat, when no topic is shown.

A saved application decision belongs to the session, tasks, program, name, normalized title, model and prompt version. Another task changes the key; titles differing only in removed characters may not. If no title lasts two seconds, the program is judged by name after ten seconds.

On macOS, the workspace of the system tells which application is in front. The title and minimizing one window need the Accessibility permission. Eclipse asks for it only when the user turns on window titles, and uses it for nothing else. Without it, the application is hidden.

The only action is to minimize the window, or to hide the application. Eclipse never closes a program, so no unsaved work is lost. If a window returns, Eclipse waits 3 seconds, and 30 seconds after three times within two minutes. It explains itself at most once a minute.

The owner manually confirms reliable blocking of unrelated desktop applications during focus sessions, through the implemented minimizing mechanism. This confirms enforcement behavior, not perfect identification: classification accuracy is noticeably lower than for websites because only program identity and an optional title are available, not application content. This is a context limitation, not failure of minimizing/hiding, and is not a measured accuracy rate or full native acceptance.

If the user wants it (**While a page/app is checked** under General, by default **Show nothing**), a small label such as "Evaluating Steam…" appears while the model works on a page or an application in the corner of the screen, below the session indicator. It follows the check itself: it ends with the decision or a cancellation, and says for 6 seconds if there was no decision or the answer was unclear, for the same reason and application at most once in ten minutes. Known applications show nothing. On Windows, `platform/windows_indicator.rs` draws it without a web view, in a window that cannot get the focus, lets clicks through and is no entry in Alt+Tab, so it never is the program in front. On macOS the text is next to the icon in the menu bar. With **Cover the page**, the extension covers the page and the label is only for applications. With **Show a small notice**, the extension shows no second one. That something was not checked is said with every choice. A failed check is repeated after 30 seconds, then after longer pauses up to 10 minutes.

Programs with administrator rights are not affected, because Windows does not allow it.

`activity.rs` lists the protected programs: the Windows shell, sign-in and security dialogs, Task Manager, settings, uninstallers, accessibility tools, their counterparts on macOS, and Eclipse itself. They can neither be blocked nor limited. Password managers, email programs and similar ones are private: they stay open for every task unless the user blocks them. Browsers are left to the extension, unless it is [missing](#missing-extension).

### Explanations

A dispute sends the explanation with the same page to the model. An accepted one allows that page for a limited time. If AI is unavailable, the page is allowed for 10 minutes and marked as not checked.

In the settings, the user can keep an accepted page for one current task. The task then holds a digest of the page, its host name and the time, at most 50 of them. Row 7 applies to such a page whenever this task is current. The blocklist and limits stay stronger, another title for the task removes its exceptions, and pages of private windows and unchecked explanations cannot be kept.

### Incognito Windows

The order of the rules is the same, without rows 7 and 8: an Incognito page gets neither a saved decision nor an earlier exception. `engine/incognito.rs` handles these pages separately, so that the paths that save something are not involved at all. The prohibition is ECL-065, the design D-06.

| Path | Regular page | Incognito page |
| --- | --- | --- |
| `decisions.json` and its copy in memory | Label under a keyed digest, for the session | Neither read nor written |
| Accepted explanation | Exception in `state.json` until it expires | Not possible: the extension offers none |
| List of blocked pages in the chatbar | Host and time during the session | Not listed |
| Extension session storage | Policy only | Policy only |
| `ai.log` | No content | No content and no sign that it was an Incognito page |
| Prompt state in `llama-server` | The common beginning is reused by the next request | `cache_prompt: false`; afterwards the state is cleared. If that fails or takes too long, the runtime is ended before another request |
| `usage.json` | Seconds for each limit | The same counter |

The engine's `Current` entry belongs to one document/tab, with a ticket that must still match before an answer counts. The worker cancels it on departure or loss of active tab/window. A visible AI cover becomes neutral and a return starts a new check. A missing privacy designation counts as Incognito. The content script forgets its state when the page is left.

The prohibition includes the state of the model, not just saved labels. Ending the runtime after a failed clearing costs a new start, but no later request can meet the state of a private page.

Chrome lets only the user allow an extension in Incognito windows. Eclipse explains it during setup, in the settings, in the status and in the popup. Chrome restarts the extension when this changes, so pages that are already open have to be reloaded. Chrome does not show pages of a spanning extension in an Incognito tab, therefore a website on the blocklist shows Chrome's own message. The website is not contacted.

## Browsers

`apps/chrome-extension/` is the only source. Every browser of the Chromium family loads this folder as it is. `scripts/firefox-extension.mjs` makes the folder for Firefox and changes only the manifest. `browser.js` in the extension holds the one difference at run time: not every Firefox names documents, so the content script chooses a random name there.

| Browser | Extension | Evidence |
| --- | --- | --- |
| Chrome | Same folder | Automated tests with the open-source Chromium on Linux. Google Chrome itself: not run |
| Edge | Same folder | Automated tests with Microsoft Edge 159 on Linux, including InPrivate, repeated in Phase III |
| Brave, Opera, Vivaldi | Same folder | Not run. The place where Opera looks for the messaging host is not documented by a source we found |
| Firefox | Generated manifest, from version 128 | Automated tests with Firefox 162 on Linux, including private windows, repeated in Phase III |
| Safari | None | Blocked, see below |

**Finding and connecting.** Eclipse looks for installed browsers in the registry on Windows and among the applications on macOS. It registers the messaging host for each of them, in the place that browser reads. The registration names the one extension that may start the host. When a browser starts the host, Eclipse goes through the parent processes to find out which browser it is.

**Installing.** Eclipse opens the folder of the extension and names the page of the browser. The user does the rest, because browsers allow a program to install extensions only through their stores or through the policies of an organization. Firefox removes an extension without a signature by Mozilla when it is closed, so it has to be loaded again after each start. Permanent installation needs an entry in the stores of Chrome, Edge, Opera and Firefox; none exists.

**Safari** loads extensions only as part of a macOS application. That needs Xcode, a native part in Swift instead of the messaging host, and for everyday use a signature with an Apple developer account. Safari also has no counterpart for all of the rules used here. Eclipse shows Safari as not supported and restricts it like every browser without an extension. Internet Explorer is not covered and has no place in the list any more.

### Missing Extension

Without its extension, a browser would be a way around all rules for websites. `engine/browsers.rs` watches the connections (D-08), during sessions and outside of them:

| Situation | Result |
| --- | --- |
| The extension answers at least every 50 seconds | Connected. Nothing happens |
| *Installed but disconnected*: it answered before and is in use | Restricted after 2 minutes |
| *Not installed* (it never answered) or *Incomplete* (not allowed in private windows) | Restricted after 20 seconds in front, because a start takes time |
| *Not supported* | Restricted at once |
| Restricted | Minimized like a program that does not fit, with the same cool-down. The chatbar and **Connection** say why |
| **Open for 10 minutes** was chosen | The browser stays usable for that time, three times. The next three are available 24 hours after the last one |
| The extension answers | The restriction ends at once |
| No agreement yet, or a connection that cannot be assigned to a browser | Nothing is minimized. The settings show what is known |
| **Quit Eclipse** | Ends every restriction |

## Outdated Results

Pages, disputes, applications and tasks capture a revision before the question and check it under the lock before they store or apply an answer. Leaving a page/tab/session also requests runtime cancellation.

The service worker compares document, address, connection and revision again before a page receives an answer. Runs in the content script reject answers to earlier runs.

## Protocol

Version 1. JSON messages of at most 512 KiB, each with a 4-byte length, both between Chrome and the host and between the host and the application.

| Request | Purpose |
| --- | --- |
| `get_policy` | Current policy |
| `preflight {page, incognito}` | A decision without reading the page, or `assess` |
| `assess {context, page, content, incognito}` | Decision for the supplied text |
| `cancel {context}` | Stop a check. For an Incognito page, also end its current state |
| `browser {incognitoAccess}` | Whether the browser allows the extension in Incognito windows. Repeated every 15 seconds as a sign of life |
| `dispute {context, assessmentId, explanation}` | Explain a blocked page |
| `activity {limits}` | Which daily limits the tab in use belongs to |
| `open_app` | Show or start the application |
| `take_over_blocking {}` | Move the older popup blocklist to desktop ownership before retiring legacy rules |

`page` has the sanitized address and a SHA-256 page key derived from a normalized address (not a reversible copy of the full raw address). `content` has title, description, headings, recognized search and text sample. Requests are `{v, id, type, payload}`, answers `{v, replyTo, ok, payload | error}`. The events `policy` and `host` are pushed. Malformed, oversized and unknown fields are refused, also by the host while the application is not running. The largest configuration that can be saved fits into one message. The fields `gate` and `limits` of the policy are optional for the extension, so that it still works with version 0.4 of the application.

## AI Runtime

`llama-server` is a separate process, so a crash does not end Eclipse. It listens on a random loopback port and requires a random key that is passed through its environment. A grammar allows only the three labels. The page is marked as untrusted data in the prompt, and characters that could form control tokens are replaced.

`runtime.json` pins the llama.cpp release/commit and the archives with their checksums: Vulkan for Windows x64, Metal for macOS arm64. `scripts/build-cuda.ps1` builds the additional CUDA backend; the bundle collector adds it when available, otherwise warns that CUDA is absent. The CPU backend remains available. Inclusion of a backend does not establish compatibility or measured inference on a GPU family. Models are not bundled and never downloaded without being asked for. The recommendation remains Qwen3.5-4B Q4_K_M; there is no default selected model path.

Before loading, the manager asks llama.cpp for its devices and estimates RAM and dedicated GPU memory for whole-GPU, split and CPU-only placement. Dedicated GPUs precede integrated GPUs and CUDA precedes Vulkan. Integrated GPUs and unified memory count as ordinary system RAM, not as an additional budget. What llama.cpp reports for them is a limit, for Metal the working set that Apple recommends for one program, and Eclipse never calls it free memory. The estimate uses the layout in the model header, including the size of the recurrent state, the context length and measured working memory of the pinned release; it is not a guaranteed limit. On the CPU, Eclipse uses the faster arrangement of the weights if there is room for it and the compact one (`--no-repack`) otherwise.

Free RAM is sampled for planning and again before placement attempts, not literally once. Eclipse is already running then, so its own memory is not counted again. Admission checks are distinct from pressure supervision after startup. Values below use 1024 × 1024 bytes, like Task Manager:

| Placement | Free RAM needed to load | While it runs |
| --- | --- | --- |
| Whole model on a dedicated GPU | 600 MB, without a reserve | No limit for RAM. Only a real failure ends it |
| Shared between GPU and CPU | 640 MB, the embeddings, the layers on the CPU, and the reserve | AI pauses if less than the reserve stays free |
| All layers on a GPU, but the file has weights that always stay in RAM | 640 MB, these weights and the reserve | the same |
| CPU, integrated GPU, unified memory | The whole model, context, working memory and the reserve | the same |

The RAM reserve defaults to 768 MiB. macOS reports its memory pressure, which decides there instead: see [Memory on macOS](../platforms/macos-port.md#memory). The 600 MiB dedicated-GPU admission threshold is based on one owner's observed loading increment, not a universal memory cap; see the [validation record](../../tests/manual/phase-ii-validation.md#memory-with-a-dedicated-gpu). Combining that threshold with the same machine's roughly 250 MiB application use gives about 850 MiB before startup, not a general minimum specification. Eclipse logs startup free RAM but does not refuse to start solely on that reading; non-AI functions remain available.

GPU memory is a separate condition and is watched while the model runs. Pressure settings are configurable: defaults are a 256 MiB free-VRAM floor, six seconds of sustained pressure and a 60-second cooldown before retry. A low reading is a resource signal, not proof of which other program caused it.

With too little memory, AI pauses, identifies RAM or GPU pressure, and retries after the configured cooldown (one minute by default). On macOS, the cooldown follows red pressure and doubles when red comes back in the same session. If llama.cpp is refused memory while loading, the start fails with the same distinction. After four failed starts, with growing pauses, Eclipse waits for **Try again** or the next session. While weights load into RAM, the start stops if less than half the reserve remains for three seconds, or on macOS if the pressure is red for as long. Whole-model dedicated-GPU loading does not use that RAM-reserve stop.

Without a reserve, Windows may move memory of other programs to the page file while the model loads, which can slow the computer for a moment.

A check has the time set by the user. Waiting for other requests is not counted as a failure of the model. After three checks in a row without an answer in time, the manager asks the runtime itself: if it answers within 45 seconds it stays loaded, and Eclipse says that the model is too slow for the limit; otherwise it is restarted. A runtime that ended or gives invalid answers is restarted after a growing pause. After four failures it waits for the user, a changed setting or the next session. Ten minutes of successful work clear earlier failures.

On the CPU, pages have a prompt slot of their own and all other questions use a second one. Requests still run one at a time. Otherwise each question about an application or a task would replace the instructions for pages, and the next page would take about twice as long. The second slot needs about 185 MiB and is left out if RAM is short, on a GPU, which reads the instructions quickly, and with a runtime of the user.

The estimate was compared with what `llama-server` used on the CPU for the five larger models on the list, with their real headers and empty weights: at most 84 MiB too low and 225 MiB too high, for 2.5 to 5.9 GB. [Validation](../../tests/manual/phase-ii-validation.md#models) has the numbers. On a real GPU, only the totals reported by a user are known. If llama.cpp says that all layers are on the GPU but most weights are in RAM, as on a virtual Mac, Eclipse reports the real share.

llama.cpp identifies devices by its own index and name, without a hardware address. Eclipse matches GPU performance counters by name; equal names use the lower free-memory value and unmatched counters remain unknown. Integrated-device classification also uses name heuristics, not authoritative hardware-type identification. Shared/unified memory must not be double-counted as dedicated VRAM; real hardware mapping remains an acceptance limitation. Only the selected GPU is supervised.

**Automatic** falls back to the CPU and says why. **GPU only** never runs on the CPU alone: llama.cpp must report layers or model memory on the GPU, otherwise the start fails. Zero GPU layers with this setting is refused as a contradiction. Repeated GPU failures lead to the CPU in Automatic and to an error with GPU only.

Memory options of the included llama.cpp:

| Option | Reason |
| --- | --- |
| `--gpu-layers all`, `--override-tensor` for `token_embd` | Used if the whole model fits. llama.cpp otherwise keeps the embeddings in RAM. The output layer of the recommended model uses the same copy, so they count once |
| `--fit on` | Used if it does not fit: llama.cpp chooses the number of layers |
| `--load-mode none` on a GPU, `dio` on the CPU | No memory-mapped second copy. Measured on the CPU: 3068 instead of 5136 MiB |
| `--no-repack` | Only if RAM is short. Saves about 340 MiB on processors with AMX and nothing on others |
| `--ctx-checkpoints 2` | Limits retained state checkpoints while enabling prompt reuse. None would save 78 MiB and slow down each request by half |
| `--cache-ram 0` | Disables the additional prompt cache, not active slot state or retained checkpoints; private clearing is a separate operation |
| `CUDA_VISIBLE_DEVICES=-1`, `VK_LOADER_DRIVERS_DISABLE=*` in the environment of the process | Set for the interface the start does not use. llama.cpp otherwise loads the drivers of every GPU and, with CUDA, creates a context in RAM and GPU memory even for the CPU. The search for GPUs still sees all of them |
| `--parallel 2`, `--kv-unified`, 1024 more tokens | On the CPU with enough RAM: a second slot for questions about applications and tasks. Otherwise `--parallel 1` |

Smaller batches and a quantized context were measured and not adopted: they save at most 50 MiB and take twice as long. The measurements are in `tests/manual/phase-ii-validation.md`. Historical Ollama measurements under `evaluations/` are not measurements of this production runtime.

The window shows the expected memory (estimate), what llama.cpp reports, and the memory of the process as measured by the system, each named as such. `ai.log` in the data folder also records the GPUs found, free memory, failures and measurements. It is limited to about 128 KB and contains nothing about pages, tasks or folders.

The model loads for a session and is released at its end unless the user configures a delay. During a session it normally remains loaded, subject to startup/pressure supervision and retries. Eligibility is distinct from residency: outside a session, new classification is gated and running work is canceled. A failed deletion of saved labels on disk is retried, not reported (AUD-07). **Always keep the AI model loaded** keeps it between sessions.

The model file is reinspected when its path/size/time changes. Device discovery, loading and requests have cancellation/time limits; a new runtime waits for the previous process to end. Crash-linked cleanup uses a Windows job object, Linux parent-death signal or baseline macOS watcher when binding succeeds. Binding failure is logged but does not prevent startup, so runtime termination after every crash is not guaranteed (AUD-10).

### Model Library

`library.rs` lists seven models that were evaluated for Eclipse and whose license was checked. Each has its number of correct decisions among 60, measured with Ollama, or for Qwen3.5-2B and 0.8B with the offered file and the prompt of Eclipse. Those two are for little memory, carry a warning about what they miss, and are never proposed as the best model. A file the user chooses is called what it is: not evaluated.

- **Fit.** The catalogue uses device discovery, approximate model size and default layout with RAM minus 3 GiB and 90% of total GPU memory. Actual placement uses inspected GGUF layout and current resources. The shared placement function does not make catalogue fit a precise prediction. If the recommendation is estimated not to fit, another is proposed; the user decides.
- **Download.** For Qwen3.5-2B and 0.8B, the revision, file, size and SHA-256 are part of the source, and nothing is looked up. For the others, a user-requested Hugging Face API lookup obtains public origin metadata before model bytes. The client identifies itself as `Eclipse`, suppresses Referer and follows bounded redirects without an HTTPS downgrade; redirected file delivery is not restricted to one hostname. Eclipse rejects contradictory license tags, checks disk space when available, and records repository/revision/filename/size/SHA-256. Missing license tags are accepted, not a full license-text/NOTICE check (AUD-03). Retries use 2, 5, 15, 30 and 60 seconds. Partial files survive restart and can be continued when requested; restart does not automatically resume them.
- **Check.** Size, SHA-256 and GGUF header have to be right. Otherwise the file is deleted and not used.
- **Afterwards.** The model is selected unless the user chose another meanwhile. Later offline recognition uses origin metadata and matching size, not a fresh checksum at every discovery. Eclipse deletes only files it downloaded. There is no search for new versions.

GGUF use depends on application header validation and the selected llama.cpp runtime. No universal model compatibility, accuracy, latency or hardware claim is made. See ECL-057 to ECL-060 for intended runtime obligations.

## Loss of the Connection

- Eclipse is quit, or the user signs out on macOS: it first publishes a policy without rules, and the extension releases them. Independent popup rules remain unchanged.
- The connection is lost: overlays of AI and of a waiting session are cleared. The blocklist stays until the end of the session and at most 30 minutes. Used-up limits stay at most 30 minutes and not longer than the day. An alarm checks this once a minute, so the release can be up to about a minute late, or later while the computer sleeps.
- Chrome refuses a change of its rules: the extension repeats it after 1, 5 and 15 seconds and then once a minute. The popup says so.
- Eclipse starts again: it continues a session that has not ended.
- During a session without a connection, the chatbar says that websites are not covered. It does not blame the user, because a closed Chrome is normal.

## Privacy and Security

- There is no telemetry or remote assessment service. Local inference uses loopback HTTP to `llama-server`. User-requested model downloads contact Hugging Face for public metadata and model bytes; no task, page, local user identifier or hardware data is sent, but the service sees network metadata such as the IP address. Build/install prerequisites are separate: for example, the WebView2 installer may download Microsoft's runtime when missing.
- Reading page content and window titles requires a session, a valid task and the agreement of the first start. Outside of sessions no content is read.
- A build with an address for updates opens it once a day and on request. The request contains nothing about the user. A file without the right signature is refused.
- [Incognito windows](#incognito-windows) require the browser's permission. Separate current-page paths avoid saving anything.
- The excerpt sampler excludes form values, editable/hidden text and frames. A visible password/OTP field, or unavailable visibility API, skips collection; a hidden password field alone does not trigger that guard. Only the tab in use is assessed. Headings follow the same rules.
- Addresses lose credentials, query and fragment before they leave the extension.
- Raw page text/explanations are not written to disk/logs. Saved decisions contain keyed labels/timestamps; state/backups hold authorized tasks/rules/recovery/settings/temporary overrides. Ordinary UI changes have durable-save checks, but dispute acceptance does not report every save failure to the browser, and usage/cache deletion failures can leave auxiliary data awaiting retry without a caller-visible failure (AUD-07). The [data inventory](../requirements.md#data-governance) owns intended retention boundaries.
- The named pipe accepts only the same Windows user and no remote clients. Both sides prove that they know a key from the private data folder. Other programs of the same user are not a boundary: they could also read that key.
- The browser starts the host only for the extension IDs in its registration, and the application checks the ID again.
- The web view has a strict content security policy and can call only the commands in `src-tauri/src/main.rs`. File paths come from native dialogs.
- During a session, Eclipse cannot be quit by an ordinary click, but the session can be ended or skipped at any time. Ending the process by force, uninstalling and disabling always work. This is intentional.

## Known Limits

- Safari, Arc and other browsers without the extension are recognized and restricted, but not covered. Applications are covered by program and title, not by content.
- Desktop application classification is less accurate than website classification according to the owner, because the available context is narrower. Reliable enforcement of a decision is separate from whether that decision is correct.
- Reports about failed saving of auxiliary files and the start of the runtime without a binding to Eclipse remain [open findings](../requirements.md#open-audit-findings), distinct from classifier accuracy limitations.
- A second profile of a browser without the extension is not noticed while another profile of the same browser is connected.
- The list of private websites cannot be complete. They are judged by their name alone: what someone does there is unknown, and a registered path such as `facebook.com/messages` is judged as `facebook.com`.
- A page can remove or cover the overlay with enough effort. The overlay is an aid for the user, not a security boundary.
- Content that changes without a new address or title is checked again after some seconds, and less often on pages that change all the time.
- Websites can detect the extension through its block page.

## Platform Boundaries

Platform-independent decisions, schedules, protocol models and inference supervision remain in `core/`; OS primitives stay explicit in `platform/` and shell/build/installer code. Windows named pipes, registry registration, job objects, NSIS and DLL collection are current Windows implementations, not portable contracts.

The foreground window has a trait (`activity::Desktop`) with implementations for Windows and macOS. Without one, the settings say that applications cannot be seen.

On macOS, `npm run bundle:mac` makes an application for Apple Silicon with llama.cpp and Metal. It has only a local signature, so macOS warns before the first start, and permissions may have to be given again after each build. CI builds and starts it on a virtual Mac. Nobody has used it on a real one. Open work is in the [roadmap](../roadmap.md#macos). Computers without discrete GPUs require CPU/integrated-device validation, not an assumption that dedicated VRAM exists.
