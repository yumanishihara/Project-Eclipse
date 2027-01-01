# Phase III Progress

For the next session: read [AGENTS.md](../../AGENTS.md), the [instructions](<Phase III Instructions.md>), the [plan](<Phase III Plan.md>) and this file, then verify the state of the repository before continuing.

| | |
| --- | --- |
| Status | In progress |
| Branch | `phase-iii` |
| Current stage | 5 and 6: real application, model, packages, documentation |
| Latest commit | See `git log` |

## Done

- Reference material read, repository audited, plan and requirement IDs ECL-070 to ECL-091.
- Stages 1 to 4: name, icons and theme; settings version 2 with migration and the new settings window; chatbar, screening and session windows, screen covers; browser states with temporary access; daily news.
- Stage 5 (code): update check with signature, off in builds without an address and a key; replacement of an earlier "Project Eclipse" installation.
- Audit findings AUD-01, AUD-02 and AUD-06.

## Remaining

- Try the real application with the real model, and the update with a throwaway key.
- Benchmarks, memory and speed. CI on Windows and macOS including installers.
- Documentation, requirement statuses, screenshots, final report. Then turn off the scheduled check-in.

## Tests

| When | Command | Result |
| --- | --- | --- |
| Baseline `32f4c5d` | `npm test` | 190 passed |
| Baseline | `cargo test -p eclipse-core --features mock-provider` | 231 passed |
| Engine | the same, and `cargo clippy` with `-D warnings` | 252 passed (mock model), no warnings |
| Windows and settings | `npm test` | 191 passed |
| Windows and settings | `cargo test --workspace --features eclipse-core/mock-provider`, clippy | 258 passed (mock model), no warnings |
| Windows and settings | `npm run test:browser` in parts, Chromium | 90 passed (mock model), 6 Firefox tests skipped: no Firefox here |

## Problems

None open.

## Exact next action

Look at the CI results of the latest push, then start the application with the real model on a virtual display.

## Resumption

Scheduled task "Eclipse Phase III — Resume Development" (`trig_01HcjBJwXTL4neUd7n6FiZKE`), hourly at minute 43 UTC, bound to the development session. Created and verified with the list of scheduled tasks on 2027-01-01. The time of a usage reset is not known, so it runs hourly. Turn it off when Phase III is complete.
