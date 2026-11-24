# Project Eclipse — Phase 2: Persistent Website Blocking Control

**Version:** 1.0 | **Date:** 2026-11-23 | **Status:** Implementation specification

**Prerequisite:** Phase 1 (dynamic DNR website blocking) has been completed and manually verified by the developer. The actual Phase 1 source tree was not available when writing this specification; inspect the checked-out repository before implementation.

**Relationship to existing documents:** Read `AGENTS.md` and `docs/architecture/chrome-extension-prototype.md` (Version 1.1) first. This document elaborates Milestone 2 of that roadmap and supersedes its first-session/Milestone-1-only instructions for the explicitly authorized Phase 2 task. It does not authorize later milestones. Preserve all other existing architecture constraints. Resolve actual implementation discrepancies using the smallest changes and document them.

## 1. Objective and scope

Add a toolbar popup that lets the user turn strict website blocking on or off, persist the choice, and display verified blocking status. Reuse the existing Phase 1 dynamic DNR implementation rather than replace it.

Required behavior:
- ON: five existing main-frame redirect rules are installed, covering `youtube.com`, `instagram.com`, `x.com`, `tiktok.com`, `facebook.com` and their subdomains, as in Phase 1.
- OFF: only Eclipse's owned blocking rules are removed; new navigations to those domains are no longer redirected by Eclipse.
- Preserve the existing block page, rule IDs, domain matching and redirect target, except for demonstrated bugs that prevent Phase 2 from functioning.
- Persist the user preference in `chrome.storage.local` as the Boolean `blockingEnabled`.
- Fresh installations default to OFF. Preserve an existing Phase 1 user's established state on upgrade where it can be determined reliably (see migration below).
- Use vanilla JavaScript, HTML, CSS and MV3. No framework, bundler, new dependency or external service.

Out of scope: content extraction, search-query extraction, side panel, user accounts, telemetry, AI, custom blocklists, schedules, bypass resistance, automatic tab closing/refreshing, restoring original blocked URLs, Incognito enhancements, native messaging, desktop app and Chrome Web Store publishing. The toggle controls blocking only; it must not become a master switch for future page extraction.

## 2. Architecture and responsibilities

```mermaid
flowchart TD
  A[Chrome toolbar action] --> P[Popup HTML CSS JS]
  P -->|GET_BLOCKING_STATE or SET_BLOCKING_ENABLED| W[MV3 service worker]
  W -->|Confirmed state or error| P
  W <-->|Desired state| S[chrome.storage.local]
  W --> R[Existing DNR rule controller]
  R <-->|Read and atomically update rules| D[Chrome DNR engine]
  D -->|Redirect eligible new navigation| B[Existing block page]
  L[Startup install or worker initialization] --> W
```

- **Popup:** presentation, loading/working/error states, user interaction, message requests. It must not write storage or DNR rules directly.
- **Service worker:** sole owner of blocking-state writes; validates requests, serializes reconciliation and mutations, coordinates persistence and rule verification. Registers event listeners synchronously at top level. It must tolerate being stopped and restarted by Chrome.
- **Rule controller:** existing Phase 1 canonical rule definitions plus helpers for inspecting, installing and removing only the known Eclipse-owned rule IDs. No duplicate rule definitions or competing writers.
- **Storage:** durable desired state; not a history or an alternative source of actual rule status.
- **DNR engine:** evaluates the installed rules independently of whether the popup or service worker is open. Installed rules represent the actual configured blocking state (not a guarantee of blocking under every browser permission/extension configuration).

## 3. Repository organization

Add only what is missing. Paths below are target paths, not instructions to rename working Phase 1 files gratuitously.

```text
project-eclipse/
├── AGENTS.md                              # existing project instructions
├── README.md                              # update setup and Phase 2 behavior
├── docs/
│   ├── architecture/
│   │   ├── chrome-extension-prototype.md   # existing roadmap, retain
│   │   └── phase-2-blocking-control.md     # this document
│   └── decisions/                         # existing ADRs, retain
├── apps/
│   └── chrome-extension/
│       ├── manifest.json                  # add storage / action popup as needed
│       ├── background.js                   # extend existing worker
│       ├── blocking/
│       │   ├── rules.js                    # reuse canonical Phase 1 rules
│       │   └── state.js                    # optional state coordinator module
│       ├── pages/                         # existing block page; preserve
│       └── popup/
│           ├── popup.html
│           ├── popup.js
│           └── popup.css
└── tests/
    └── phase-2-manual.md                  # manual scenarios and results
```

Keep the state coordinator in the worker if that is clearer; `state.js` is optional, not mandatory. Retain the actual existing manifest root and paths. If a service worker uses ES module imports, maintain `background.type: "module"`; if Phase 1 uses a classic worker, preserve it unless a justified change is required. Keep filenames and manifest references consistent.

