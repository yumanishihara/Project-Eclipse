# Project Eclipse

Project Eclipse is an experimental focus-management application. This repository currently contains the **architecture and implementation plan for a small Chrome Manifest V3 extension prototype**. The full desktop application and AI features are **not implemented**.

## Prototype goals

1. Redirect navigation to five test-blocked domains using dynamic Declarative Net Request (DNR) rules.
2. With explicit opt-in, extract compact V3 metadata from **all accessible HTTP/HTTPS websites**: sanitized URL, title, description, headings, recognized submitted search, and capture time. No excerpts or word counts.
3. Display current-tab information in a Chrome side panel and control blocking from a popup.

## Architecture and agent instructions

- Specification: [`docs/architecture/chrome-extension-prototype.md`](docs/architecture/chrome-extension-prototype.md)
- Agent instructions: [`AGENTS.md`](AGENTS.md)
- Architectural decision records: [`docs/decisions/`](docs/decisions/)
- Current extraction contract: [`Phase 3 V3`](docs/architecture/phase-3-v3-metadata-extraction.md)
- Current viewer contract: [`Phase 4`](docs/architecture/phase-4-side-panel.md)

## Development status

**Phase 4: Native side panel** is implemented on top of the existing metadata-only V3 extension. It displays only a verified current snapshot for the active tab in its own window. The popup retains independent blocking/extraction controls and adds Open Side Panel. Durable storage contains settings only; snapshots stay in private session storage. AI and desktop integration are not implemented. No dependencies or build step are required.

**Repository layout discrepancy:** The actual V3/Phase 4 extension is in **`apps/chrome-extension/chrome-extension/`**. The outer `apps/chrome-extension/manifest.json` is the historical V2 extension, and the older regression suite targets that copy. Phase 4 deliberately leaves it untouched rather than move or overwrite working source. Load the nested manifest directory below; loading the outer directory will not run V3/Phase 4.

## Development environment

Use Google Chrome, VS Code with Kilo Code, and Git. Open the entire repository folder in VS Code, not the document alone. Review the architecture and `AGENTS.md` before starting a coding task.

## Running the prototype

1. Use Chrome **116 or newer**. The direct user-gesture `sidePanel.open()` and runtime context verification require 116; document identity and the session-storage budget are preserved.
2. Open `chrome://extensions` and enable **Developer mode**.
3. Choose **Load unpacked** and select this repository's **`apps/chrome-extension/chrome-extension/`** folder.
4. Grant the requested site access for the five blocked domains. Blocking starts **disabled** on a fresh installation.
5. Open Chrome's Extensions menu (puzzle icon), optionally pin **Project Eclipse Prototype**, and click its toolbar entry to open the popup.
6. Wait for the popup to verify state, then use **Website blocking**. The switch is disabled while loading or updating. Success is shown only after the worker verifies rules and saves the preference.
7. Read the separate **Page extraction** disclosure before opting in. Extraction defaults OFF, including for existing Phase 2 users. After enabling it, reload existing synthetic test tabs or navigate to a new page. No automatic injection/reload is performed.
8. Click **Open Side Panel** in the popup. The button is enabled after its own window ID is resolved; the actual open call runs directly from the click. Opening/refreshing never enables extraction. Native Chrome side-panel selection is also supported. Toolbar clicks still open the popup; there is no auto-opening on navigation.

For an existing installation, use **Reload** on its card at `chrome://extensions` after updating these files. Do not remove/reinstall if testing migration: that loses the old extension identity/storage. Disable any separate older Eclipse test copy to prevent its redirects interfering.

Keep the same nested unpacked path when testing preference persistence. Moving from the old outer V2 path to the nested V3 path may create a distinct extension ID; settings are not copied between identities.

## Side panel behavior

