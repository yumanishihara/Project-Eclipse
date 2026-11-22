# Project Eclipse — Chrome Extension Prototype Architecture & Implementation Specification

**Version:** 1.1  
**Date:** 2026-11-22  
**Status:** Approved design for first prototype; not a specification for the complete Eclipse product  
**Intended reader:** Kilo Code coding agent and the project developer

## 1. Project objective

Create a working **Google Chrome Manifest V3 extension** that demonstrates three independent capabilities:

1. **Website blocking:** When enabled, redirect navigations to `youtube.com`, `instagram.com`, `x.com`, `tiktok.com`, and `facebook.com` (including subdomains) to an extension-owned blocking page using **dynamic Declarative Net Request (DNR) rules**.
2. **Page inspection:** On **all accessible HTTP/HTTPS websites** (not a testing allowlist), extract the current page URL, title, headings, and up to approximately **1,000 words of relevant visible body/article text**. Send this as structured data from a content script to the service worker. When DNR blocking is enabled, the original pages of the five strictly blocked domains are redirected before a content script can read them; when blocking is disabled, those domains are eligible for extraction too.
3. **Extension UI:** Display the extraction for the **currently active tab** in a side panel. Provide a toolbar popup with an **on/off switch for website blocking**.

The test should teach Chrome extension architecture and offer a clean base for the future Eclipse product. **Do not build the full product yet.**

### Important design distinctions

- A **DNR redirect** loads an extension-owned `blocked.html` *instead of* the prohibited website. It is **not** an overlay inserted into that website.
- The **blocking toggle** controls the dynamic DNR rules. It does **not** enable/disable content extraction in this prototype.
- The **service worker** coordinates messages, rules, and state; it does **not** parse the DOM and is **not continuously running**.
- The Chrome extension is voluntary and can be disabled or uninstalled. Do **not** claim it is impossible to bypass.

## 2. Scope

### In scope (prototype)

- Manifest V3, vanilla JavaScript, HTML, CSS; no framework or bundler initially.
- Dynamic DNR redirect rules targeting **main-frame** navigations on the five selected domains and subdomains.
- An accessible, static extension-owned blocking page.
- A popup containing a clearly labeled blocking switch and current status.
- Persistent `blockingEnabled` state in `chrome.storage.local`, with startup/install reconciliation of stored state and installed DNR rules.
- Content extraction on **every accessible HTTP/HTTPS website** by default, using manifest `content_scripts.matches` patterns `"http://*/*"` and `"https://*/*"`; no site allowlist and no special exclusion for email, banking, or other ordinary HTTP(S) domains. Warn explicitly that broad site access can encounter sensitive content; continue to exclude passwords, form-control values, editable regions, hidden nodes, and irrelevant page chrome. Actual injection depends on Chrome site-access settings and browser restrictions.
- Visible text extraction with an upper bound of 1,000 words, separated from headings and title.
- Messages carrying `tabId` (obtained from `sender.tab.id` by the service worker), URL, title, headings, excerpt, word count, and capture timestamp.
- A side panel that shows the active tab's most recent extraction, or a meaningful empty/unavailable state.
- Manual functional test checklist and a small set of automated unit tests for pure utilities where feasible.

### Out of scope (do not implement)

- AI classification or local LLMs; server-side processing; transmitting webpage content off-device.
- Desktop monitoring, foreground-app blocking, native messaging, task manager resistance, operating-system security features.
- Accounts, cloud sync, analytics, tracking, monetization, schedules, timers, notifications, complex settings, or a remote blocklist.
- Persistent historical browsing logs or complete webpage archives.
- Guaranteed detection of all SPA page changes, incognito monitoring, `file://` inspection, Chrome internal pages, or other browser-restricted surfaces. These may be added later as separately scoped features.
- Chrome Web Store publication.

## 3. Architecture and data flow

### Blocking path

