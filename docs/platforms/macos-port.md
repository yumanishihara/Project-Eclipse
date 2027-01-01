# macOS port

What the desktop application does differently on macOS, what was tested and how, and what is open. Everything else works as described in the [architecture](../architecture/desktop.md) and the [guide](../desktop-guide.md). Status: 2027-01-01, version 0.4.1, branch `feat/macos-port`.

**On a physical Mac, only one start is known**: on a MacBook Air M1 with 8 GB, the application ran, and refused the model for lack of memory. No model has answered there yet. All other macOS results below come from virtual Macs of GitHub Actions. They show that the program works with the real macOS, but not how fast it is, how much battery it needs, or how it behaves over days. Support for a specific Mac, including the MacBook Neo, is not claimed.

## Structure

The application is the same Tauri 2 and Rust program as on Windows. Sessions, decisions, limits, disputes, storage, the user interface and the extension are shared. Code for macOS is only here:

| Place | Content |
| --- | --- |
| `core/src/platform/macos_desktop.rs` | Application in front, titles, minimizing and hiding, permission |
| `core/src/platform/macos_quit.rs` | The question of macOS before quitting, for example from the Dock |
| `core/src/platform/unix.rs` | Messaging between processes, memory, llama.cpp as a child process, browser folders |
| `core/src/inference/resources.rs` | Rules for a GPU that shares its memory (`is_unified`, `Pressure`) |
| `src-tauri/src/main.rs` | Dock, menu, quitting, disk image |
| `ui/src/settings.ts` | Words that differ, by `platform` in the snapshot |

## Behavior

| Area | Windows | macOS |
| --- | --- | --- |
| Without a window | Icon in the notification area | Icon in the menu bar, and no place in the Dock |
| Application in front | Foreground window | `NSWorkspace`: name, bundle identifier, place. At once and every second |
| Recognizing it | File name | File name; well-known applications by their bundle identifier, also if they were renamed |
| Window titles | During a session | The same, and needs the permission "Accessibility" |
| Unrelated application | Its window is minimized | With the permission, its window leaves full screen and is minimized. Without another visible window, or without the permission, the application is hidden as with Command-H |
| Protected programs | By name | By name, and everything in `/System/Library/`, such as Finder, Dock and sign-in dialogs |
| Application that does not react | Message in the chatbar | The same, with a hint about the permission if it is missing |
| GPU | CUDA, Vulkan | Metal |
| Memory | RAM and GPU memory separately | One number. On yellow memory pressure, 256 MB have to be left when a model is loaded |
| llama.cpp after a crash of Eclipse | Ends (job object) | Ends (a small watching process) |
| Start at sign-in | Registry | `~/Library/LaunchAgents/Eclipse.plist` |
| Chrome extension | Folder opens | Folder is selected in Finder, to be dragged onto the page of the browser |
| Installation | Installer | Disk image or archive |
| Safari | – | Not supported, and minimized like every browser without an extension |

Eclipse never closes an application, its windows or its documents. It reads neither the screen, nor keys, nor other contents of a window. The bundle identifier stays in memory, is not saved and is not part of what the model sees.

### Permissions

| Permission | For | Without it |
| --- | --- | --- |
| Accessibility | Title of the window in front, minimizing one window, leaving full screen | Names still work. The whole application is hidden |

Eclipse asks for it only when the user chooses **Ask for permission** under **Settings → Connection**. It needs no permission for screen recording, input monitoring, automation or full disk access.

macOS ties the permission to the signature. Without an Apple developer certificate, every new version looks like another program: remove Eclipse from the list with "−" and allow it again.

### Memory

The CPU and the GPU of a Mac use the same RAM, so the model is counted once. This differs from Windows:

- macOS keeps little memory free on purpose. Eclipse asks it for its memory pressure, which Activity Monitor shows in green, yellow and red. That color decides:

  | Pressure | Load a model | Model already loaded |
  | --- | --- | --- |
  | Green | If it fits | Stays |
  | Yellow | If it fits and 256 MB are left | Stays, however little memory is free |
  | Red | Never, also not after "Try again" | Unloaded after 6 seconds (`sustained_seconds`) |

  The reserve of other systems (`ram_floor_mib`) is not used. Red for 3 seconds stops a start that is already running.
- After red, Eclipse waits until the pressure was not red for the time in the settings (`cooldown_seconds`, 60 seconds), and only red starts this again. Then the same rules apply, so yellow is enough. Each time red ends the model or a start again in the same session, the wait doubles. A new session, "Try again" and another model set it back to the usual time, but do not skip it.
- While a model does not fit, Eclipse compares the memory every second with the GPUs that it already knows. It starts llama.cpp only when the model fits, and does not look for GPUs again.
- Available memory is free memory, files that macOS may drop, and, on green, half of the memory that programs have not used for a while.
- llama.cpp reports an amount of GPU memory, for example 5460 MB on an M1 with 8 GB. This is `recommendedMaxWorkingSetSize` of Metal less `currentAllocatedSize`, which counts only llama.cpp itself (`ggml_metal_device_get_memory` in b13735). It is a recommended limit for one program, **not free memory**, and hardly changes when the RAM is full. Eclipse calls it a limit and compares the model with it and, separately, with the available RAM.
- On an Apple GPU, all layers are used if they fit. Dividing the model between GPU and CPU would hold a part of it twice.

A model that does not fit is not loaded. Eclipse says so and tries again later; the blocklist and limits continue.

| With context 2048 | For the model, on green | With 256 MB left, on yellow |
| --- | --- | --- |
| Qwen3.5-4B | 3061 MB | 3317 MB |
| Qwen3.5-2B | 1536 MB | 1792 MB |
| Qwen3.5-0.8B | 822 MB | 1078 MB |

**The first report from a physical Mac**, a MacBook Air M1 with 8 GB: 6.80 GB were used, 1.12 GB were cached files and the pressure was yellow, which leaves about 1.2 GB. In a second reading, 6.84 GB were used and 1.10 to 1.28 GB cached, and Eclipse showed 1261 MB as free, so it counts the cached files as it should. Refusing Qwen3.5-4B was right, also without the reserve. Calling the 5460 MB "free GPU memory" was wrong and is corrected.

## Tests

| What | How | Result |
| --- | --- | --- |
| Shared logic and the calls to macOS | Rust tests, macOS 26 on a virtual Mac | Passed |
| Hiding Calculator, one of two TextEdit windows, and a window in full screen; the user brings them back; nothing is closed | `core/tests/macos.rs` with real applications | Passed |
| A session keeps a blocked application away, after 0.6 to 1.3 seconds, and nothing is restricted without the permission or after the end | Same, with the real observation and a simulated model | Passed |
| Disk image, installation, Dock, menu, closing, reopening, hidden start, quitting during a session, crash, removal | `tests/integration/macos-app.sh` | Passed |
| Chromium with the extension and the messaging host, including Incognito windows | `npm run test:browser` | Passed; the tests for Firefox were skipped, because it was not installed |
| llama.cpp with Metal and on the CPU, with a random test model | `core/tests/llama.rs` | Passed |
| Recommended model | Started by hand, see below | Ran with 7 GB in 7 of 8 attempts while little else ran; refused when other programs held 2.5 GB |
| Windows and Linux | The same tests as before the port | Passed |

Simulated: the model in the browser and session tests. Checked only by hand in pictures: how the two windows look.

**Not tested**: a physical Mac; Google Chrome, Edge, Brave, Opera and Vivaldi themselves; Firefox on macOS; macOS 13.3 to 15 on Apple Silicon; sleep and waking up; signing out; starting at sign-in; several or scaled displays; Spaces and Stage Manager; VoiceOver; a switch of the permission while Eclipse runs; updating over an older version; the warning of macOS for a downloaded application.