- Each global panel instance binds to its actual containing Chrome window, not the last-focused window. Two windows can show distinct active-tab snapshots concurrently.
- The read-only worker API is `{type: "GET_ACTIVE_TAB_EXTRACTION", windowId}`. Only the packaged side panel is authorized, with its Chrome runtime document context matched to the explicit window. No arbitrary-tab getter or storage dump is exposed.
- Reads use the extraction queue and existing route/document barriers, but never run capture initialization, write cache/settings, inject scripts, or force capture. The current tab is selected with an explicit window query and its V3 record is validated against authoritative current frame/document/route/generation. Consent, identities and current-origin site access are rechecked after awaits. Read-only `permissions.contains()` includes content-script origins and requires no additional permission; it never requests a grant. Known Chrome Web Store pages are unavailable even if a synthetic matching record exists.
- Panel invalidations immediately clear all previous metadata and increment a UI epoch; event bursts coalesce for 75 ms before a read. Superseded responses are discarded, including A-B-A switches and opt-out during an outstanding read. Tab activation/movement, current-tab navigation/SPA events, relevant storage/host-access changes, and panel resume trigger reads; background-tab/other-window updates are ignored.
- States are ready, loading, disabled, unavailable, no snapshot, no active tab, and error. Every non-ready state removes the old values/time, not just hides them. Refresh retries a read only. Missing publisher metadata uses honest placeholders; metadata is inert text, including the non-clickable sanitized URL. Capture time is the stored ISO UTC value, not a live clock.
- Cache loss, an uninjected existing tab, withheld site access, restricted/redirected pages, or uncertain runtime context can legitimately yield no data. Enable extraction via the popup and manually reload an eligible page if appropriate. No polling or worker keep-alive is used.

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

Use the [Phase 4 two-window/manual acceptance checklist](tests/phase-4-manual.md). The existing loopback fixture server now serves metadata-only viewer fixtures under `/p4/robotics`, `/p4/astronomy`, `/p4/missing`, and `/p4/hostile`. Do not use real email, banking, private searches, or other personal content while debugging. Never paste real snapshots into AI tools, issue reports, or test output. Earlier V1/V2 manuals describe the historical outer extension and are not the current extraction contract.

## Extraction and privacy

- Broad `content_scripts.matches` covers **all accessible HTTP(S) websites**, not a site allowlist. Chrome may warn that the extension can read/change site data. Injection still depends on site-access grants and Chrome restrictions. Scripts may load while extraction is OFF, but they must obtain worker consent before inspecting content or parsing searches.
- **Page extraction** is explicitly opt-in and independent of **Website blocking**. Metadata on sensitive sites can still reveal personal information. Filtering and URL redaction are not exhaustive secret detection, and publisher descriptions may be generic, misleading, or missing.
- V3 reads only title, specifically permitted description meta tags in head, and eligible visible H1-H3 descendants. No body paragraphs, text pools, random samples, excerpts, wordCount, form values, passwords, editables, hidden body text, frames, cookies, keystrokes, page storage, network responses, or arbitrary form submissions are collected.
- Description uses the first nonempty standard `name=description`, then Open Graph fallback, otherwise null; there is no body-text fallback. Headings prefer heading-bearing main regions, then article regions, then eligible body headings. UI/private/hidden regions remain excluded; meaningful article headers are retained.
- V3 bounds: title 200 UTF-16 units; metaDescription 500; up to 15 distinct H1-H3 headings, each 200; sanitized URL 2,048; recognized query 500. Metadata truncation avoids splitting a surrogate pair. Head inspection, ancestry and heading discovery share 10,000 visited nodes; head meta candidates are capped at 100, heading candidates at 100, depth at 256.
- Metadata comparison is deterministic and excludes the timestamp; duplicate notifications and retries retain the same bounded capture, while a new authorized document/route generation is a new capture. Panel reads do not recollect metadata or add a new timestamp.
- URLs retain only HTTP(S) origin/path, without credentials, arbitrary query parameters, or fragments. Obvious sensitive route portions are redacted or omitted. This heuristic cannot recognize every secret-bearing path. Raw URLs are used transiently for validation; route metadata holds an opaque fingerprint and capture generation rather than the raw URL.
- Submitted queries are recognized only from exact supported host/path/parameter combinations: Google `google.com`/`www.google.com` `/search?q=`, Bing `bing.com`/`www.bing.com` `/search?q=`, DuckDuckGo `duckduckgo.com`/`www.duckduckgo.com` `/?q=`, Yahoo `search.yahoo.com` `/search?p=`, YouTube `youtube.com`/`www.youtube.com`/`m.youtube.com` `/results?search_query=`. Other sites still receive ordinary extraction. Country-domain variants are not implicitly supported. No typing, omnibox interception, or query inference from text/title occurs.
- `chrome.storage.local` holds `blockingEnabled` and `extractionEnabled` only as Eclipse settings (unrelated existing keys are left intact). Latest snapshots use `pageSnapshot:<tabId>` and temporary identity metadata uses `pageNavigation:<tabId>` in `storage.session`, restricted to trusted extension contexts. No browsing content is stored durably or sent externally.
- Each accepted snapshot is tied to Chrome's trusted tab, top-frame document ID, current route, and capture generation. Navigation invalidates stale data; delayed captures cannot repopulate an invalidated generation. GET/SET extraction operations, lifecycle changes, and snapshot writes share a serialized queue, separate from blocking.
- Only the latest snapshot per tab is kept, capped at 100 tab records and 48 KiB per snapshot. Least-recently captured records are evicted. Chrome quota/write failures are reported as unavailable data; unrelated session data and Chrome's memory accounting can impose a lower practical limit. Phase 4 does not increase quotas/retention or create panel-specific storage.
- Turning extraction OFF stops acceptance, sends acknowledged control-only cancellations to current top-frame scripts/known documents, and purges extraction snapshots/metadata while preserving blocking settings and unrelated storage. This cancels a delayed enabled handshake before it can inspect content. Tab enumeration uses IDs only and needs no broad `tabs` permission. A session-only `extractionOptOutPending` flag preserves stop intent across worker suspension if saving OFF or clearing fails; subsequent requests/worker initialization retry. Cleanup is attempted even when the settings write fails. No OFF success is returned until these steps complete. Enabling may require reloading existing tabs. No page text is logged.
- Worker suspension retains session snapshots; the first extraction operation after restart validates saved identities against current frames. Browser restart/extension reload clears session data, not settings; reload synthetic test tabs for fresh injection. Full navigation, URL-changing SPA routes, and persisted `pageshow` restoration are supported. SPA refresh uses a bounded debounce; same-URL asynchronous updates and very late-loading content are best effort, without blanket mutation observers or continual polling.

