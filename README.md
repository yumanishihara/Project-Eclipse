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

**Phase 3 V2: Randomized substantive content extraction** is implemented on top of Phase 1/2 blocking and Phase 3's independent opt-in. The popup has independent blocking and extraction switches. Durable storage contains settings only; page snapshots stay in private session storage. AI, the side panel, and desktop integration are not implemented. No dependencies or build step are required.

## Development environment

Use Google Chrome, VS Code with Kilo Code, and Git. Open the entire repository folder in VS Code, not the document alone. Review the architecture and `AGENTS.md` before starting a coding task.

## Running the prototype

1. Use Chrome 112 or newer (document IDs/lifecycle, document-targeted messaging, and the 10 MB session-storage budget are used).
2. Open `chrome://extensions` and enable **Developer mode**.
3. Choose **Load unpacked** and select this repository's `apps/chrome-extension/` folder.
4. Grant the requested site access for the five blocked domains. Blocking starts **disabled** on a fresh installation.
5. Open Chrome's Extensions menu (puzzle icon), optionally pin **Project Eclipse Prototype**, and click its toolbar entry to open the popup.
6. Wait for the popup to verify state, then use **Website blocking**. The switch is disabled while loading or updating. Success is shown only after the worker verifies rules and saves the preference.
7. Read the separate **Page extraction** disclosure before opting in. Extraction defaults OFF, including for existing Phase 2 users. After enabling it, reload existing synthetic test tabs or navigate to a new page. No automatic injection/reload is performed.

For an existing installation, use **Reload** on its card at `chrome://extensions` after updating these files. Do not remove/reinstall if testing migration: that loses the old extension identity/storage. Disable any separate older Eclipse test copy to prevent its redirects interfering.

## State and recovery

- The worker is the sole state writer. Blocking requests and extraction-setting mutations are accepted only from this extension's popup, not websites/content scripts. Content scripts may request only their extraction handshake and submit their own current snapshot. The popup does not write storage or rules directly.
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

For extraction, use the [Phase 3 V2 diagnosis, synthetic fixture, and acceptance checklist](tests/phase-3-v2-manual.md), along with the [Phase 3 V1 lifecycle/privacy checklist](tests/phase-3-manual.md). V2 supersedes V1's first-words selection and numeric-only dedupe description. Do not use real email, banking, private searches, or other personal content while debugging. Never paste real snapshots into AI tools, issue reports, or test output. There is no Phase 4 viewer yet; inspect synthetic snapshots only in the extension worker DevTools.

## Extraction and privacy

