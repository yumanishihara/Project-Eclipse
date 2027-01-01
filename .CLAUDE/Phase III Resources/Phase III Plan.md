# Phase III Plan

How the [instructions](<Phase III Instructions.md>) and the notes beside it are implemented. Requirements are owned by [docs/requirements.md](../../docs/requirements.md#phase-iii); this file maps them to stages and code. Current state: [progress](<Phase III Progress.md>).

Baseline: `32f4c5d` (Phase II merge `cad9266`, macOS port and memory work `813a71f`). Before any change: 190 JavaScript tests and 231 tests of `eclipse-core` passed.

## Traceability

| Requirement | Source | Stage | Main components | Status |
| --- | --- | --- | --- | --- |
| ECL-070 Name and appearance | §7 | 1 | ui/src/theme.css, icons, tauri.conf.json, hooks.nsh, extension | implemented and verified |
| ECL-071 Settings window | §8, Setting Notes, UI Notes 7 | 2 | ui/src/settings/* | implemented and verified |
| ECL-072 General settings | Setting Notes 1 | 2 | model.rs, settings | implemented and verified |
| ECL-073 Schedules | Setting Notes 2 | 2 | engine.rs, schedule.rs | implemented and verified |
| ECL-074 Blocklist | Setting Notes 3 | 2 | engine.rs, rules.rs, platform | implemented and verified |
| ECL-075 Blocking | Setting Notes 4 | 2 | engine.rs | implemented and verified |
| ECL-076 AI outside focus sessions | Setting Notes 4b | 2 | engine/start.rs | implemented and verified |
| ECL-077 Local AI settings | Setting Notes 6 | 2 | engine/models.rs, manager.rs | implemented and verified |
| ECL-078 Advanced settings | Setting Notes 7 | 2 | model.rs, settings | implemented and verified |
| ECL-079 Locks during a session | Setting Notes 8 | 2 | engine.rs | implemented and verified |
| ECL-080 Migration | §8 | 2 | store.rs | implemented and verified |
| ECL-081 Browsers | Issues 2c, 3; §9 | 3 | browsers.rs, chrome-extension | partially implemented |
| ECL-082 Connection states | Setting Notes 5 | 3 | engine/browsers.rs | implemented and verified |
| ECL-083 Restriction of uncovered browsers | Setting Notes 5a; Issues 4 | 3 | engine/browsers.rs, engine/desktop.rs | implemented, not fully verified |
| ECL-084 Chevron | UI Notes 3 | 4 | ui/src/bar.ts, src-tauri | implemented and verified |
| ECL-085 Chatbar | UI Notes 4 | 4 | ui/src/bar.ts | implemented and verified |
| ECL-086 Answers | UI Notes 4b viii, ix | 4 | ui/src/message.ts, engine | implemented and verified |
| ECL-087 Mandatory task | UI Notes 4a | 4 | engine/start.rs, src-tauri | implemented, not fully verified |
| ECL-088 Session indicator | UI Notes 5 | 4 | ui/src/session.ts, src-tauri | implemented, not fully verified |
| ECL-089 Screening box | UI Notes 6 | 4 | engine/desktop.rs, platform | implemented, not fully verified |
| ECL-090 Updates | Issues 5; §11 | 5 | src-tauri/src/updates.rs | partially implemented |
| ECL-091 First start | §9, §12 | 2 | ui, engine | implemented and verified |

Every "Resolved" item of the notes is a regression requirement and stays covered by the existing tests: background operation without a window, monitoring of applications, tab changes and single-page navigation, private windows, no AI outside sessions by default, task history, connection monitor.

## Stages

| Stage | Content | Accepted when |
| --- | --- | --- |
| 1 | Name, icons, design system | No visible "Project Eclipse"; old data, host and autostart still work |
| 2 | Settings model, migration, locks, settings window, first start | Engine tests for each default, limit and lock; window tests against the real engine |
| 3 | Browsers and their states | State machine tests with a controlled clock; browser tests in Chromium and Firefox |
| 4 | Chevron, chatbar, answers, blur, indicators | Window tests against the real engine; screenshots compared with the sketches |
| 5 | Updates | A signed update is accepted and a changed one refused, against a local server |
| 6 | Tests, benchmark, measurements, documents, packages | Final report |

## Conflicts and decisions

| Topic | Decision |
| --- | --- |
| Always-on monitoring and consent | The switches are gone. Eclipse explains everything once, before it observes anything, and the user agrees or quits. Users of earlier versions who had not allowed all of it see this again instead of being widened silently. |
| Own private websites | The section is gone and the built-in protection is always on. Entries that a user made earlier keep working and can be removed, because dropping them would expose pages the user protected. |
| Allowed applications | Removed as requested, also from saved settings. |
| Daily limits (ECL-056) | Not in the notes, not excluded either. They stay, as a part of Blocklist. |
| Browsers outside sessions | Restricted as requested. Replaces the part of D-08 that said "only during a session", and D-03 for the name of the program in front. Titles are still read only during sessions. |
| No lockout | Quitting Eclipse, ending or skipping a session, system programs and accessibility tools always work. Temporary access also exists for unsupported browsers, to get another one. |
| Unknown connection | If Eclipse cannot tell which browser a connection belongs to, it restricts none for a missing extension. |
| "Keep AI evaluation active outside focus sessions" | A declared task that AI finds productive starts a focus session, a recreational one a leisure period without locks and without the entries that are only for focus sessions. No blur, as the notes ask for outside sessions. |
| Rejected tasks | The user can still keep a task that AI rejected (D-01), because a small model makes mistakes. |
| 30 second rule | Begins when a task ends while its schedule goes on, and again with each input. A schedule that begins without a task blurs at once. |
| Overlapping schedules | The running session continues to the end of the other schedule. |
| Reset of all settings | Keeps tasks, decisions, schedules, blocklist, limits, the agreement and the chosen model. |
| Safari | Needs a signed extension inside a macOS application, built with Xcode and an Apple developer account. Shown as "Not supported". |
| Stores of the browsers | Publication needs accounts of the owner. Until then the user loads the bundled extension, which is the official way for unpublished ones. |
| Version number | Stays 0.4.1. A change needs approval (AGENTS.md); the sketch shows 0.4.2. |
| New dependency | `tauri-plugin-updater` only: signed updates cannot be done safely by hand. |
| Branch | `phase-iii`, as ordered. It is pushed there and nowhere else. |

## Risks

Browsers decide whether an extension may work in private windows, and Firefox forgets a temporarily loaded one when it closes. Blur uses an effect of the operating system and has to be checked on real computers. Windows and macOS are only available through GitHub Actions. Real GPUs, MacBooks and store installations need the owner.
