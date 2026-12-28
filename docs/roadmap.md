# Roadmap

## Current Development Baseline

**Development baseline: 0.4.1.** The approved package and extension manifest version is `0.4.1`. This patch corrects native side-panel identity compatibility; it is not a claim of publication or release tagging.

The desktop application for Windows and its page checks are implemented on top of this baseline and wait for acceptance on Windows. Its version stays `0.4.1` until a release is approved. See [desktop architecture](architecture/desktop.md).

The implemented scope of the extension by itself is voluntary DNR blocking, independently opt-in seven-field metadata capture, and the native own-window read-only side panel. The supported extension root is `apps/chrome-extension/`; Chrome 116 or newer is required.

Repository consolidation has established one source root, classified tests, four official documents, shared governance and dependency-free npm checks without changing application bytes. [Requirements](requirements.md) owns behavior/status; [architecture](architecture/chrome-extension.md) owns implementation contracts. No further feature implementation or future release is assigned.

## Implemented Objectives

| Descriptive objective | Current status |
| --- | --- |
| Voluntary website blocking and persistent controls | Implemented; mock regression coverage, native acceptance remains separate |
| Independently opt-in metadata capture and temporary lifecycle | Implemented; seven-field contract, no body/random sampling |
| Native own-window active-tab metadata display | Implemented; read-only security and race regressions, Chrome verification still needed |
| Desktop application with sessions, rules, local AI, disputes and installer | Implemented; tested on Linux and partly under Wine, Windows acceptance not performed |
| Canonical repository and version-based governance | Structurally verified; approved private package baseline 0.4.0, no new release/tag |

## Remaining Application Acceptance And Review

The `0.4.1` patch replaces unsupported assumptions about mandatory native-panel sender document/window IDs with a unique initial-document binding. It preserves the metadata schema, extraction rules, Chrome minimum, permissions, read-only behavior and freshness/consent/access checks. Connected synthetic tests reproduce authorization rejection despite valid stored metadata, and exercise the corrected retrieval/rendering flow. Actual native query navigation, messaging context properties and two-window behavior remain Chrome verification items; mock success is not a native acceptance claim.

- Preserve the verified canonical structure and run applicable automated checks after future approved changes. Consolidation evidence is in [repository validation](../tests/manual/repository-validation.md): 323 current checks passed versus the 332 historical baseline, with explicit case migration accounting. Neither count proves native-browser acceptance.
- Execute [blocking](../tests/manual/blocking.md), [metadata](../tests/manual/metadata.md) and [side panel](../tests/manual/sidepanel.md) application acceptance with synthetic data in Chrome. These native checks have not been run by the coding agent; completed repository checks do not imply native-browser acceptance.
- Perform the [desktop acceptance](../tests/manual/desktop-acceptance.md) on Windows with Chrome and a real model.
- Review requirements ECL-035 and ECL-036, including API/non-atomicity limitations. A review item does not itself authorize a source change.
- Preserve provenance in Git `73f44f0`. Superseded active specifications and the separate ADR have been retired after consolidating their applicable rationale and constraints; no archive tree or new ADR series is retained.

## Future Direction

Future priorities, order, dates and versions are **not assigned**. The following are separate evaluation possibilities, not a committed release plan or authorization:

- Measure the classification quality of the application with labeled data before claiming accuracy, and compare checks with and without the text sample.
- Evaluate a signed installer and publication of the extension.
- Evaluate monitoring of desktop applications, other browsers and macOS, with a security and privacy review first.
- Consider additional providers, same-URL dynamic-content handling, user-configurable blocking or other browser capabilities only through separately scoped tasks. No extra schemes, frames, persistent history or permissions are implied.

## Historical Provenance

The six original architecture specifications and accepted DNR rationale are available at Git `73f44f0`. Earlier body-text/sampling designs were replaced by metadata-only capture; native side-panel implementation superseded its earlier future-only status. Earlier reports of developer verification do not substitute for the current native acceptance checklist. No Web Store publication or future version completion is evidenced here.