## 4. Manifest and permissions

Make a minimal patch to the working manifest. Add `"storage"` to `permissions` if missing. Set `action.default_popup` to `popup/popup.html` (or actual relative path) and retain the existing action metadata/icons. Example fragment only, not a replacement manifest:

```json
{
  "action": {
    "default_title": "Project Eclipse",
    "default_popup": "popup/popup.html"
  }
}
```

Preserve the Phase 1 DNR permission (`declarativeNetRequestWithHostAccess` or appropriate existing configuration), host permissions for the five domains, service worker registration, and web-accessible redirect target. Verify existing host access is sufficient for redirects. Do not add broad host access, `tabs`, `scripting`, `webNavigation`, `history`, `sidePanel`, `unlimitedStorage` or content-script registration for this phase. Future all-HTTP(S) extraction remains in the roadmap, not in Phase 2. A popup replaces direct toolbar-click handling for that action; remove/retire any obsolete developer-only click toggle or unconditional rule-install path that competes with the new coordinator.

## 5. State model and initialization

Persist only `{ "blockingEnabled": true }` or `{ "blockingEnabled": false }` in `chrome.storage.local` (do not clear unrelated existing keys). Read the key on each serialized operation; never assume a global variable survived suspension. If the key exists and is a Boolean, use it as the desired state. Never coerce strings such as `"false"` to a Boolean.

Derive actual configured state from `chrome.declarativeNetRequest.getDynamicRules()` and compare Eclipse-owned rules against the canonical Phase 1 rule definitions. Compare relevant rule semantics (ID, action/redirect, priority with defaults normalized, domain condition, resource types); ignore rule array ordering. Recognize `on` (all canonical rules), `off` (no owned rules) and `inconsistent` (partial, mismatched or stale owned rules). Use existing known owned IDs, not an assumed ID range or all returned rule IDs. If legacy Eclipse-owned IDs must be migrated, identify them explicitly in the code first.

### Initialization and Phase 1 migration

- For a genuinely new installation with no previous preference, save OFF and ensure no owned blocking rules exist.
- On upgrade or reload of Phase 1 with no saved Boolean, inspect existing owned rules: if exactly the canonical rules are installed, initialize ON; if none, initialize OFF. If partial or mismatched, initialize OFF, clear only known owned rules, and report the migration correction in the extension console. If Phase 1 already has an authoritative persisted setting under a different key, explicitly migrate that documented Boolean instead; do not infer state from an unrelated key.
- If the existing `blockingEnabled` key is invalid, reset it to OFF and reconcile safely; do not silently enable blocking.
- Store the migrated preference before reconciling it, so later restarts have a deterministic target. Do not reset valid existing settings on install/update/reload.
- Trigger reconciliation from `runtime.onInstalled`, `runtime.onStartup`, and the first recognized state request after a worker starts. All paths must share a serialized operation queue. A GET also checks for drift even within the same worker lifetime. Do not rely only on startup events. If initialization fails, surface the error and allow a later request to retry; do not permanently cache a rejected initialization promise.

### Rule reconciliation

For a stored ON preference, ensure all canonical owned rules exist; for OFF, ensure none exist. If already correct, do not rewrite rules. Otherwise use one atomic `updateDynamicRules({ removeRuleIds, addRules })` operation to replace/remove the known owned rules as necessary. Verify actual state afterward. Never remove unrelated dynamic rules. Avoid static/session rule changes or background polling. There should be no unconditional installation code left from Phase 1.

## 6. Message contracts

Use the names established by the original architecture. Messages travel through `chrome.runtime.sendMessage`. Validate object shape, exact recognized type and, for SET, a strictly Boolean `enabled`. Restrict state-changing requests to the extension's own popup (verify `sender.id === chrome.runtime.id` and the extension-owned popup URL; reject content-script/web-page senders). Do not register external message handlers or expose the popup as a web-accessible resource.

### GET_BLOCKING_STATE

Request:
```json
{ "type": "GET_BLOCKING_STATE" }
```

Success (after reconciliation and verification):
```json
{ "ok": true, "blockingEnabled": true }
```

### SET_BLOCKING_ENABLED

Request:
```json
{ "type": "SET_BLOCKING_ENABLED", "enabled": false }
```

Success (only after verified DNR update and durable storage write):
```json
{ "ok": true, "blockingEnabled": false }
```

### Error response (either request)

```json
{ "ok": false, "error": "Unable to update website blocking.", "actualState": "unknown" }
```

`actualState` may be `on`, `off`, `inconsistent`, or `unknown`, based on a best-effort fresh rule inspection. Keep error strings useful and free from browsing information. Unknown/unrelated message types should not be consumed so future handlers can be added. Use a synchronous `runtime.onMessage` listener that dispatches async work, calls `sendResponse` once and returns literal `true` for the recognized async messages. Do not leave unresolved message channels; catch and report errors.

