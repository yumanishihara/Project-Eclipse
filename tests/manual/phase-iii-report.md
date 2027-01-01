# Phase III Report

What was built on the branch `phase-iii`, how it was tested, and what is open. The requirements are [ECL-070 to ECL-091](../../docs/requirements.md#phase-iii). The branch starts at `32f4c5d` and is not merged.

**Kinds of evidence.** *Simulated*: automated tests with an invented model, and for applications an invented desktop. *Real model*: llama.cpp b13735 with Qwen3.5-4B Q4_K_M. *Native*: the built application on a real system; here Linux on a virtual screen, and Windows and macOS on the virtual computers of GitHub Actions. **Nobody has used this version on a personal computer yet.**

## Requirements

| Requirement | State | Evidence and what is missing |
| --- | --- | --- |
| ECL-070 Name and appearance | Implemented and verified | Window tests and screenshots, light and dark. Replacing "Project Eclipse" on Windows is a step of the installer test |
| ECL-071 Settings window | Implemented and verified | Window tests against the real engine |
| ECL-072 General settings | Implemented and verified | The same |
| ECL-073 Schedules | Implemented and verified | Engine tests with a controlled clock, window tests |
| ECL-074 Blocklist | Implemented and verified | The same. The list of installed applications needs a look on real computers |
| ECL-075 Blocking | Implemented and verified | Engine and browser tests, real model |
| ECL-076 AI outside focus sessions | Implemented and verified | Engine tests |
| ECL-077 Local AI settings | Implemented and verified | Window tests, real model on a CPU and on virtual Macs. Real GPUs are open |
| ECL-078 Advanced settings | Implemented and verified | Engine and window tests; [smallest context](#smallest-context) |
| ECL-079 Locks during a session | Implemented and verified | Engine tests, and browser tests that try it |
| ECL-080 Migration | Implemented and verified | Tests with files of earlier versions |
| ECL-081 Browsers | Partially implemented | Six browsers are implemented. Tested: Chromium on three systems, Edge 159 and Firefox 162 on Linux. Google Chrome itself, Brave, Opera and Vivaldi were not run. **Safari is blocked**: it needs Xcode and an Apple developer account. **Stores are blocked**: they need accounts of the owner |
| ECL-082 Connection states | Implemented and verified | State tests with a controlled clock |
| ECL-083 Restriction of uncovered browsers | Implemented, not fully verified | The same. Minimizing a real browser on Windows or macOS was not seen |
| ECL-084 Chevron, ECL-085 Chatbar | Implemented and verified | Window tests, real application on Linux. The place above a real taskbar and Dock needs a look |
| ECL-086 Answers | Implemented and verified | The same, with the real model |
| ECL-087 Mandatory task | Implemented, not fully verified | Real application on Linux. The blur of Windows and macOS was not seen |
| ECL-088 Session indicator | Implemented, not fully verified | Real application on Linux, moved and opened. Full screen and several screens were not seen |
| ECL-089 Screening box | Implemented, not fully verified | Test with the real window on Windows in CI; its look was not seen |
| ECL-090 Updates | Partially implemented | Finding, downloading and refusing a changed file were tested in the real application with a temporary key. **Blocked**: an address and a key of the owner. Installing from within Eclipse was not run |
| ECL-091 First start | Implemented and verified | Window tests, real application on Linux |

Corrected on the way: AUD-01, 02, 05, 06, 08 and 09 in the [register](../../docs/requirements.md#corrected-implementation-defects). Still open: AUD-03, 04, 07 and 10.

## Automated tests

| Command | Where | Result |
| --- | --- | --- |
| `npm test` | Linux | 191 passed |
| `cargo test --workspace --features eclipse-core/mock-provider` | Linux | 258 passed. CI also runs the core on Windows and macOS |
| `cargo clippy --workspace --all-targets -- -D warnings` | Linux, Windows, macOS | No findings |
| `npm run test:browser`, Chromium | Linux, Windows, macOS | 90 passed on Linux: 25 for the windows of Eclipse, 65 for the extension. CI runs the same suites |
| The 65 for the extension in Microsoft Edge 159, with InPrivate | Linux | 65 passed |
| `firefox.test.mjs` in Firefox 162, with private windows | Linux | 6 passed |
| `tests/integration/macos-app.sh`: start, Dock, chatbar, schedule, quitting, crash, removal | macOS (virtual, Apple Silicon) | Passed |
| Installer test: install, replace "Project Eclipse" with its start at sign-in, start, close, install again, uninstall | Windows (virtual) | Passed |
| Tests of the runtime with a random model | Windows, macOS | Passed |

All of them use a simulated model, except the last row. Tests were changed where Phase III changed a rule: sessions need a task, locked settings are changed between sessions, windows have other names. Each of these tests still checks what it checked before. The browser tests of the old main window were replaced by tests of the new windows.

One step of the macOS test failed on an Intel Mac, which Eclipse does not support: it waited for the model after a crash, which did not start. That was a mistake of the test. Its state contained no consent to read pages, so after the task was checked there was nothing left to check and Eclipse loaded no model, as intended. A first correction was wrong and made the test fail on Apple Silicon too. The test now has the consent and a confirmed task, as in real use, and passes on Apple Silicon. The new run on Intel had not finished when this was written.

The installer test checks that the programs of Eclipse do not need the Visual C++ runtime. It had searched for the names of its files anywhere, and found them in the licenses that are now inside the program. It now looks for names that end like an import.

## Screenshots

In [`phase-iii/`](phase-iii/): the settings, the chatbar, the answers, the cover and the indicator from the window tests, and `real-application-session.png` from the real application. They were compared with the sketches of the owner.

## The real application

On Linux with a virtual screen, the real model and, for the second table row, a real Chromium with the real extension and messaging host:

| Step | Seen |
| --- | --- |
| Task "Write an essay about the causes of World War I" | Loading, accepted, session began after about 15 s, 10 s of them for loading the model. The chatbar closed by itself, and the indicator counted down |
| Pages of this session | "The July Crisis of 1914 …" stayed open. "Buy cheap sneakers online" and "20 funniest cat memes" were covered after 2.7 s. `youtube.com` on the blocklist showed the block page, and the website was not contacted. Neither titles nor addresses were in the saved state |
| Task "Watch funny cat videos on YouTube" during the session | Rejected as not productive. The running session stayed |
| Task "stuff" while a schedule waited | Rejected as not understandable. The screen stayed covered |
| Schedule without a task | The screen was covered except the chatbar. **Skip this session** ended it |
| Indicator | Opened to the whole task, moved with the mouse, kept its right edge |
| Restart during a session | The session went on |
| Update with a temporary key and a local server | Version 9.9.9 was found, downloaded and verified. After one byte of the file was changed, it was refused |

Found and corrected there: the indicator was partly outside the screen at first, and a number that was selected while the window was drawn again got new digits added instead of being replaced.

## Benchmarks

With the real model, on the same kind of computer as before. Details and single answers are in [the evaluation](../../evaluations/eclipse/2027-01-01-phase-iii/README.md).

| Cases | Before | Now |
| --- | ---: | ---: |
| 166 websites, right decisions | 164 | 164 |
| 46 tasks, applications and pages with text | 46 | 46 |
| 99 applications | 98 | 98 |

Every answer is the same as before, so nothing got worse. No expected answer was changed. The cases are invented, so this is no promise for real pages.

### Smallest context

The smallest allowed context is 1024 tokens. The prompts of all 212 cases were built for several sizes. Every prompt fits at 1024; tasks, address and title are never shortened. In 6 cases a part of the page text is left out compared with 2048, and in none from 1280 on. With the real model and 1024 tokens, all 46 cases with page text were decided right.

## Memory and speed

The installed application on Windows, in the same test on the same kind of virtual computer, with a random test model of 24 MB and no GPU. Working set, median in MiB:

| State | Before | Now |
| --- | ---: | ---: |
| Eclipse and its windows, model unloaded | 301 | 370 |
| Of that, not shared with other programs | 59 | 76 |
| The same while checking, with the small test model | 565 | 625 |

- **Eclipse needs more memory than before**: about 70 MiB with its windows open. The chatbar, settings and indicator are separate web pages. In the background, Eclipse had no web page at all before, and now always keeps the one of the chatbar.
- On Linux in the background (release build, 20 seconds): about 170 MB and 0.3% of a processor core without a session, about 200 MB and 1.2% during one, without the model. There is no earlier value to compare.
- The model itself needs the same as before: 3.7 GB for Qwen3.5-4B on a processor, loaded in 2 to 3 s here, with the first answer 7 to 13 s later. It is unloaded 30 s after a session.
- A website took 4.7 s (median) on 4 processor cores without a GPU, before 5.3 s. That is no improvement by Phase III, but the computer.
- On virtual Macs with 7 GB and a GPU that cannot calculate everything, Qwen3.5-4B exceeded the limit of 20 s in 1, 5 and 0 of 30 checks (three runs, median 7.9, 10.0 and 3.5 s). Such a page stays open. On the processor of the same computers it was 1, 0 and 0 of 30 (2.6, 3.0 and 1.4 s). The load of these shared computers varies. Real Macs were not measured.

## Packages

Built by [this run](https://github.com/yumanishihara/project-eclipse/actions/runs/53114609652) from `a94ae1e`; later commits change only tests and documents. Downloading needs a GitHub account, and GitHub deletes the files on 2027-01-15.

| Package | Artifact |
| --- | --- |
| Windows installer, x64, unsigned, with CUDA and Vulkan | `eclipse-windows-installer` (527 MB) |
| macOS disk image, Apple Silicon, not signed by Apple | `eclipse-macos-unsigned` (38 MB) |
| Extension for Chrome, Edge, Brave, Opera, Vivaldi | `eclipse-chrome-extension` |
| Extension for Firefox | `eclipse-firefox-extension` |

Both installers contain the extensions. `npm run tauri build` and the steps in the [developer documentation](../../docs/architecture/desktop.md) build them again.

## Limits and what the owner has to do

- **Acceptance on real computers**: the [checklist](desktop-acceptance.md), first the sections 1, 2, 4 and 5. Most important are the look of the windows, the blur, minimizing browsers, and the focus while typing.
- **Signing**: neither package is signed. Windows shows a SmartScreen warning, and macOS has to be told to open the application.
- **Updates**: create a key with `npx tauri signer generate`, keep the private key outside the repository, and build with `ECLIPSE_UPDATE_URL` and `ECLIPSE_UPDATE_KEY`. Until then the settings say that the build has no source for updates.
- **Stores and Safari**: see ECL-081.
- **Version**: still 0.4.1, because a change needs approval. The sketch shows 0.4.2.
- On macOS, "Eclipse.app" has the same name as the Eclipse IDE.
- Firefox forgets the extension when it closes, until Mozilla has signed it.
- The chatbar keeps a web view open all the time.
- AI makes mistakes. A task that it rejects can be kept, and a blocked page can be explained.

## Readiness

**Ready for acceptance by the owner on real computers. Not ready for a public beta.** For that, the checklist has to pass on a Windows computer and a Mac, and the owner has to decide about signing, the key for updates and the stores.
