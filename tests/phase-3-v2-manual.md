# Phase 3 V2 Acceptance and Diagnosis

## Investigation

The starting worktree contained completed Phase 1/2/3 V1 code, with **144 passing baseline tests**. No real browsing data was used to investigate the relevance complaint.

Before changing production code, two new synthetic regressions were run with `node --test tests/extraction-v2.test.mjs`. Both failed as expected on V1:

1. An eight-word teaser in the first article beat a much larger later article inside main. V1 selected the first root above a small character threshold rather than comparing relevance.
2. Recommendation and ad-slot divs inside main were included alongside the article. V1's tag/role exclusions did not recognize these class/id widgets.

Related source defects were also corrected: blanket HEADER exclusion discarded meaningful article headings, fixed tag-only separators misread CSS block content, and V1 limited the beginning of each text node/excerpt before random sampling could consider later text. These are demonstrated code/synthetic findings, not a claim to have diagnosed or inspected any particular private website.

## Algorithm

- Filter before collecting: ancestor visibility/privacy rules, forms/editables/frames, semantic UI regions, and explicit ancillary class/id tokens. Examples include `ad-slot`, `recommendations`, `related-posts`, `sidebar`, and `cookie-banner`. Substrings such as `adventure` are not excluded. Global headers are excluded, but headers in main/article remain eligible.
- Traverse once in DOM order. Preserve inline split words (`co<em>operate</em>`), actual whitespace, semantic and computed CSS block/layout boundaries. Do not concatenate independent rendered blocks into one word or duplicate nested roots.
- Rank semantic main/article roots using filtered character volume, a 35% paragraph-character bonus, a small capped heading bonus, and a 25% link-character penalty. Link density is soft: links, useful lists, search snippets, tables, and code remain eligible.
- Fall back to filtered body when semantic candidates are empty or below 45% of the filtered body score. A descendant article containing at least 70% of its parent's eligible text and substantive paragraph content can replace the surrounding main. Otherwise retain main for multiple articles/documentation/search. There is no absolute minimum that discards short pages.
- Shared collection budgets: 250,000 source-text characters (whitespace included), 20,000 DOM nodes, 10,000 text nodes, depth 256, and 30 semantic candidates. Incomplete trailing tokens at a traversal limit are removed. These are deterministic structural budgets, not a wall-clock guarantee.
- Tokenize the selected ordered pool before applying the output limit. For `N > 1000`, select `start = floor(Math.random() * (N - 1000 + 1))`; retain up to 1,000 consecutive words in original order. Shorter pools use all words and do not call the RNG.
- Apply the existing 12,000-character cap at whole-word boundaries. Recompute wordCount from retained words. A first token longer than the character budget yields an empty excerpt, rather than moving the window or inventing a partial word.
- Title and headings retain their original bounds independently; they are not prepended as extra text to the sampled window. Headings naturally encountered in the eligible DOM may still appear in the pool.
- Hash the full bounded pool and current route/metadata before sampling. Reuse the chosen bounded payload for duplicate notifications and failed/lost-response retries, including its timestamp. Suppress identical in-flight sends. New meaningful content/route/document captures can draw anew, without a deterministic URL seed. Generation rollover alone reuses the window but attaches the current authoritative generation when resubmission is necessary.
- Keep only a bounded chosen payload and numeric equality hint in the content script, never a full retained pool. OFF/STOP clears this retry state. The helper pool is not transmitted or persisted. PAGE_EXTRACTED fields, consent, session cache, query extraction, worker validation and permissions are unchanged.

Randomness applies to possible start positions in the scanned pool; it does not make every word equally likely to appear. Repeated windows are possible. This is a random excerpt, not a summary or guaranteed key passage.

## Actual Checks

- Baseline: 144 tests passed.
- Diagnosis: two new synthetic relevance tests failed on V1, then passed after correction.
- Focused V2 helper/content/integration run after review fixes: **73 passed, 0 failed**.
- `node --check tests/fixture-server.mjs`: passed without launching the server.
- `git diff --check`: no whitespace errors; Git emitted LF-to-CRLF warnings.

The final combined command is:

```sh
node --test tests/milestone1.test.mjs tests/phase2.test.mjs tests/popup.test.mjs tests/extraction-content.test.mjs tests/extraction-helpers.test.mjs tests/extraction-popup.test.mjs tests/extraction-cache.test.mjs tests/extraction-v2.test.mjs tests/extraction-v2-integration.test.mjs
```

Final combined result: **184 passed, 0 failed, 0 skipped**. A focused read-only review found two additional issues (an obsolete OFF handshake erasing newer selection state and CSS block text being merged); both were fixed, regression-tested, and verified by follow-up static review. A diff check confirmed the manifest, blocking modules/page, popup, worker/router, search helper, and session-cache implementation are unchanged.

Node tests use synthetic DOM/API mocks and injected RNG values. Actual Chrome injection/layout, browser restart/suspension, performance profiling, and manual sampling below were **Not run** by the coding agent. The fixture server was not launched.

## Manual Chrome Procedure

1. Use Chrome 112+. Reload the same unpacked extension in `chrome://extensions`, preserving its identity/settings. Do not install a second conflicting copy. No new permission prompt is expected from V2: the manifest is unchanged.
2. Review the existing Page extraction disclosure. Enable extraction explicitly, leave its state independent of blocking, and reload test tabs to inject updated scripts.
3. Start the existing manual-only loopback server from the repository root:

```sh
node tests/fixture-server.mjs
```

