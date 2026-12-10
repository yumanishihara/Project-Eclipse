# Repository Reorganization Validation

## Preservation And Scope

The physical repository modified is `C:\Users\nishi\OneDrive\Documents\GitHub\Project-Eclipse`, on `main`, with recovery reference `73f44f0621bf35b3e0fe0ed499b2e6f9f844652f`. This is an audit record, not standing authorization for future changes.

The current 18-file application was moved into `apps/chrome-extension/`. Each destination was checked against its pre-relocation SHA-256 and byte length; all match. Manifest application version remains `0.4.0`, manifest schema `3`, Chrome minimum `116`, and the four permissions are unchanged. No application code or behavior was intentionally modified. The [source inventory](source-relocation-inventory.json) is historical audit evidence, not a rule preventing later approved source edits.

Both earlier implementations, all original tests, six original specifications and the DNR ADR are committed at the recovery reference. No commit, push, merge, reset, branch deletion or release tag was performed by this reorganization. Protected worktrees were not modified; read-only Git status comparisons use optional locks disabled. Personal journals were neither accessed nor changed.

## Regression Accounting

The executed pre-consolidation baseline was **332 passed, 0 failed, 0 skipped**, including 184 tests of the historical implementation. The baseline was not native Chrome acceptance.

| Area | Before | Current port | Explanation |
| --- | ---: | ---: | --- |
| Six extraction suites | 143 | 130 | Body/word-count/RNG behavior intentionally superseded; applicable privacy, metadata, query, capture and lifecycle behavior ported or expanded |
| Eight blocking/viewer/baseline suites | 189 | 186 | Three duplicate manifest/rule-shape executions consolidated into stronger explicit invariants, no active behavior retired |
| Structural/governance/document links | 0 | 7 | Six architecture integrity cases and one maintained-link check |
| Total | 332 | 323 | Every active suite targets canonical current source |

Every original case is accounted for in [extraction migration](extraction-test-migration.md) and [blocking/viewer migration](blocking-viewer-test-migration.md), including parameterized cases and each substantially modified/retired expectation. The count difference is not a claim that every historical excerpt assertion still passes or remains a requirement.

## Executed Checks

Commands were run from the repository root on Node `26.13.0` / npm `11.20.0`, without dependency installation. Earlier port runs passed 130 extraction and 186 blocking/viewer cases. One intermediate documentation-link run correctly detected that this report did not yet exist; creating the report repaired the link rather than bypassing the check. All commands below were rerun successfully afterward.

| Command | Actual final result |
| --- | --- |
| `npm test` | 323 passed, 0 failed, 0 skipped |
| `npm run test:unit` | 166 passed, 0 failed, 0 skipped |
| `npm run test:integration` | 157 passed, 0 failed, 0 skipped |
| `npm run test:architecture` | 6 passed, 0 failed, 0 skipped; included in unit/full totals |
| `npm run test:server` | Started successfully; seven synthetic HTTP route checks passed; process stopped |
| Source SHA-256 inventory | 18 of 18 application files match before relocation |
| Protected worktree HEAD/status | All three match the pre-migration snapshot |
| History, tags, license | HEAD remains recovery commit on main; no tags; license unchanged |
| Changed-path scope / whitespace | Approved paths only; tracked diff and new non-app files checked |

At validation, raw unstaged Git status reports 18 modified, 45 deleted, and 32 untracked paths. These include replacement/relocation and retired historical inputs, not 45 lost current source files. Nothing was staged or committed. Git rename recognition after a future authorized staging/commit may represent moves differently.

`npm run test:server` was actually started as a tracked loopback process. HTTP smoke checks passed for five metadata routes (`/`, `/p4/robotics`, `/p4/astronomy`, `/p4/missing`, `/p4/hostile`), `/empty`, and `/favicon.ico`. The process was stopped afterward. These are HTTP checks, not browser execution. The retired body/random fixture files are not required by the current metadata server.

The root package explicitly selects ES modules to remove an initial Node module-type warning. This affects test-tool interpretation, not Chrome script contents or its isolated/module declarations. No dependency, build system, lockfile, release or tag is introduced.

## Removed And Relocated Inputs

- Nested application files were promoted unchanged; historical outer counterparts were replaced, not retained as another live application. All source paths are recoverable at the recovery reference.
- Fourteen root `.test.mjs` files were replaced by classified descriptive suites; old cases are mapped in the two ledgers.
- Four root manual documents were replaced by maintained blocking, metadata and panel procedures.
- Six phase-based architecture documents were consolidated into the four official documents under `docs/`.
- The separate DNR ADR and empty `docs/decisions/` directory were retired only after context, decision, reasons and tradeoffs were preserved in [Chrome extension architecture](../../docs/architecture/chrome-extension.md).
- `tests/fixtures/extraction.html` and `tests/fixtures/extraction-v2.html` were retired because their body/excerpt/random behavior is intentionally unsupported. The current synthetic metadata fixture remains.
- The existing license is unchanged. Generated worktrees/local UI state are ignored through shared root rules; intentional agent configuration remains trackable.

## Browser Verification Still Required

No real Chrome acceptance, visual/accessibility inspection, browser restart, native multi-window behavior or actual site-access revocation was executed during consolidation. Use [blocking](blocking.md), [metadata](metadata.md), and [side panel](sidepanel.md) procedures with synthetic data.

Load the canonical directory in Chrome 116+. A changed unpacked path can change extension ID; permissions/preferences do not automatically move between IDs, and session state is intentionally temporary. Disable obsolete loaded copies, review consent, and manually reload synthetic tabs. No browser data was copied and no identity key was added.

Known pre-existing issue: the preserved blocked HTML still mentions a retired developer console control. Use the popup. This is reported in requirements, not silently changed during structural work. Other publisher metadata, late same-URL content, best-effort storage recovery and Chrome API limitations remain unchanged.