1. The user changes **Blocking enabled** in the popup.
2. The popup sends `SET_BLOCKING_ENABLED` to the service worker.
3. The worker updates dynamic rules through `chrome.declarativeNetRequest.updateDynamicRules()` and persists the desired state to `chrome.storage.local` after successful rule update. If updating fails, report an error rather than falsely displaying success.
4. On an eligible `main_frame` request to a blocked domain, DNR redirects the navigation to `/pages/blocked.html`.
5. Turning blocking off removes only Eclipse-owned dynamic rules, identified by a reserved ID range.

**Rule design:** Use five distinct, stable rule IDs. For each domain use `condition.requestDomains` where supported (covering the domain and its subdomains), `resourceTypes: ["main_frame"]`, and `action: { type: "redirect", redirect: { extensionPath: "/pages/blocked.html" } }`. Do not write competing `block` and `redirect` rules for the same request. Confirm schema compatibility with the selected Chrome version. `web_accessible_resources` must expose the redirect target to the required matching origins. DNR redirects requiring host access should use `declarativeNetRequestWithHostAccess` with the appropriate `host_permissions`; do not silently broaden permissions.

### Extraction path

1. A declared content script runs in the **top frame** of any accessible HTTP(S) page, normally at `document_idle`, subject to Chrome site-access restrictions. **No domain allowlist** is used. A page redirected by DNR to the extension-owned blocking screen never exposes its original DOM to that content script. Once blocking is turned off, the same domain should be extractable on its next successfully loaded page.
2. The script takes `location.href`, `document.title`, useful headings (`h1`–`h3`), and relevant visible text from `main`, `article`, or a fallback to the document body.
3. Exclude `script`, `style`, `noscript`, `nav`, `footer`, form controls, editable elements, hidden nodes, and other obvious irrelevant elements. Never read input values, passwords, or other form data. Do not collect cookies, browsing history, or network traffic.
4. Normalize whitespace and cap the excerpt to **1,000 words**; also apply a reasonable character limit to protect message size. If content is missing, send an empty excerpt rather than failing.
5. Send `PAGE_EXTRACTED` to the service worker. The service worker obtains the authoritative tab ID from the sender, validates message fields/size, and caches the last extraction **per tab** in memory while active or in `chrome.storage.session` if needed across worker restarts. Do **not** persist page text in `chrome.storage.local`.
6. The side panel asks for the extraction of the active tab using `GET_ACTIVE_TAB_EXTRACTION` and updates when tab selection changes or fresh extraction arrives. It should never show another tab's text as though it belonged to the active tab. **On navigation, invalidate stale per-tab extraction** (e.g., with `chrome.tabs.onUpdated` and a URL check). A tab redirected to `pages/blocked.html` must show a blocked/unavailable state, never content cached from its previously visited page.

**Prototype navigation limit:** A fresh extract on standard full page loads is required. Handling client-side navigation (`history.pushState`, SPA content mutations) can be added later; do not implement expensive indiscriminate `MutationObserver` scanning now.

### State model

- `chrome.storage.local`: `blockingEnabled` only (initially `false`, so loading the prototype does not unexpectedly block websites).
- Dynamic DNR rules: source of truth for **actually installed** blocking rules; reconcile against desired state upon service worker activation / install and when the popup queries state.
- `chrome.storage.session` (optional) or ephemeral per-tab cache: most recent extraction; never durable browsing history.
- UI: derive from a query to the service worker, not just an optimistic local switch value.

## 4. Repository layout

A **single monorepo** supports future browser, desktop, and shared logic. Create only the folders needed for the prototype today.

```text
project-eclipse/
├── README.md
├── .gitignore
├── docs/
│   ├── architecture/
│   │   └── chrome-extension-prototype.md   # This document
│   └── decisions/
│       └── 001-use-dnr-redirects.md
├── apps/
│   └── chrome-extension/
│       ├── manifest.json
│       ├── background.js                   # Message handling, state coordination
│       ├── content.js                      # Page extraction
│       ├── blocking/
│       │   └── rules.js                    # Construct, install, remove DNR rules
│       ├── popup/
│       │   ├── popup.html
│       │   ├── popup.js
│       │   └── popup.css
│       ├── sidepanel/
│       │   ├── sidepanel.html
│       │   ├── sidepanel.js
│       │   └── sidepanel.css
│       └── pages/
│           ├── blocked.html
│           └── blocked.css
└── tests/
    └── README.md                           # Manual scenarios + future tests
```