## 7. Toggle operation and failure semantics

Serialize GET, SET and lifecycle reconciliation so two simultaneous popups or fast interactions cannot interleave state writes. Ensure the queue continues after a rejected operation. No popup should write state independently.

SET workflow (algorithm, not required literal code):
1. Validate message and reconcile existing state; capture prior confirmed preference and canonical rule state. If reconciliation fails, report the error rather than pretending the baseline is valid.
2. If requested preference equals current confirmed state, return success without unnecessary writes.
3. Apply the requested rule change using the existing rule controller and one atomic update; verify the resulting owned rules.
4. Save the requested Boolean to `chrome.storage.local` **after** successful rule update and verification, as specified in the original roadmap.
5. Return the confirmed Boolean only when both operations have succeeded.

Failure handling:
- If the DNR change fails, do not save the requested preference. Report failure and inspect actual rules. If verification fails after a successful mutation, attempt to restore the previous desired rules before returning an error.
- If storage persistence fails after rules changed, best-effort restore the previous canonical rule state and verify it. Re-read storage if possible; if its value unexpectedly changed, attempt to restore the previous preference too. Report failure even if rollback succeeds.
- If rollback fails, return an explicit inconsistent/unknown status (or actual verified on/off with an error), never a success. A subsequent GET or startup reconciliation should repair the rules toward the durable preference when APIs work again. No endless retry loop.
- Chrome does not offer a single transaction across DNR and storage. If a worker/browser is interrupted between rule update and storage write, the next reconciliation restores the last durable preference. Once both writes succeed, reopening the popup should show the new state even if its original response was lost.
- If popup closes during an operation, do not assume the operation was canceled. It may complete; reopening must re-query the worker. No stale optimistic state.

## 8. Popup UI requirements

A compact, beginner-friendly UI (~300 px wide) with:
- Heading `Project Eclipse`.
- Clearly labeled accessible `Website blocking` toggle (native checkbox styled as a switch is sufficient, or a button with switch semantics).
- Status text: `Blocking enabled`, `Blocking disabled`, `Loading…`, `Updating…`, or an explicit error/unknown state.
- Optional short explanation: blocks new navigations to the five configured sites; already-open pages are not automatically closed or refreshed.
- On open, disable the toggle and query GET; enable it only when state is confirmed. On user action, disable the control until the SET response is received. Show updating status; do not claim success before acknowledgement. On failure, show an error and re-query once to recover confirmed state; keep the error visible until dismissed or a subsequent successful user action. If still unknown, disable the toggle and offer a Retry button that queries again. Use a status/alert region readable by assistive technology. A popup can close at any time.
- If a second popup changes state, refresh on focus or next opening; optionally listen for `chrome.storage.onChanged` and issue a serialized GET (do not render the storage value as proof of actual rules).
- No inline JS, remote assets, external scripts, network requests, or sensitive page-derived data.

### Known behavior to communicate

DNR applies to matching new main-frame requests, not a retroactive DOM removal mechanism. Existing loaded tabs may remain visible until an eligible new navigation. Turning OFF while on the extension's block page does not automatically return to the original website; navigate to the site again. Reloading the block page itself does not necessarily retry the original navigation. The user can disable/uninstall Eclipse; no unbypassable claims. Other browser restrictions/extensions and user-granted host access can affect real-world behavior.

## 9. Test plan and acceptance criteria

Run only tests authorized by the developer. Prefer existing test infrastructure; do not add dependencies just to test this small prototype. If feasible, use built-in Node tests/mocks for pure helpers, including serialized state transitions, rule comparison, and failure paths. A mock does not establish actual Chrome integration behavior. Use a disposable Chrome profile/fixture for failure injection and rule tampering. Do not ship a fault-injection flag or test-only blocking mechanism in production code. Record actual evidence, not invented pass results.