## Automated checks

With Node.js 22.7 or newer, run from the repository root:

```sh
node --test tests/milestone1.test.mjs
node --test tests/phase2.test.mjs tests/popup.test.mjs
node --test tests/extraction-*.test.mjs
node --test tests/v3-baseline.test.mjs tests/panel-read.test.mjs tests/panel-open.test.mjs tests/sidepanel.test.mjs tests/phase4-integration.test.mjs
```

The historical suites retain outer V2 regression coverage; the new V3 baseline and Phase 4 tests explicitly import the nested current root. Chrome APIs, event ordering and DOM are mocked; tests do not establish actual native user activation, two-window Chrome binding, injection, CSS/accessibility, site-access behavior, or DNR/network integration. Browser checks are documented separately and must not be inferred from mock passes.

## Project scope

This is a local-only prototype. Phase 4 adds only `sidePanel` to existing `declarativeNetRequestWithHostAccess`, `storage`, and `webNavigation`. Version changes from 0.3.0 to 0.4.0; minimum Chrome from 112 to 116; `side_panel.default_path` is `sidepanel/sidepanel.html`. DNR host permissions and broad HTTP(S) content-script matches are unchanged. Only blocking HTML/CSS are web-accessible; the panel is not exposed. There are no `tabs`, `activeTab`, `scripting`, `history`, `cookies`, `webRequest`, unlimited storage, or incognito enhancements. No AI, external calls, exports, clipboard automation, or durable browsing history is implemented.

Blocking is voluntary and bypassable by disabling/uninstalling the extension or withholding site access. It affects new main-frame network navigations, not already open documents, embedded frames, or every resource request. Other extensions and responses served directly by website service workers can affect DNR behavior. Chrome internal/restricted pages and unsupported schemes are outside scope. Incognito monitoring is not implemented or included in acceptance tests.

Turning blocking OFF does not restore an original URL from the block page, and refreshing that extension page does not retry the original navigation. Enter the website URL again. Verified ON means the canonical DNR rules are configured, not guaranteed enforcement under every Chrome permission or extension configuration.