- Broad `content_scripts.matches` covers **all accessible HTTP(S) websites**, not a site allowlist. Chrome may warn that the extension can read/change site data. Injection still depends on site-access grants and Chrome restrictions. Scripts may load while extraction is OFF, but they must obtain worker consent before inspecting content or parsing searches.
- **Page extraction** is explicitly opt-in and independent of **Website blocking**. It may encounter sensitive visible content, including on email/banking sites. Known unsafe elements and URL patterns are filtered, but this is not exhaustive secret detection. Visible body text, titles, headings, paths, or submitted searches can still contain personal information.
- Extraction reads eligible rendered top-frame text, not raw HTML or input values. Forms, passwords, editable fields, hidden elements, script/style/template, navigation/footer, and embedded frames are excluded. No keystrokes, cookies, page storage, network responses, or arbitrary form submissions are read. Text below the viewport is eligible when rendered.
- V2 evaluates filtered article/main candidates using content volume, substantive paragraph text, headings, and a soft link-density penalty instead of choosing the first adequate-looking root. Dominant prose articles can win within main; multi-article/search/documentation main regions are retained. Filtered body is the fallback. Conservative semantic/class/id rules remove obvious sidebars, banners, ads, recommendations, menus, and cookie widgets while retaining meaningful article headers and useful lists/links/code/tables.
- The ordered bounded candidate pool is collected **before** the 1,000-word limit. For more than 1,000 words, one start index is chosen uniformly from `0` through `N - 1000`, inclusive; 1,000 consecutive words are selected without reordering. Shorter pools use all words. The existing 12,000-character cap then shortens at whole-word boundaries, with wordCount computed from the actual excerpt. An overlong first token can yield an empty excerpt. Title and headings remain separate, not prepended to the sample.
- A new document, meaningful route change, or changed eligible content can choose a fresh window. Identical content/route notifications reuse the window; a failed/lost response retries the same bounded payload and timestamp. Popup reads and worker restarts do not resample. A bounded selection plus numeric pool fingerprint is retained only in the content script for retry/stability and cleared on OFF/STOP. The full pool is never cached or transmitted. Fingerprints are equality hints, not security/anonymization, and collisions are theoretically possible.
- Random sampling is not summarization or a relevance guarantee: a window may start mid-sentence or miss the key passage. Uniformity applies to starting positions in scanned content, not every word's inclusion probability or unbounded/virtualized page content. Repeated random results are possible and are not failures.
- Bounds: title 512 characters; 30 distinct h1-h3 headings of 250 characters each; excerpt up to 1,000 whitespace-delimited words and 12,000 characters; sanitized URL 2,048 characters; search query up to 500 characters. Approximate word counting is not multilingual tokenization. Traversal is bounded, so extremely large pages may yield incomplete snapshots.
- Pool collection shares one pass capped at 250,000 source-text characters (including whitespace), 10,000 text nodes, 20,000 visited DOM nodes, depth 256, and 30 semantic candidates. It no longer clips each text node at 12,000 characters before sampling. Sampling on oversized pages is limited to the eligible prefix scanned within these deterministic budgets, not the entire unbounded page.
- URLs retain only HTTP(S) origin/path, without credentials, arbitrary query parameters, or fragments. Obvious sensitive route portions are redacted or omitted. This heuristic cannot recognize every secret-bearing path. Raw URLs are used transiently for validation; route metadata holds an opaque fingerprint and capture generation rather than the raw URL.
- Submitted queries are recognized only from exact supported host/path/parameter combinations: Google `google.com`/`www.google.com` `/search?q=`, Bing `bing.com`/`www.bing.com` `/search?q=`, DuckDuckGo `duckduckgo.com`/`www.duckduckgo.com` `/?q=`, Yahoo `search.yahoo.com` `/search?p=`, YouTube `youtube.com`/`www.youtube.com`/`m.youtube.com` `/results?search_query=`. Other sites still receive ordinary extraction. Country-domain variants are not implicitly supported. No typing, omnibox interception, or query inference from text/title occurs.
- `chrome.storage.local` holds `blockingEnabled` and `extractionEnabled` only as Eclipse settings (unrelated existing keys are left intact). Latest snapshots use `pageSnapshot:<tabId>` and temporary identity metadata uses `pageNavigation:<tabId>` in `storage.session`, restricted to trusted extension contexts. No browsing content is stored durably or sent externally.
- Each accepted snapshot is tied to Chrome's trusted tab, top-frame document ID, current route, and capture generation. Navigation invalidates stale data; delayed captures cannot repopulate an invalidated generation. GET/SET extraction operations, lifecycle changes, and snapshot writes share a serialized queue, separate from blocking.
- Only the latest snapshot per tab is kept, capped at 100 tab records and 48 KiB per snapshot. Least-recently captured records are evicted. Chrome quota/write failures are reported as unavailable data; unrelated session data and Chrome's memory accounting can impose a lower practical limit. Chrome 112 is the minimum to avoid the older 1 MB session quota.
- Turning extraction OFF stops acceptance, sends acknowledged control-only cancellations to current top-frame scripts/known documents, and purges extraction snapshots/metadata while preserving blocking settings and unrelated storage. This cancels a delayed enabled handshake before it can inspect content. Tab enumeration uses IDs only and needs no broad `tabs` permission. A session-only `extractionOptOutPending` flag preserves stop intent across worker suspension if saving OFF or clearing fails; subsequent requests/worker initialization retry. Cleanup is attempted even when the settings write fails. No OFF success is returned until these steps complete. Enabling may require reloading existing tabs. No page text is logged.
- Worker suspension retains session snapshots; the first extraction operation after restart validates saved identities against current frames. Browser restart/extension reload clears session data, not settings; reload synthetic test tabs for fresh injection. Full navigation, URL-changing SPA routes, and persisted `pageshow` restoration are supported. SPA refresh uses a bounded debounce; same-URL asynchronous updates and very late-loading content are best effort, without blanket mutation observers or continual polling.

## Automated checks

With Node.js 22.7 or newer, run from the repository root:

```sh
node --test tests/milestone1.test.mjs
node --test tests/phase2.test.mjs tests/popup.test.mjs
node --test tests/extraction-*.test.mjs
```

The dependency-free tests retain Phase 1/2 regressions and add synthetic search/sanitization, DOM filtering/bounds, consent, document freshness, session cleanup/capacity/failure, and extraction popup checks. Chrome APIs and DOM are mocked; these tests do not establish actual Chrome injection, permission behavior, layout visibility, or DNR/network integration. Real-browser results are recorded separately in the manual checklists.

## Project scope

This is a local-only prototype. Phase 3 adds only the `webNavigation` API permission to existing `declarativeNetRequestWithHostAccess` and `storage`, plus the intentionally broad HTTP(S) content-script matches. DNR `host_permissions` remain scoped to the five domains and subdomains. No redundant global host permissions are added. Only blocking HTML/CSS are web-accessible; extraction scripts and popup are not exposed. There are no `tabs`, `scripting`, `history`, `cookies`, `webRequest`, `sidePanel`, or incognito enhancements. No AI processing, external calls, or durable browsing history is implemented.

Blocking is voluntary and bypassable by disabling/uninstalling the extension or withholding site access. It affects new main-frame network navigations, not already open documents, embedded frames, or every resource request. Other extensions and responses served directly by website service workers can affect DNR behavior. Chrome internal/restricted pages and unsupported schemes are outside scope. Incognito monitoring is not implemented or included in acceptance tests.

Turning blocking OFF does not restore an original URL from the block page, and refreshing that extension page does not retry the original navigation. Enter the website URL again. Verified ON means the canonical DNR rules are configured, not guaranteed enforcement under every Chrome permission or extension configuration.