**Future only; do not create empty scaffolding:** `apps/desktop/`, `packages/`, and complex GitHub CI workflows. If Chrome service-worker ES module imports are used, configure the manifest correctly (`background.type: "module"`) and use relative URLs. The directory tree is a guide, not a requirement to add unnecessary abstractions.

### File ownership and responsibilities

| File | Primary responsibility |
| --- | --- |
| `manifest.json` | MV3 identity, service worker, action popup, side panel, permissions, content script match patterns, blocking resource exposure |
| `background.js` | Register listeners at top-level, validate messages, coordinate active-tab state, update persistence and DNR, reconcile enabled setting |
| `content.js` | Extract and sanitize page content; send `PAGE_EXTRACTED` only; no blocking logic |
| `blocking/rules.js` | Maintain five stable dynamic DNR rules, own ID range, reconciliation helpers |
| `popup/*` | Show on/off control, loading/error state, current blocking state |
| `sidepanel/*` | Render active-tab extraction safely using `textContent`, handle tab selection/new extraction/empty states |
| `pages/blocked.*` | Inform user that this site is blocked by Eclipse; no misleading claims of system-level lockout |
| `docs/decisions/*` | Record rationale and tradeoffs for meaningful architecture decisions |

## 5. Manifest and permissions

Use `manifest_version: 3` and specify a supported modern Chrome minimum version appropriate for all APIs used.

**Likely API permissions:**

- `declarativeNetRequestWithHostAccess` — redirect navigations for blocked sites with appropriate host permissions.
- `storage` — persist on/off and optionally retain short-lived extraction state in session storage.
- `sidePanel` — use the side panel API.
- `tabs` — convenient for identifying active tab and receiving tab selection/navigation events. Evaluate whether any subset can work without broad sensitive tab access.

**Host permissions:** Keep `host_permissions` scoped to the five blocked domains (including subdomains) when needed for DNR redirects. **Separately, content-script site access intentionally covers all normal HTTP(S) pages** via broad `content_scripts.matches`. The broad match patterns can trigger Chrome permission warnings and require site access to be granted; explain these clearly rather than silently narrowing extraction to test domains. Do not add a redundant global `host_permissions` entry unless an actual chosen API requires it (declared content-script matches grant the relevant injection access).

**Other manifest fields:**

- `action.default_popup` → `popup/popup.html`.
- `side_panel.default_path` → `sidepanel/sidepanel.html`.
- `background.service_worker` → `background.js`.
- `content_scripts` → `content.js` on **all HTTP(S) sites**, `matches: ["http://*/*", "https://*/*"]`, `run_at: "document_idle"`, and `all_frames: false` (top frame only).
- `web_accessible_resources` → `pages/blocked.html` (and any assets it needs) with match patterns sufficient for the DNR redirection target; avoid exposing unrelated files.

Example manifest fragment (merge into a complete valid MV3 manifest; do not blindly paste duplicate keys):

```json
"content_scripts": [
  {
    "matches": ["http://*/*", "https://*/*"],
    "js": ["content.js"],
    "run_at": "document_idle",
    "all_frames": false
  }
]
```

This deliberately requests access to website content across the browser. Explain Chrome's site-access warning to the developer, and ensure the extension can actually run on all eligible sites via Chrome's extension site-access controls. `host_permissions` and `content_scripts.matches` are distinct manifest fields; avoid adding global host access solely out of habit.

Do not invent permissions such as `viewURL` or `overlay`. Chrome's actual permission names must be used. Do not claim the extension will automatically work in Incognito; users must separately allow it in Chrome settings. Do not include Incognito support in acceptance criteria for v1.

## 6. Message contracts

Use consistent named messages, plain JSON-compatible payloads, and clear success/error responses. These are design contracts; the exact code can be chosen by Kilo.

