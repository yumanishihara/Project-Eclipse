# Phase III Progress

For the next session: read [AGENTS.md](../../AGENTS.md), the [instructions](<Phase III Instructions.md>), the [plan](<Phase III Plan.md>) and this file, then verify the state of the repository before continuing.

| | |
| --- | --- |
| Status | In progress |
| Branch | `phase-iii` |
| Current stage | 2: settings model and engine |
| Latest commit | See `git log` |

## Done

- Reference material read, repository audited, plan and requirement IDs ECL-070 to ECL-091.
- Engine of stages 2, 3 and 4: settings version 2 with migration, locks, tasks from the chatbar, the 30 second rule, leisure periods, browser states with temporary access, news and texts of the screening box.

## In progress

- Stage 1: name, icons and theme. Stage 2: settings window and first start.

## Remaining

- Stages 1 to 6 of the plan.

## Tests

| When | Command | Result |
| --- | --- | --- |
| Baseline `32f4c5d` | `npm test` | 190 passed |
| Baseline | `cargo test -p eclipse-core --features mock-provider` | 231 passed |
| Engine | the same, and `cargo clippy` with `-D warnings` | 252 passed (mock model), no warnings |

## Problems

None open.

## Exact next action

Rename the product in all visible places, make the icons from the supplied logos, then build the windows in `apps/desktop/ui` and `apps/desktop/src-tauri`.

## Resumption

Scheduled task "Eclipse Phase III — Resume Development" (`trig_01HcjBJwXTL4neUd7n6FiZKE`), hourly at minute 43 UTC, bound to the development session. Created and verified with the list of scheduled tasks on 2027-01-01. The time of a usage reset is not known, so it runs hourly. Turn it off when Phase III is complete.
