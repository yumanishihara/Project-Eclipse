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

**Milestone 1: DNR redirect blocking** is implemented. Popup controls, persistent settings/reconciliation, content extraction, and the side panel are not implemented. No dependencies or build step are required.

## Development environment

Use Google Chrome, VS Code with Kilo Code, and Git. Open the entire repository folder in VS Code, not the document alone. Review the architecture and `AGENTS.md` before starting a coding task.

## Running the prototype

1. Use Chrome 101 or newer (`requestDomains` requires Chrome 101).
2. Open `chrome://extensions` and enable **Developer mode**.
3. Choose **Load unpacked** and select this repository's `apps/chrome-extension/` folder.
4. Grant the requested site access for the five blocked domains. Blocking starts **disabled** on a fresh installation.
5. On the extension card, click the **service worker** inspection link and open its DevTools Console. Run:

```js
await eclipseBlocking.setEnabled(true)
await chrome.declarativeNetRequest.getDynamicRules()
```

The first command resolves with `{ ok: true, blockingEnabled: true }` only after the rule update succeeds. Failures reject visibly in the console. The second returns five stable rule IDs: `1` (YouTube), `2` (Instagram), `3` (X), `4` (TikTok), and `5` (Facebook). Only IDs 1-5 are reserved and modified by Eclipse.

To disable blocking, use the same **extension service worker** console, not a website's console:

```js
await eclipseBlocking.setEnabled(false)
await chrome.declarativeNetRequest.getDynamicRules()
```

This is the temporary developer-only enable mechanism for Milestone 1, not a user-facing toggle or message API. Dynamic rules persist across worker suspension, extension reloads, and browser restarts. Opening the worker again does not reset them. Disable blocking explicitly when finished. There is no saved `blockingEnabled` preference yet; persistence and reconciliation belong to Milestone 2. Disabling rules does not navigate an already displayed blocking page back to its original site; enter the original URL again.

## Milestone 1 manual checklist

- [ ] On a fresh install, confirm there are no Eclipse dynamic rules and the five sites load normally (subject to network/site availability).
- [ ] Enable blocking using the console command above and verify the five IDs with `getDynamicRules()`.
- [ ] Enter each URL as a new top-level navigation: `https://youtube.com/`, `https://instagram.com/`, `https://x.com/`, `https://tiktok.com/`, and `https://facebook.com/`. Each should show the local Eclipse blocking page at `chrome-extension://<extension-id>/pages/blocked.html`.
- [ ] Repeat for `https://www.youtube.com/`, `https://www.instagram.com/`, `https://www.x.com/`, `https://www.tiktok.com/`, and `https://www.facebook.com/`. Also check an HTTP URL such as `http://www.youtube.com/`.
- [ ] Visit `https://example.org/` with blocking enabled. It should load normally. Domain names appearing only in a path/query must not trigger blocking, for example `https://example.org/?site=youtube.com`.
- [ ] Refresh the blocking page. It should remain a readable blocking screen with its styling and no redirect loop. Check a narrow window and the system light/dark themes.
- [ ] Close worker DevTools, allow the worker to become inactive (or stop it using Chrome's service-worker tools), and navigate to a blocked domain. The redirect should still work. Reopen the worker console and verify the same IDs. Repeat after restarting Chrome.
- [ ] Disable blocking and verify IDs 1-5 are absent. Enter each original domain again; it should no longer be redirected by Eclipse.
- [ ] Check the extension card's **Errors** area and service worker console for errors throughout testing.

These browser checks require manual execution; Node tests do not establish that Chrome accepted or executed the rules.

## Automated checks

With Node.js 22.7 or newer, run from the repository root:

```sh
node --test tests/milestone1.test.mjs
```

The dependency-free tests check manifest scope/resource paths, stable rule construction, owned-ID-only updates, repeat enabling, validation, failure propagation, and fresh-install/worker-restart behavior with mocked Chrome APIs. They do not launch Chrome or simulate its network engine.

## Project scope

This is a local-only prototype. It does not upload webpage text, perform AI inference, or provide operating-system-level enforcement. Milestone 1 requests only `declarativeNetRequestWithHostAccess` and HTTP(S) host access to the five domains and their subdomains. Only the blocking HTML/CSS are web-accessible, scoped to those domains. There are no storage, tabs, side-panel, or content-script permissions, no page inspection, and no browsing-content storage in this milestone.

The planned content script in Milestone 3 will deliberately request broad access to **all accessible HTTP(S) websites**, including sensitive sites such as email and banking. This can expose sensitive visible text and trigger Chrome site-access warnings; extraction must exclude passwords, form values, editable fields, and hidden content, stay on-device, and never become a durable browsing history. That broad access is not requested yet.

Blocking is voluntary and bypassable by disabling/uninstalling the extension or withholding site access. It affects new main-frame network navigations, not already open documents, embedded frames, or every resource request. Other extensions and responses served directly by website service workers can affect DNR behavior. Chrome internal/restricted pages and unsupported schemes are outside scope. Incognito monitoring is not implemented or included in acceptance tests.
