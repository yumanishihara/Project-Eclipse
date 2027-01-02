# Chrome Extension Architecture

This document describes the extension in `apps/chrome-extension/`. All supported browsers use it; the differences are described [there](desktop.md#browsers). It carries out the decisions of the desktop application and does little without it. Application package version is `0.4.1`, Chrome manifest schema is `3`, and minimum Chrome is `116`. Intended behavior, status, defects and decisions are authoritative in [requirements](../requirements.md), not inferred from historical instructions or source alone.

## Manifest and Boundaries

| Configuration | Current value and purpose |
| --- | --- |
| `manifest_version` | `3` |
| `background` | Module service worker `background.js` |
| `action.default_popup` | `popup/popup.html`; toolbar action remains a popup |
| API permissions | `declarativeNetRequestWithHostAccess`, `storage`, `webNavigation`, `nativeMessaging`, `alarms` |
| Host permissions | `http://*/*`, `https://*/*`; Chrome requires them to redirect any website on the user's blocklist |
| Content matches | `http://*/*`, `https://*/*`, top frame only, isolated world |
| Scripts at `document_start` | `extraction/page-text.js`, `extraction/search-query.js`, `assessment/page-content.js`, `assessment/overlay.js`, `assessment/content.js` |
| Web-accessible resources | Only `pages/blocked.html`, `pages/blocked.css` and `pages/blocked.js`, because rules redirect to them |

There is no broad `tabs`, `activeTab`, `scripting`, `history`, `cookies`, `webRequest` or `unlimitedStorage` permission, or externally connectable API. `incognito` is `spanning`: one worker for both kinds of windows, see [Incognito windows](desktop.md#incognito-windows). Basic tab IDs/events and window selection do not require broad tab metadata access. 

## Ownership and Queues

`background.js` registers runtime, navigation and tab listeners synchronously. Its asynchronous recognized-message handler returns literal `true` and responds once. Unknown message types are not consumed. The worker is restartable, not a daemon.

`blocking/state.js` serializes blocking reads, writes and reconciliation. Rejected work does not poison subsequent operations. There is no polling or browser-wide transaction. The port to the desktop application is separate from this queue.

## Blocking and Recovery

The desktop application is the authority for blocking (D-07 in the [requirements](../requirements.md#design-decisions)). This section is about the switch of earlier versions, which worked without it. The popup shows it only while it is on or its state is unknown. **Move to Eclipse** adds its five websites to the desktop blocklist, turns on **Also block outside sessions**, waits until the browser confirms the new rules, and only then removes the older ones.

`blocking/rules.js` owns exactly IDs `1` YouTube, `2` Instagram, `3` X, `4` TikTok and `5` Facebook. Each priority-1 rule redirects `main_frame` requests using `requestDomains` (domain and subdomains) to `/pages/blocked.html`. Only these exact IDs may be replaced/removed; unrelated dynamic rules, including the desktop rules, remain intact.

The durable Boolean `blockingEnabled` is desired state. Installed canonical rules are actual configured state, classified as on/off/inconsistent with normalized ordering/default priority. Install, startup and popup GET reconcile the two through the same queue; correct rules are not rewritten.

Fresh install defaults OFF. For a legacy installation without a preference, a complete canonical owned rule set migrates ON; no owned rules migrates OFF. Partial/mismatched rules or an invalid preference correct to OFF with a bounded console warning. Migration saves the preference before repairing rules. Valid preferences are preserved, as are unrelated storage keys.

SET first reconciles the baseline, atomically updates owned DNR rules, verifies them, then saves and verifies the Boolean. Success requires both. On post-mutation failure, rollback independently attempts prior canonical rules and prior preference; failure remains an error even if rollback succeeds. A later GET/startup repairs toward the durable choice. Interruption before persistence therefore recovers toward the last saved choice. Popup closure does not cancel queued work.

The popup disables controls during requests, never displays a tentative change as confirmed, performs one recovery query after failure, preserves the error after recovery, and offers Retry when state is unknown. Reopening/focusing queries authority again.

## Desktop Integration

`desktop/connection.js` keeps one Native Messaging port open and reconnects with growing delays. `desktop/enforcement.js` validates the policy, keeps `desktopPolicy: {policy, contactAt}` in session storage and manages two ranges independently of manual IDs 1-5: 10000-10999 for the blocklist and 11000-11999 for used-up limits. `background.js` registers the 15-second heartbeat; `assessment/worker.js` reports connection/private-window access through the connection. An alarm exists before the first rule; changes are read back and compared, with retries after 1, 5 and 15 seconds, then once a minute, and failures shown in the popup. Offline retention is bounded by the [desktop recovery policy](desktop.md#loss-of-the-connection), subject to Chrome's alarm scheduling, not a hard wall-clock guarantee.

`desktop/renewal.js` compares the digest in its own code (`build.js`) with that file in the folder of the extension each time it connects to Eclipse. If an update replaced the files, it calls `chrome.runtime.reload()`, at most once for each digest (`renewedFor` in local storage). Packaging writes the digest; in the repository and for Firefox there is none, so nothing reloads. Pages that are already open have no working content script until they are reloaded, and Chrome turns the extension off on reload if developer mode is off.

`desktop/activity.js` reports every five seconds, and after a change of tab, window or address, which limited websites are in use. It sends only the identifiers of limits and does nothing while no website has a limit. Incognito windows count like others, and the report does not say which kind it was.

`assessment/worker.js` takes tab, document and address identity from the browser (in Firefox without document names, `browser.js` accepts a random one from the content script), refuses other frames, sanitizes the address and creates a digest of the normalized address. Each request says whether the page is in an Incognito window, as Chrome reports it; if that is unknown, it counts as one. The page is read only in the tab in use of a focused normal window, and this is checked again before each answer is passed on. Leaving the tab or page cancels the request in the desktop application. An answer is dropped if the document, address, policy revision or connection changed. Addresses are compared without the parts that the browser hides from the page: a text fragment (`:~:`, common in search results) and a name with a password.

`assessment/content.js` asks for preflight before collection; an `assess` answer follows desktop session/task/permission/rule checks. After the answer `private` the script reads nothing at all and asks for a decision without content, see [Private Websites](desktop.md#private-websites). Reading waits for a settled title. The excerpt filters visible, noneditable, nonform text; heading visibility remains AUD-01. Visible password/OTP fields, or an unavailable visibility API, skip collection; hidden password fields alone do not. After a check, changes are counted without collecting content, and reassessment uses a 5-to-60-second interval, less often when content is quiet.

A page without a decision stays open and says so. It is tried again after 15 seconds, then after longer pauses up to 4 minutes, and at once when the policy changes, for example because AI works again. Reasons that the user chose, such as working without AI, are shown once in ten minutes; failures, loading and pauses on every page. `desktop/badge.js` marks the button of the extension while a session is not fully enforced: "!" for a failure, a pause, a lost connection or missing rules, "…" while the model loads. It says nothing about pages and needs no permission.

`assessment/overlay.js` shows the notice and the overlay in a closed shadow root. While a scheduled session waits for a task, the overlay offers **Open Eclipse**. Keys typed there do not reach the page. The protocol and the rules are in [desktop architecture](desktop.md).

## Page Content

`extraction/page-text.js` and `assessment/page-content.js` are loaded on each page but read only when `assessment/content.js` was told to. What a page sends has exactly the first four fields; the worker refuses any other and adds the rest itself.

| Field | Type and bound |
| --- | --- |
| `title` | Normalized string, at most 200 units; empty permitted |
| `description` | Normalized string at most 500 units, or null |
| `headings` | At most 15 normalized strings, each at most 200 units |
| `excerpt` | Visible text of the main part, at most the length set in Eclipse and never above 4,000 units |
| Address, from the worker | Sanitized valid HTTP(S) string, at most 2,048 UTF-16 units, and a digest |
| Search, from the worker | Recognized submitted `searchQuery` at most 500 units, or null; the parser's provider name is not sent to the desktop |

Whitespace is collapsed and trimmed. Metadata truncation avoids cutting a surrogate pair.

The helper reads `document.title`, specifically permitted description tags in `document.head`, and filtered H1-H3 descendant text. First nonempty standard `name=description` wins (case-insensitive attribute value); otherwise first usable `property=og:description`; otherwise null. These specific head description attributes are the intended exception to the exclusion of hidden/non-rendered content. There is no JSON-LD, script or network fallback.

Heading discovery prefers all heading-bearing main/role-main regions, then article regions, then filtered body headings, in DOM order. It filters hidden/inert/aria-hidden/editable/form/frame content, navigation, footer, ancillary UI, dialogs and conservative exact class/id signals. Meaningful headers inside main/article are retained. Closed details expose only the first direct summary. No body text is read to score roots. Unlike the excerpt sampler, however, `extraction/page-text.js` accepts missing computed style and reads heading text without positive text visibility checks. Uniform exclusion of unknown/non-rendered heading text is therefore not established (AUD-01 in [open findings](../requirements.md#open-audit-findings)); the requirement to exclude it remains.

Head inspection, ancestor checks and heading discovery share 10,000 visited nodes. Meta candidates and heading candidates are each capped at 100; depth is capped at 256; each heading reads at most 1,000 source text units before normalization. Exhaustion returns a bounded eligible subset, not unsafe fallback text.

## URLs and Searches

Sanitized URLs retain HTTP(S) origin/path, omit credentials, arbitrary query and fragment, and redact the remainder of obvious credential/reset/token-like paths. Overlong paths fall back to a valid origin rather than a malformed truncation. Raw URLs are transient. Secret-bearing paths can escape the heuristic.

Only exact provider routes recognize submitted searches:

| Provider | Hosts | Path | Parameter |
| --- | --- | --- | --- |
| Google | `google.com`, `www.google.com` | `/search` | `q` |
| Bing | `bing.com`, `www.bing.com` | `/search` | `q` |
| DuckDuckGo | `duckduckgo.com`, `www.duckduckgo.com` | `/` | `q` |
| Yahoo | `search.yahoo.com` | `/search` | `p` |
| YouTube | `youtube.com`, `www.youtube.com`, `m.youtube.com` | `/results` | `search_query` |

URL parsing decodes once. Empty, repeated, oversized (before normalization), malformed/replacement-character queries, credentials, non-default ports, spoof hosts and unsupported routes return both search fields null. Country-domain variants are not implied. Other sites remain eligible for ordinary metadata. There is no typing, omnibox interception, arbitrary form capture or inference from title/text. A YouTube results document must actually load to be captured.

## Storage

| Area | Owned data |
| --- | --- |
| `storage.local` | `blockingEnabled` only; unrelated keys preserved. `extractionEnabled` of earlier versions is deleted |
| `storage.session` | `desktopPolicy: {policy, contactAt}` for recovery after a restart of the worker |

Session access is restricted to `TRUSTED_CONTEXTS`. No page content, address, search or decision is stored, from no kind of window. DNR rules persist separately and are reconciled after a restart.

## Runtime API

| Message | Authorized caller and response |
| --- | --- |
| `GET_BLOCKING_STATE` | Exact own popup URL, no sender tab; reconciled `{ok:true, blockingEnabled}` |
| `SET_BLOCKING_ENABLED`, Boolean `enabled` | Same popup; verified persisted result, or bounded error with `actualState` |
| `MOVE_BLOCKING` | Same popup; hands the older switch to the desktop application |
| `GET_DESKTOP_STATUS`, `OPEN_DESKTOP` | Extension pages; `OPEN_DESKTOP` also from the overlay |
| Page checks | The content script of a top frame, see [Desktop integration](#desktop-integration) |

No external message handler is registered. Errors and logs contain no page metadata, queries or raw URLs.

## Decision Rationale

The accepted DNR decision and its user-maintained rationale are consolidated here rather than retained as a separate active ADR.

**Context:** The extension must prevent eligible top-level navigation to five explicitly selected websites and show a blocking screen while enabled.

**Decision:** Use MV3 dynamic DNR rules to redirect eligible `main_frame` requests to the extension-owned, web-accessible `pages/blocked.html`. Install/remove only reserved owned IDs in response to the popup toggle.

**Why:** Browser-managed request interception catches normal navigations without continuously running JavaScript or a content script. Redirecting provides a visible explanation rather than only a network error.

**Tradeoffs:** A redirect replaces the destination; it is not an overlay. Navigation, caching and website service-worker paths can behave differently. Host permissions and appropriate `web_accessible_resources` are required. Blocking is voluntary and disableable, not an anti-circumvention security boundary. Installed canonical rules mean configured ON, not guaranteed enforcement under all access/extension configurations. Existing documents are not automatically closed/refreshed; OFF and refreshing the local block page do not restore/retry the original destination. Enter the website URL again.

The metadata lane with its side panel existed until Phase II. It showed the user what a page contains, needed a permission of its own and kept snapshots in session storage. The owner had it removed, and nothing else depended on it: checks read the page themselves, and the state of blocking and checks is in the popup and in Eclipse.

## Historical Provenance

Git `73f44f0` preserves the six original architecture specifications and `docs/decisions/001-use-dnr-redirects.md` (accepted 2026-11-22), including rationale now consolidated above. Earlier excerpt/sampling fields, limits, standalone developer controls and phase-specific instructions are historical, not alternative supported modes. Source was inspected in its former nested location before canonical consolidation; the supported root is now only `apps/chrome-extension/`. Historical mock evidence includes a 332-test baseline, not a new consolidation result or native Chrome acceptance.

## Official References

- [DNR](https://developer.chrome.com/docs/extensions/reference/api/declarativeNetRequest)
- [Permissions](https://developer.chrome.com/docs/extensions/reference/api/permissions) and [declarations](https://developer.chrome.com/docs/extensions/develop/concepts/declare-permissions)
- [Content scripts](https://developer.chrome.com/docs/extensions/reference/manifest/content-scripts)
- [Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/messaging) and [runtime contexts](https://developer.chrome.com/docs/extensions/reference/api/runtime)
- [Storage](https://developer.chrome.com/docs/extensions/reference/api/storage) and [worker lifecycle](https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle)
- [Web navigation](https://developer.chrome.com/docs/extensions/reference/api/webNavigation), [tabs](https://developer.chrome.com/docs/extensions/reference/api/tabs) and [windows](https://developer.chrome.com/docs/extensions/reference/api/windows)