| ID | Scenario | Expected result |
|---|---|---|
| P2-01 | Fresh install in clean profile | OFF, stored false, no owned rules, popup shows disabled |
| P2-02 | Upgrade existing Phase 1, no preference, all canonical rules installed | ON preserved and saved |
| P2-03 | Upgrade with no rules; partial rules or invalid preference | OFF for no rules; partial/invalid corrected to OFF, unrelated rules preserved |
| P2-04 | Turn ON | All five rules installed once, stored true, popup confirmed ON |
| P2-05 | Navigate separately to youtube.com, instagram.com, x.com, tiktok.com, facebook.com and representative www/subdomains | Existing block page appears for eligible new requests; no original page content needed |
| P2-06 | Navigate to example.com and an unrelated similar-looking hostname if available | No Eclipse redirect |
| P2-07 | Turn OFF and navigate again to each blocked domain | Owned rules removed, stored false; no Eclipse redirect |
| P2-08 | Close/reopen popup while ON and OFF | Confirmed state preserved |
| P2-09 | Restart Chrome while ON and OFF | Preference and rules remain consistent; test actual navigation |
| P2-10 | Let worker stop (close DevTools) or stop through supported tooling; reopen popup | Worker wakes; state/rules correct |
| P2-11 | Reload extension with stored ON and OFF | Valid preference preserved; no unconditional reinstall |
| P2-12 | Fast toggles or concurrent state requests (mock/test harness if necessary) | Operations serialized; no duplicate rules or mixed final state |
| P2-13 | Remove one owned rule with test tooling while saved ON; then GET | Missing/mismatched rules repaired; unrelated rules unchanged |
| P2-14 | Add an unrelated test rule; toggle ON/OFF | Unrelated rule is untouched; remove test fixture afterward |
| P2-15 | Simulate DNR update rejection | Error returned, preference unchanged, no false success |
| P2-16 | Simulate storage write failure following DNR success | Rollback attempted; error shown; later reconciliation recovers if possible |
| P2-17 | Simulate failed rollback or verification / lost popup response | Accurate error/unknown display; GET can recover; no endless retries |
| P2-18 | Malformed SET (e.g., enabled: "true") or non-popup sender | Rejected without changing state |
| P2-19 | Open a site while OFF then enable | Existing page not automatically closed; new matching navigation blocked |
| P2-20 | Disable while on block page and navigate to original site again | No Eclipse redirect on new navigation |
| P2-21 | Check Chrome extension errors and console | No unexpected errors, unhandled rejections or message loops |

Definition of done: implementation, regression of Phase 1, manual instructions, documented limitations and test report. Mark tests not actually executed as **Not run**. If Chrome is unavailable to Kilo, developer performs real-browser acceptance before merging.

## 10. Kilo implementation sequence

1. Inspect repository, current branch, working tree, AGENTS.md, original specification, manifest, worker, DNR helpers and blocking page. Report existing files and Phase 1 assumptions; do not recreate working code. If Phase 2 worktree is based on the wrong commit or Phase 1 files are missing, stop and report rather than rebuild Phase 1.
2. Outline specific changes and permissions. Continue autonomously with the agreed scope; ask only for genuine conflicts, unapproved permissions/commands or substantial changes. Use existing code style and keep changes readable for a beginner.
3. Introduce/extend the state coordinator and rule reconciliation; remove competing initialization behavior. Implement message validation/handlers.
4. Add popup files and minimal manifest change. Connect UI to the worker, implement failure/loading states.
5. Update README and create test checklist. Run authorized syntax checks and any existing tests or minimal dependency-free tests. Inspect final diff for unrelated edits or new permissions.
6. Stop. Provide files changed, rationale, test results vs. tests not run, exact Chrome load/reload steps, remaining limitations, and any questions. No Phase 3 work, new branches/commits/pushes, dependency installs or destructive commands without approval.

## 11. Developer Git and Chrome workflow

- First review and commit Phase 1 if not yet committed; integrate it into `main` (or deliberately select the committed Phase 1 branch as Phase 2 base). Push the approved baseline if desired. Never discard the old worktree before its work is preserved. Do not start Phase 2 from an older branch that lacks Phase 1.
- Put this file at `docs/architecture/phase-2-blocking-control.md`, commit the documentation on the selected base, and push if desired. Keep original architecture and AGENTS.md. No need to reinitialize Git or copy the starter ZIP again.
- Start a new Kilo session with New Worktree based on that committed baseline. If Kilo creates a worktree branch, no separate manual branch is needed; otherwise use `feature/phase-2-blocking-control`.
- Review changes after completion. Test Chrome via `chrome://extensions` → Developer mode → Load unpacked, selecting the extension's actual manifest-containing folder in the Phase 2 worktree (usually `apps/chrome-extension/`). Disable the old test copy to avoid its DNR rules affecting results; use the same extension ID/profile for true migration tests, e.g. by updating the existing unpacked location with reviewed changes in a disposable profile. A new path can create a separate extension identity and storage. Reload after edits. Test the final integrated version again.
- Commit and merge approved Phase 2 changes. Only then authorize Phase 3 (page extraction, with submitted search-query extraction considered separately within that milestone).

## 12. Official technical references

- DNR dynamic rules, persistence and atomic updates: https://developer.chrome.com/docs/extensions/reference/api/declarativeNetRequest/
- Storage: https://developer.chrome.com/docs/extensions/reference/api/storage/
- Runtime messaging and asynchronous responses: https://developer.chrome.com/docs/extensions/develop/concepts/messaging/
- Worker lifecycle: https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle/
- Toolbar action: https://developer.chrome.com/docs/extensions/reference/api/action/

