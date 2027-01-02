# Setup Wizard Progress

Record for resuming the work on the interactive first-launch setup wizard. The requirement is owned by [docs/requirements.md](../docs/requirements.md) (ECL-095 to ECL-098).

- **Branch:** `phase-iii`, started from `dee1adb`. Never `main`, no release, no force push.
- **Check-in:** hourly scheduled task "Eclipse setup wizard — resume development". Turn it off after the final report.
- **Usage:** the remaining allowance of the five-hour window is not visible to this session, so work is committed and pushed after each stage.

## Findings

- There is no separate downloader or bootstrapper. Windows has one NSIS installer for the current user, macOS a disk image. What remains after the installation is the file that the user downloaded, and on Windows, after an update, a folder of the updater in the temporary folder.
- Steps that exist: agreement, extension in each browser, private windows, Accessibility (macOS, optional), start at sign-in, model. Windows needs no permission.
- A finished download is renamed, so no transfer file remains. Unfinished ones are kept to continue.

## Decisions

- Integrated into the settings window instead of a separate program: it reuses the engine, its events and the existing parts, and closing the window ends every animation and timer. Its code is a separate file that is loaded only when it is opened.
- Progress is part of `state.json`. Whoever used Eclipse before counts as finished.
- The tutorial is a simulation inside the window. It sends nothing to the engine, so no session can begin by accident.
- The downloaded installer is deleted only when the user clicks the button, because it is the user's file.

## Stages

| Stage | State |
| --- | --- |
| 1 Engine: progress, test of the model, cleanup | in progress |
| 2 Wizard, illustrations, tutorial | open |
| 3 Shell, installer, packaged tests | open |
| 4 Documents | open |
| 5 Packages and final report | open |

## Tests

None yet.

## Exact next step

Engine part: `core/src/model.rs` (`Setup`), `ui.rs`, `engine/setup.rs`, `cleanup.rs`.