### `PAGE_EXTRACTED` (content script → service worker)

```json
{
  "type": "PAGE_EXTRACTED",
  "payload": {
    "url": "https://example.org/article",
    "title": "Example article",
    "headings": ["Primary heading", "Subheading"],
    "excerpt": "First up to 1000 relevant visible words...",
    "wordCount": 7,
    "capturedAt": "2026-11-22T14:00:00.000Z"
  }
}
```

The worker must derive `tabId` from `sender.tab.id`; it must not trust a tab ID supplied by the webpage/content payload. Validate that the sender URL has an `http:` or `https:` scheme and is consistent with the claimed payload URL (without any site allowlist). Enforce reasonable string/array size ceilings.

### `GET_BLOCKING_STATE` (popup → worker)

Response: `{ "ok": true, "blockingEnabled": false }`, or `{ "ok": false, "error": "..." }`.

### `SET_BLOCKING_ENABLED` (popup → worker)

Request: `{ "type": "SET_BLOCKING_ENABLED", "enabled": true }`.

Response: `{ "ok": true, "blockingEnabled": true }` only after rules have been updated successfully; otherwise return an explicit error and preserve/reconcile state.

### `GET_ACTIVE_TAB_EXTRACTION` (side panel → worker)

Response: `{ "ok": true, "tabId": 123, "data": { ... } }`, or `{ "ok": true, "tabId": 123, "data": null }` if no extract exists. The side panel may also query `chrome.tabs` itself to identify the active tab, but only use one clear source of truth and handle `tabs.onActivated` / appropriate navigation events.

### `EXTRACTION_UPDATED` (worker → side panel, optional)

Include a `tabId` and current extraction. Side panel must update only if the event concerns its active tab. If no panel listener is present, the worker should not error; the side panel will request state on opening.

## 7. Privacy, reliability and security requirements

1. **Default off:** Blocking starts disabled on first installation.
2. **No external transmission:** All extracted text stays in the local browser extension context.
3. **Broad extraction by design:** All accessible HTTP(S) sites, including ordinary sensitive sites such as email or banking, are within scope if the user grants website access. This increases privacy exposure. Never collect password inputs, form values, editable fields, hidden content, cookies, tokens, or network traffic; do not send page text to any external endpoint. Explicitly disclose the broad scope in the README.
4. **Data minimization:** No form values, hidden text, cookies, auth tokens, or historical browsing logs.
5. **Safe UI:** Render webpage-derived strings via `textContent`, never `innerHTML`; do not interpret arbitrary page markup or scripts.
6. **Worker restarts:** Expect the MV3 service worker to stop when idle. Register event listeners at top level and persist only the state that must survive.
7. **Errors and empty states:** Show permission-restricted, no-content, unsupported-page, or no-active-tab states; never fabricate content.
8. **Browser exceptions:** `chrome://`, Chrome Web Store/restricted pages, and unsupported schemes may not allow content scripts. Handle gracefully.
9. **Rule safety:** Only remove Eclipse-owned DNR rule IDs; do not delete other rule IDs inadvertently.
10. **Scope discipline:** All accessible HTTP(S) sites are explicitly approved for content-script extraction in this prototype. Do not expand into other URL schemes, iframe inspection, privileged Chrome surfaces, data transmission, or extra permissions without asking the developer.

## 8. Milestones and acceptance criteria

### Milestone 1 — DNR blocking

Implement minimal MV3 manifest, service worker, DNR helpers, and blocked page. Initially allow a temporary developer-only enable mechanism if needed, but do not leave undocumented behavior in finished work.

**Pass when:**

- All five domains and selected subdomains redirect to Eclipse's blocking page on a new main-frame navigation when blocking is enabled.
- An unrelated domain loads normally.
- No Chrome extension errors appear in the extension service worker console.
- Refreshing a blocked page stays on a sensible blocking screen.
- The rule IDs are stable and retrievable through `getDynamicRules()`.

### Milestone 2 — Persistent toggle