### The recommended model

Qwen3.5-4B, Q4_K_M, SHA-256 `00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4`, context 2048, the first 30 cases of `evaluations/production_test_cases.json`, on a virtual Mac with 3 cores of an M1 and 7 GB. The cases only show that the answers are the usual ones. They replace no evaluation.

| | On the virtual GPU | On the CPU |
| --- | --- | --- |
| Memory of llama.cpp | 3540 MB | 3600 to 3730 MB |
| Estimate of Eclipse | 3061 MB | 3751 MB |
| Time of a check, median of 30, in each run | 6.1, 7.2, 6.4 and 3.6 s | 1.6, 2.1 and 2.7 s |
| Longest check | 20 s, the limit | 15 s |
| Checks without an answer | 1 of 120 | 0 of 90 |
| Correct decisions | 30 of 30 in each run | 30 of 30 in each run |
| Memory pressure | Yellow for some seconds while loading, then green | The same, with up to 206 MB in swap |

In a fourth run, the model was refused on the CPU directly after the measurement on the GPU, because only 1885 MB were available at that moment. The application tries again by itself; this measurement does not. Why the memory was not free yet was not investigated, so 7 GB are **not reliably enough**.

With other programs holding 2.5 GB, 2258 MB were available. Eclipse refused to load the model, because about 3061 MB are needed, and said so. An attempt to leave the weights in the model file then was given up: it used only 600 MB, but a check took 16.5 s and 14 of 30 ended without an answer.


- The virtual GPU is not the GPU of a Mac: llama.cpp kept most of the weights on the CPU there. Its time and memory say nothing about a physical one. Whether the estimate is too low there too is open.
- llama.cpp reported "33 of 33 layers on the GPU" there, although the GPU held 498 of 2603 MB. Eclipse now says how much of the model is on the GPU. The same line in the settings shows on a physical Mac whether Metal is really used.
- No browser was open. That 8 GB are enough for daily work is a target, **not a result**. With many tabs, a refusal is likely.

### Little memory

`tests/integration/macos-model.sh` measures each model alone, and then while another program holds so much that macOS shows yellow. Measured on virtual Macs in two runs, 30 cases each, in the job for the models in `ci.yml`. The reserve of 256 MB is the smallest that the settings allow.

| Model and memory of the Mac | Reserve | Result on yellow |
| --- | --- | --- |
| Qwen3.5-0.8B, 7 GB | 768 MB | Loaded, 970 to 977 MB, 0 and 86 MB in swap |
| Qwen3.5-2B, 7 GB | 768 MB | Refused twice: 1697 and 1779 MB available, 2304 MB needed |
| Qwen3.5-2B, 7 GB | 256 MB | Once loaded, 1885 MB, **796 MB in swap**, red for about a second. Once refused: 1596 MB available, 1792 MB needed |
| Qwen3.5-4B, 7 GB | 768 MB | Refused: 1281 MB available, 3829 MB needed |
| Qwen3.5-4B, 14 GB | 768 MB | Started on green, then yellow: 3540 MB, **975 MB in swap** |

