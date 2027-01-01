# Phase III Progress

For the next session: read [AGENTS.md](../../AGENTS.md), the [instructions](<Phase III Instructions.md>), the [plan](<Phase III Plan.md>) and this file, then verify the state of the repository before continuing.

| | |
| --- | --- |
| Status | Complete, except what needs the owner |
| Branch | `phase-iii` |
| Current stage | Finished. Results: [report](../../tests/manual/phase-iii-report.md) |
| Latest commit | See `git log` |

## Done

- Reference material read, repository audited, plan and requirement IDs ECL-070 to ECL-091.
- Stages 1 to 4: name, icons and theme; settings version 2 with migration and the new settings window; chatbar, screening and session windows, screen covers; browser states with temporary access; daily news.
- Stage 5 (code): update check with signature, off in builds without an address and a key; replacement of an earlier "Project Eclipse" installation.
- Audit findings AUD-01, AUD-02 and AUD-06.

- Stage 5 and 6: real application with the real model, updates with a temporary key, benchmarks, memory, packages, documentation, report.

## Remaining

Only the owner can do these: acceptance on real computers, signing, a key and an address for updates, stores, Safari, the version number.

## Tests

| When | Command | Result |
| --- | --- | --- |
| Baseline `32f4c5d` | `npm test` | 190 passed |
| Baseline | `cargo test -p eclipse-core --features mock-provider` | 231 passed |
| Engine | the same, and `cargo clippy` with `-D warnings` | 252 passed (mock model), no warnings |
| Windows and settings | `npm test` | 191 passed |
| Windows and settings | `cargo test --workspace --features eclipse-core/mock-provider`, clippy | 258 passed (mock model), no warnings |
| Windows and settings | `npm run test:browser` in parts, Chromium | 90 passed (mock model) |
| Final | Extension suites in Edge 159 and Firefox 162 | 65 and 6 passed (mock model) |
| Final | Benchmarks with Qwen3.5-4B | Every answer as before |

## Problems

None open.

## Exact next action

None without the owner. Start with the [acceptance checklist](../../tests/manual/desktop-acceptance.md).

## Resumption

The scheduled task "Eclipse Phase III — Resume Development" (`trig_01HcjBJwXTL4neUd7n6FiZKE`) ran hourly and is turned off at the end of Phase III.