4. Open `http://127.0.0.1:8765/v2`. It serves 5,000 numbered synthetic content words, meaningful article headings/introduction, an earlier teaser, recommendation/ad/sidebar/cookie widgets, and hidden/form/editable/iframe sentinels. Stop the server with Ctrl+C when finished. Nothing is sent to external services.
5. Open this extension's service-worker DevTools console. Inspect synthetic snapshots only:

```js
Object.entries(await chrome.storage.session.get(null))
  .filter(([key]) => key.startsWith("pageSnapshot:"))
  .map(([key, record]) => ({
    key,
    url: record.data.url,
    firstWords: record.data.excerpt.split(" ").slice(0, 5).join(" "),
    lastWords: record.data.excerpt.split(" ").slice(-5).join(" "),
    excerpt: record.data.excerpt,
    wordCount: record.data.wordCount,
    characters: record.data.excerpt.length,
    capturedAt: record.data.capturedAt
  }));
```

6. Confirm the excerpt contains ordered substantive text, not any `SENTINEL`. On this fixture the 1,000-word window fits the character budget. Article headings/introduction add a few words before the numbered pool; exact numbered start indices are asserted on a heading-free 5,000-token unit fixture, not assumed here.
7. Reload the same page several times. Each new document may choose a different start; results must not always be the first words. An individual repeated result is valid. Do not use flaky browser/statistical tests as a substitute for exact injected-RNG unit tests.
8. Click **Notify unchanged route** repeatedly. Confirm the same excerpt is retained. Navigation machinery may replace a generation and need to restore a snapshot, but this must not draw another random window for unchanged content/URL. Merely inspecting cache or reopening the popup must not resample.
9. Click **Change topic using SPA navigation**. Expect a window from only the newly rendered topic (`robot` or `star`), never the previous topic. Also navigate rapidly between `/v2/robotics` and `/v2/astronomy`, reload, and use Back/Forward; old-document messages must not overwrite current content.
10. Open `/v2/short`. Expect all eligible short article text in order, subject to the character cap. Open `/empty`; expect empty excerpt/zero count, not UI filler or an exception.
11. Turn extraction OFF. Snapshots/metadata and transient selection must clear; subsequent pages must not produce captures. Confirm Website blocking remains unchanged. Repeat Phase 3 V1 lifecycle/search/privacy checks with synthetic data only.
12. Check the extension Errors area, worker console, and page content-script console for unexpected errors. Test missing site access and restricted pages normally; no auto-retry or polling loop should appear.

Never paste real browsing snapshots into Kilo, an AI tool, or a report. Use only synthetic fixture output for diagnosis.

## Acceptance Mapping

All Chrome/manual statuses: **Not run**. Automated evidence is separate.

| ID | Synthetic automated coverage and expected manual behavior |
| --- | --- |
| V2-01 | Entire 5,000-word ordered pool exists before sampling; nav/sidebar/widget sentinels absent; title/headings independent. |
| V2-02 | Injected RNG 0 returns words 1-1000 exactly. |
| V2-03 | Injected RNG 0.5 returns words 2001-3000 exactly. |
| V2-04 | Injected RNG 0.999999 returns words 4001-5000 exactly. |
| V2-05 | 999 and 1,000 words retain everything; 1,001 words tests inclusive first/last starts without off-by-one. |
| V2-06 | Empty/all-excluded document produces empty excerpt and zero count. |
| V2-07 | Later substantive article beats a teaser; dominant article preferred; multi-article main retained. |
| V2-08 | Tiny/empty semantic roots fall back to filtered body, not global header/menu/widget text; very short real content remains eligible. |
| V2-09 | Search snippets, high-link-density primary content, useful docs lists, tables, and code survive. |
| V2-10 | Hidden/form/editable/frame sentinels are not read; nested roots do not duplicate text; inline and CSS layout boundaries are preserved. |
| V2-11 | Character/source/node/depth/root budgets terminate; long words trim safely; wordCount is exact for the final excerpt. |
| V2-12 | Duplicate and pending events do not resample/send twice; failed/lost responses reuse the exact bounded payload; stale OFF responses cannot erase a newer ON capture. |
| V2-13 | New same-URL document or meaningful route/content change can draw a new window, without a persistent URL seed. |
| V2-14 | Existing blocking/search/consent/lifecycle tests remain, including cancellation before DOM access and rejection of stale documents. |
| V2-15 | Full pool absent from messages/cache/durable storage/logs; only chosen bounded payload retained transiently and cleared on STOP/OFF. |
| V2-16 | Integrated real helpers switch between distinct synthetic topic windows; rapidly alternate documents manually to verify actual Chrome freshness. |

## Limitations

- Root scoring and widget signals are heuristic; unfamiliar markup, ambiguous class names, complex application UI, or multiple equally substantive regions can still select imperfect content.
- Extremely large documents are sampled only within the bounded scanned prefix. Hidden/lazy/unloaded content, virtualized regions, and shadow DOM are not made available by randomization.
- Same-URL content arriving later than a bounded capture may be missed; V2 adds no MutationObserver, periodic polling, or broad new navigation machinery.
- Word counting is whitespace-based, not multilingual segmentation. Random windows may start mid-sentence or omit context. The character cap can produce fewer than 1,000 words.
- Computed styles improve boundaries but do not make this a full visual/accessibility-tree reader. Actual CSS/layout/browser behavior still requires manual verification.
- Numeric fingerprints can theoretically collide and are not a privacy/anonymization or security mechanism. Only trusted worker identity/generation checks authorize cache writes.
- Existing broad HTTP(S) opt-in privacy risks, bypassable browser-level blocking, and API/storage failure limitations remain. No Phase 4 viewer, manual-resample button, external processing, or new permission is introduced.
