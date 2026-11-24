# Project Eclipse

Project Eclipse is an experimental focus-management application. This repository currently contains the **architecture and implementation plan for a small Chrome Manifest V3 extension prototype**. The full desktop application and AI features are **not implemented**.

## Prototype goals

1. Redirect navigation to five test-blocked domains using dynamic Declarative Net Request (DNR) rules.
2. Extract URL, title, headings, and up to 1,000 words from **all accessible HTTP/HTTPS websites**, including the five blocked domains when blocking is switched off. When blocking is switched on, redirects prevent reading those domains’ original pages.
3. Display current-tab information in a Chrome side panel and control blocking from a popup.

## Architecture and agent instructions

- Specification: [`docs/architecture/chrome-extension-prototype.md`](docs/architecture/chrome-extension-prototype.md)
- Agent instructions: [`AGENTS.md`](AGENTS.md)
- Architectural decision records: [`docs/decisions/`](docs/decisions/)

## Development status

**Phase 2: Persistent website blocking control** is implemented on top of Phase 1's DNR redirects. The toolbar popup controls blocking and stores only the Boolean `blockingEnabled`. Content extraction, search-query detection, AI, and the side panel are not implemented. No dependencies or build step are required.

## Development environment

Use Google Chrome, VS Code with Kilo Code, and Git. Open the entire repository folder in VS Code, not the document alone. Review the architecture and `AGENTS.md` before starting a coding task.

## Running the prototype

1. Use Chrome 101 or newer (`requestDomains` requires Chrome 101).
2. Open `chrome://extensions` and enable **Developer mode**.
3. Choose **Load unpacked** and select this repository's `apps/chrome-extension/` folder.
4. Grant the requested site access for the five blocked domains. Blocking starts **disabled** on a fresh installation.
5. Open Chrome's Extensions menu (puzzle icon), optionally pin **Project Eclipse Prototype**, and click its toolbar entry to open the popup.
6. Wait for the popup to verify state, then use **Website blocking**. The switch is disabled while loading or updating. Success is shown only after the worker verifies rules and saves the preference.

For an existing installation, use **Reload** on its card at `chrome://extensions` after updating these files. Do not remove/reinstall if testing migration: that loses the old extension identity/storage. Disable any separate older Eclipse test copy to prevent its redirects interfering.

## State and recovery

- The worker is the sole state writer. Popup GET/SET messages are accepted only from this extension's popup, not websites/content scripts. The popup does not write storage or rules directly.
- DNR rules keep the Phase 1 IDs: `1` (YouTube), `2` (Instagram), `3` (X), `4` (TikTok), `5` (Facebook). Only these exact IDs are replaced or removed; unrelated dynamic rules and storage keys are preserved.
- A valid saved Boolean is the desired state. Install/startup events and every popup state request reconcile and verify installed rules against it using one serialized queue. Correct rules are not rewritten.
- A fresh install defaults OFF. When upgrading Phase 1 without a preference, a complete canonical rule set migrates ON; absent rules migrate OFF. Partial/mismatched rules or an invalid preference are corrected to OFF with a console warning. Migration is saved before rule repair.
- ON/OFF changes update and verify rules before persisting. DNR and storage cannot form one transaction. Failures return an error and attempt rollback; later GET/startup reconciliation repairs toward the durable preference. Operations interrupted before persistence revert toward the last saved choice on reconciliation.
- Errors stay visible in the popup even if its one recovery query succeeds. If state cannot be confirmed, the switch stays disabled and **Retry** queries again. A subsequent successful user toggle clears the error. Closing the popup does not cancel a pending operation; reopening queries its actual outcome.
- Dynamic rules and the preference survive worker suspension and browser restart. No background polling is used.

The Phase 1 `eclipseBlocking.setEnabled(...)` developer console control is retired. Use the popup. The original blocking page is preserved byte-for-byte as required, including its now-outdated Milestone 1 developer-control note; that note does not describe the Phase 2 control.

For read-only inspection, open the extension's **service worker** DevTools console:

```js
await chrome.storage.local.get("blockingEnabled")
await chrome.declarativeNetRequest.getDynamicRules()
```

## Manual testing

Use the detailed [Phase 2 manual checklist and evidence log](tests/phase-2-manual.md). In brief: test fresh OFF, enable and navigate to each domain and subdomain, verify an unrelated site, close/reopen the popup, restart Chrome, allow worker suspension, reload the extension, then disable and navigate again. Test with keyboard Tab/Space and both color themes. Chrome checks are not replaced by mocked Node tests.

## Automated checks

With Node.js 22.7 or newer, run from the repository root:

```sh
node --test tests/milestone1.test.mjs
node --test tests/phase2.test.mjs tests/popup.test.mjs
```

The dependency-free tests retain Phase 1 rule regression checks, update manifest expectations for Phase 2, and test migration, semantic rule comparison, serialized state transitions, drift repair, failure/rollback/retry, message dispatch and sender validation, and popup loading/error/recovery behavior. They mock Chrome APIs and the popup DOM; they do not launch Chrome, establish permission behavior, or simulate its network engine. The obsolete Phase 1 developer-control worker test is replaced by Phase 2 lifecycle tests.

## Project scope

This is a local-only prototype. It does not upload webpage text, perform AI inference, or provide operating-system-level enforcement. Phase 2 adds only `storage` to Phase 1's `declarativeNetRequestWithHostAccess` and HTTP(S) host access to the five domains and their subdomains. Only the blocking HTML/CSS are web-accessible, scoped to those domains; the popup is not exposed. There are no tabs, side-panel, or content-script permissions, no page inspection, and no browsing-content storage. Only the blocking preference is persisted.

The planned content script in Milestone 3 will deliberately request broad access to **all accessible HTTP(S) websites**, including sensitive sites such as email and banking. This can expose sensitive visible text and trigger Chrome site-access warnings; extraction must exclude passwords, form values, editable fields, and hidden content, stay on-device, and never become a durable browsing history. That broad access is not requested yet.

Blocking is voluntary and bypassable by disabling/uninstalling the extension or withholding site access. It affects new main-frame network navigations, not already open documents, embedded frames, or every resource request. Other extensions and responses served directly by website service workers can affect DNR behavior. Chrome internal/restricted pages and unsupported schemes are outside scope. Incognito monitoring is not implemented or included in acceptance tests.

Turning blocking OFF does not restore an original URL from the block page, and refreshing that extension page does not retry the original navigation. Enter the website URL again. Verified ON means the canonical DNR rules are configured, not guaranteed enforcement under every Chrome permission or extension configuration.
