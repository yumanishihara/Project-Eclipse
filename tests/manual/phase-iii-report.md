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
| ECL-081 Browsers | Partially implemented | Six browsers are implemented, Chromium is tested here and in CI on three systems. Firefox, Edge, Brave, Opera and Vivaldi were not run with this version. **Safari is blocked**: it needs Xcode and an Apple developer account. **Stores are blocked**: they need accounts of the owner |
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

RESULTS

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

BENCH

### Smallest context

The smallest allowed context is 1024 tokens. The prompts of all 212 cases were built for several sizes. Every prompt fits at 1024; tasks, address and title are never shortened. In 6 cases a part of the page text is left out compared with 2048, and in none from 1280 on. CONTEXT

## Memory and speed

MEMORY

## Packages

PACKAGES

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

READY