Implement popup, `GET_BLOCKING_STATE`, `SET_BLOCKING_ENABLED`, persistence and reconciliation.

**Pass when:**

- Enabling installs rules; disabling removes them.
- Popup reflects actual saved/rule state after closing/reopening.
- Chrome restart or service worker suspension does not silently desynchronize state.
- Failed DNR update produces a visible error; the UI does not falsely indicate success.

### Milestone 3 — Content extraction

Implement the all-HTTP(S)-sites content script and structured messages with per-tab association. Extraction must remain independent of the blocking toggle.

**Pass when:**

- URL, title, headings and up to 1,000 words of relevant text are extracted on **multiple unrelated HTTP(S) sites**, not just preapproved testing hosts.
- When blocking is **enabled**, attempting to navigate to the five strictly blocked domains shows the block page, **not** an extract of their original content; unrelated sites continue extracting. Previously cached text from the same tab must not linger in the side panel.
- When blocking is **disabled**, the five formerly blocked domains load normally and extraction works on accessible pages there.
- Ordinary sensitive HTTP(S) sites are not silently excluded by domain; no password input, form-control value, hidden field, or editable-field content is collected.
- A page with little/no content returns a valid empty excerpt.
- Restricted browser pages and unsupported schemes are reported as unavailable without errors.
- The content script does not emit uncontrolled repeated messages on ordinary pages.

### Milestone 4 — Side panel

Implement active-tab display and updates when tab selection changes.

**Pass when:**

- Side panel displays extraction from the currently active tab, not a previous tab.
- Switching across two test tabs shows the corresponding content or a no-data state.
- Opening the side panel *after* extraction still shows the latest available state when possible.
- Closing and reopening the panel is safe; errors are not thrown if no listener is present.
- All webpage-derived content is rendered as text, not executable HTML.

### Required manual regression checklist

- [ ] Each of the five blocked sites redirects when on.
- [ ] Subdomain blocking works where expected.
- [ ] All five sites are accessible **and eligible for extraction** again when off.
- [ ] Unblocked HTTP(S) sites across different domains produce extracts whether blocking is on or off.
- [ ] No extract of the original blocked site appears when DNR redirects it to the block page.
- [ ] A normal site remains unaffected.
- [ ] Popup state survives close/reopen and browser restart.
- [ ] Two tabs have distinct extractions.
- [ ] Active-tab changes update the side panel.
- [ ] Empty and restricted pages show meaningful states.
- [ ] No console errors or runaway message loops.
- [ ] Incognito behavior is documented as out-of-scope, not silently assumed.

## 9. Instructions for Kilo Code

**Read this entire file before writing code.** Treat this document as the implementation contract for the **first prototype only**.

1. Inspect the existing repository and preserve any user-written files; do not overwrite or delete without asking.
2. Implement **Milestone 1 only** in the first coding session. Before writing files, briefly list intended files, permissions, and API approach and identify any Chrome API constraints.
3. Favor readable, beginner-friendly, small modules in vanilla JavaScript. Add explanatory comments where the architectural choices are non-obvious. Avoid frameworks, databases, backend services, dependencies, and build tooling unless strictly necessary.
4. Use only actual Manifest V3 API names and valid schema. Consult official Chrome docs if an API behavior is uncertain.
5. Avoid `eval`, remote code, remote text upload, unsafe DOM insertion, and unnecessary API permissions. Broad **content-script** access to HTTP(S) sites is a deliberate approved requirement; keep DNR **host permissions** limited to blocked domains unless an API demonstrably needs more.
6. After each milestone, provide: (a) files created/changed, (b) design decisions, (c) how to load/test in Chrome, (d) what was and wasn't actually tested, and (e) limitations / open issues.
7. **Do not automatically start the next milestone.** Ask the developer to review the results and authorize continuing.
8. Never claim tests passed unless actually run; if browser execution is unavailable, give precise manual steps.
9. Create a small commit for each completed, approved milestone; do not push to GitHub or publish the extension without explicit developer approval.
10. Flag discrepancies between this document and Chrome's current documentation rather than silently changing the project scope.