These runs are from the time when the reserve of the settings also applied on yellow. They show that 768 MB probably prevented swapping. The owner decided for 256 MB on 2027-01-01, so that AI stays usable with 8 GB. More swapping is the price, and how much a physical Mac bears has to be measured with the [manual check](../../tests/manual/desktop-acceptance.md#with-a-heavy-application). A start on green can cause swapping too, as the last row shows.

## Limits

- macOS hides applications, not every window. An application can refuse, or bring itself back to the front. Eclipse repeats its reaction with growing pauses and then says that it does not work. It uses no force.
- An application in full screen needs two steps, and is visible for a few seconds longer.
- An application that the user renamed is another one for the lists, unless Eclipse knows its bundle identifier.
- Everything in `/System/Library/` stays usable, even if the user enters it as blocked.
- A browser that is not connected is only minimized or hidden as on Windows. Safari cannot be checked.
- Extensions are loaded by hand in developer mode, as on Windows.
- The icon in the menu bar has colors and does not adapt to the menu bar.
- Screens with more than one display: new windows use the size of the main one.

### Intel

Not offered. The llama.cpp release that Eclipse uses has files for macOS only for Apple Silicon. With llama.cpp compiled from the same source, for the CPU only, the application was built for Intel and passed the same tests on a virtual Mac with macOS 15. The recommended model was not measured there. The steps are in the job `macos-intel` of `.github/workflows/ci.yml`; `prepare-bundle.mjs` needs `--runtime <folder>` on Intel. Supporting it would mean to compile and maintain this runtime.

## Build

On a Mac with Apple Silicon, Rust, Node.js and the Xcode command line tools, in `apps/desktop`:

```sh
npm ci
npm run bundle:mac
```

Results in `build/release/bundle`:

| File | Content |
| --- | --- |
| `macos/Eclipse.app` | The application |
| `macos/Eclipse_<version>_arm64.zip` | The same as an archive |
| `dmg/Eclipse_<version>_aarch64.dmg` | Disk image |

They contain the messaging host, both extensions, llama.cpp with Metal and the licenses. No model is included. llama.cpp is downloaded from its release and compared with the SHA-256 in `runtime.json`; models are compared with the SHA-256 that Hugging Face publishes.

CI builds the same files on every push to the branch. They are attached to the run as `eclipse-macos-unsigned` for 14 days. Nothing is published.

### Signature

The files have only an ad-hoc signature, without a name. They are **neither signed by an Apple developer nor notarized**. macOS blocks the first start after a download; the user has to allow it under **System Settings → Privacy & Security**.

To sign and notarize, an Apple developer account (paid) and its certificate "Developer ID Application" are needed. Prepared, but never tried:

```sh
export APPLE_SIGNING_IDENTITY="Developer ID Application: Name (TEAMID)"
export APPLE_ID="..." APPLE_PASSWORD="..." APPLE_TEAM_ID="..."
npm run bundle:mac
```

`scripts/prepare-bundle.mjs` then signs llama.cpp, and Tauri signs the rest, sends it to Apple and attaches the answer. Check the result with `spctl --assess --type execute --verbose "Eclipse.app"`. `APPLE_PASSWORD` is an app-specific password; never put it into the repository.

### Removal

1. In the settings of Eclipse, turn off **Start Eclipse when you sign in**, and quit it.
2. Disconnect the browsers: `"/Applications/Eclipse.app/Contents/MacOS/eclipse-native-host" --unregister`
3. Delete the application, and the extension in each browser.
4. To delete tasks, settings and models too, delete `~/Library/Application Support/ProjectEclipse`.
5. Remove Eclipse under **Privacy & Security → Accessibility**.

## Acceptance on a Mac

Note the model, chip, memory and version of macOS. Use tasks and pages without private content.

**Installation**

- [ ] Opened from the disk image, Eclipse asks to be moved to **Applications** and connects no browser.
- [ ] Installed and allowed in the system settings, it starts. The window fits on the screen and is not behind the Dock.
- [ ] Closing the window removes Eclipse from the Dock. The icon in the menu bar stays and opens the window again.
- [ ] Copying, pasting and undoing work with the keyboard. Command-comma opens the settings.
- [ ] Light and dark appearance, a second display and a scaled one look right.

**Browsers**

- [ ] In Chrome, the folder can be dragged from Finder onto the page of extensions, and Eclipse shows **Connected**.
- [ ] A blocked website, an unrelated page, an explanation and the end of a session behave as on Windows.
- [ ] Allowed in Incognito, pages there are checked. Afterwards `~/Library/Application Support/ProjectEclipse` contains nothing about them.
- [ ] After quitting Chrome or Eclipse and opening it again, they connect by themselves.
- [ ] The button in the extension opens Eclipse.

**Applications**

- [ ] Without "Accessibility", a blocked application is hidden, and comes back from the Dock with its content.
- [ ] With it, only the window in front is minimized. A window in full screen leaves it first.
- [ ] An unsaved document is unchanged after this.
- [ ] Finder, Dock, System Settings, Activity Monitor, VoiceOver and the window to force applications to quit are never hidden.
- [ ] Taking the permission away during a session causes no error.
- [ ] During a session, and while a schedule waits for a task: **Quit Eclipse** in the menu of the icon is disabled and says why. Command-Q with the settings open, and **Quit** in the Dock, show an explanation, and Eclipse goes on.
- [ ] Directly after the session, all three work and end every restriction at once.
- [ ] During a session, signing out, restarting and shutting down are not held up. Force Quit ends Eclipse, `llama-server` and every cover, and it does not start again by itself.

**Model**

- [ ] Eclipse downloads the recommended model and uses the GPU (Metal).
- [ ] In Activity Monitor, note the memory of `llama-server`, compressed memory, swap and the memory pressure while loading, checking and idle, without other programs and with ten tabs.
- [ ] Note the time of ten checks. Is the Mac pleasant to use meanwhile?
- [ ] After the session the memory is free again. After ending Eclipse by force in Activity Monitor, `llama-server` ends too.

**Every day**

- [ ] Starting at sign-in opens no window, and a schedule starts on time.
- [ ] After an hour without a window and after sleep, sessions, limits and the browser still work.
- [ ] A new version over the old one keeps tasks and settings. Note whether the permission had to be given again.

## Changes for other documents

The audit of the documents was merged into `main` at `9f52283` and is included here. These changes describe the port and are to be made once it is merged. They are not part of this branch.

| Document | Change |
| --- | --- |
| `README.md` | "Early version for macOS": link to this document |
| `docs/desktop-guide.md` | Installation from a disk image; removal (steps 2 and 5 above are missing); permission after an update; menu bar instead of notification area |
| `docs/architecture/desktop.md` | Platform table, reaction on macOS (full screen, hiding, `/System/Library/`), bundle identifier, memory pressure and unified memory, Dock and menu, `bundle:mac` with disk image and archive, CI jobs |
| `docs/architecture/overview.md` | Status of macOS; the sentences about a concurrent port, as in `AGENTS.md`, `docs/desktop-guide.md`, `docs/requirements.md` and the checklist |
| `apps/desktop/THIRD-PARTY.md` | Nothing new: the port adds no dependency |
| `docs/requirements.md` | ECL-061, ECL-062 and ECL-063: new evidence and what is open. ECL-048 and ECL-059: unified memory and memory pressure. AUD-10: on macOS, the watching process now also covers the search for a GPU; a failed binding is still possible. D-03 is done: the owner approved the bundle identifier and the location of a macOS application on 2027-01-01 |
| `docs/roadmap.md` | The row "macOS compatibility" and the section "macOS": disk image, virtual tests and a first measurement are done; Intel was investigated |
| `tests/manual/desktop-acceptance.md` | Replace the section "macOS" with a link to the list above, or move the list there |
| `AGENTS.md` | Besides the above, only if `docs/platforms/` becomes a permanent place for documents |

## Changes in Phase III

- The application is called `Eclipse.app`. That is also the name of the Eclipse IDE: whoever has both has to rename one or keep them in different folders. The identifier `com.project-eclipse.desktop` and the data folder stay.
- An entry for starting at sign-in with the earlier name is replaced at the first start from **Applications**. The old `Project Eclipse.app` has to be moved to the Trash by hand, because macOS has no installer that could do it.
- The chatbar, the covers and the answers are windows of their own. Eclipse is in the Dock only while the settings are open.
- The remaining time and the notice of a check are next to the icon in the menu bar.