### Suggested first Kilo Code message

> Read `docs/architecture/chrome-extension-prototype.md` in full. We are building only the Project Eclipse Chrome Manifest V3 test extension, not the full Eclipse product. Inspect the repository and propose the specific files and Chrome permissions for Milestone 1. Then implement Milestone 1 only: DNR dynamic rules to redirect the five blocked domains to an extension-owned block page, with safe initial disabled state. Use vanilla JS/HTML/CSS, avoid unnecessary dependencies, and explain how I can load and manually test it using chrome://extensions. Do not start Milestone 2 or push commits without my approval.

## 10. GitHub and local setup checklist (before asking Kilo to implement)

1. Install Git, Google Chrome, VS Code, and Kilo Code (as applicable); configure Git identity (`git config --global user.name` and `git config --global user.email`).
2. Create a **private** GitHub repository called `project-eclipse` (private is recommended while the architecture and prototype are changing).
3. Clone the repository locally and open its root folder in VS Code/Kilo Code; don't open only the PDF or a separate downloads folder.
4. Create the `docs/architecture/` directory. Save this document as `docs/architecture/chrome-extension-prototype.md`.
5. Add a basic `.gitignore` for OS/editor files, local `.env` files, secrets, dependency/build output (`node_modules/`, `dist/`, etc.) if introduced, and Kilo-specific sensitive configuration. Do not ignore necessary source or architecture files.
6. Add a brief `README.md` describing the goal, prototype-only status, current milestone, and how to load the extension once available.
7. Make a **baseline commit** before using the coding agent (e.g., `docs: add Eclipse prototype architecture`). Commit the architecture document and README; do not include credentials or private user data.
8. Open a feature branch such as `feature/extension-m1-dnr` before the first implementation. Keep `main` stable and use a new branch for each later milestone.
9. In Kilo, make sure the selected workspace is the repository root. Review its file-write, terminal-execution, and Git permissions. Prefer approval before commands or multi-file changes while learning.
10. Give Kilo the **Suggested first Kilo Code message** above. Review the diff and manual tests at the end of each milestone before merging or continuing.

### Example starting commands

```bash
git clone https://github.com/YOUR_USERNAME/project-eclipse.git
cd project-eclipse
mkdir -p docs/architecture
# Copy this document into docs/architecture/chrome-extension-prototype.md
# Add README.md and .gitignore
git add README.md .gitignore docs/architecture/chrome-extension-prototype.md
git commit -m "docs: add Eclipse prototype architecture"
git push -u origin main
git switch -c feature/extension-m1-dnr
```

On Windows PowerShell, create the directory with `New-Item -ItemType Directory -Force docs/architecture` instead of `mkdir -p`. If GitHub creates an initial README, clone first and edit the existing file rather than creating conflicting histories. Confirm the actual default branch name before pushing.

## 11. Future architecture (not part of this prototype)

When the browser extension is stable, evaluate:

- `apps/desktop/`: foreground application monitoring and self-controlled blocking UI.
- `packages/`: shared schemas and classification rules once genuinely reused.
- A local AI classifier with a documented inference interface, data handling policy, and measured performance.
- Native messaging between browser and desktop, only after clearly defining trust boundaries and lifecycle.
- Optional SPA detection, configurable domain blocklists, handling additional URL schemes or frames, and future user controls for pausing site inspection, with a separate privacy review.

Do not build these now.

## 12. References (official Chrome documentation)

- DNR: https://developer.chrome.com/docs/extensions/reference/api/declarativeNetRequest
- Manifest permissions: https://developer.chrome.com/docs/extensions/develop/concepts/declare-permissions
- Content scripts: https://developer.chrome.com/docs/extensions/reference/manifest/content-scripts
- Side Panel: https://developer.chrome.com/docs/extensions/reference/api/sidePanel
- Service worker lifecycle: https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle
- Chrome extension privacy: https://developer.chrome.com/docs/extensions/develop/security-privacy/user-privacy
