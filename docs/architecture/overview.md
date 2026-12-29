# Architecture Overview

Project Eclipse consists of a desktop application targeting Windows 11 and a Chrome Manifest V3 extension. The application manages focus sessions and daily limits, checks task relevance with local inference, and can observe which program is in front on Windows; the extension carries out browser decisions. Native Windows acceptance is incomplete. The extension also works alone: voluntary blocking, independently opt-in metadata capture, and a read-only side panel. macOS/Apple Silicon and the MacBook Neo minimum target are intended but unverified. Anti-circumvention is not a goal.

## Document Responsibilities

| Document | Responsibility |
| --- | --- |
| [Overview](overview.md) | Product boundary, component relationships and repository map |
| [Chrome extension](chrome-extension.md) | Implemented architecture, data/API contracts, security boundaries and decision rationale |
| [Desktop](desktop.md) | Decision rules, protocol, AI runtime, privacy and security of the application |
| [Desktop guide](../desktop-guide.md) | Installation, use, building and troubleshooting |
| [Requirements](../requirements.md) | Stable requirement IDs, implementation status, acceptance expectations and decisions and corrected defects |
| [Roadmap](../roadmap.md) | Sequential development stages, scope/verification gates and deferred work, not implementation authorization |

Manual acceptance procedures live in [desktop](../../tests/manual/desktop-acceptance.md), [blocking](../../tests/manual/blocking.md), [metadata](../../tests/manual/metadata.md) and [side panel](../../tests/manual/sidepanel.md). These are procedures, not evidence that Chrome checks passed.

## Components

This diagram shows the extension without the application. [Desktop](desktop.md) shows how both work together.

```mermaid
flowchart TD
  Popup[Popup: independent blocking and extraction controls] --> Worker[MV3 service worker]
  Popup -->|Direct user gesture| PanelAPI[Chrome native side panel]
  Worker --> DNR[Dynamic navigation redirect rules]
  DNR --> Blocked[Packaged blocking page]
  Worker <--> Local[Local storage: two settings]
  Content[Authorized top-frame content script] -->|Seven-field metadata| Worker
  Navigation[Chrome navigation and tab lifecycle] --> Worker
  Worker <--> Session[Trusted session storage: latest per-tab snapshot and identity]
  PanelAPI --> Panel[Read-only own-window panel]
  Panel -->|Validated current view request| Worker
```

The browser evaluates installed DNR rules without a continuously running worker. Content scripts inspect metadata only after an authorized handshake. The worker owns settings, validates captures and invalidates obsolete identities. The panel reads existing current data; opening it does not enable extraction, inject scripts or force capture.

## Repository Map

The only supported unpacked extension root is `apps/chrome-extension/`. Load that directory in Chrome 116 or newer. All extension-relative paths in these documents refer to that root.

| Path | Purpose |
| --- | --- |
| `apps/chrome-extension/manifest.json` | MV3 identity, minimum Chrome version, permissions and packaged entry points |
| `apps/chrome-extension/background.js` | Synchronous listener registration and controller dispatch |
| `apps/chrome-extension/blocking/` | Canonical DNR rules and serialized preference reconciliation |
| `apps/chrome-extension/content.js` | Authorized capture orchestration and bounded refresh |
| `apps/chrome-extension/extraction/` | Metadata, URL/search helpers and private session cache/lifecycle controller |
| `apps/chrome-extension/desktop/` | Connection to the application, rules for blocklist and limits, activity reports |
| `apps/chrome-extension/assessment/` | Page checks and overlay |
| `apps/desktop/` | Windows application, messaging host and installer |
| `apps/chrome-extension/popup/` | Verified independent switches and gesture-based panel opener |
| `apps/chrome-extension/sidepanel/` | Own-window read controller and inert metadata presentation |
| `apps/chrome-extension/pages/` | Static local redirect destination |
| `tests/integration/browser/` | Tests in Chromium with the messaging host and engine; need Playwright |
| `tests/` | Dependency-free JS unit/top-level integration tests, separately provisioned browser tests, fixtures and manual procedures |
| `apps/desktop/core/tests/` | Rust integration tests; Rust unit tests also remain inline |
| `evaluations/` | Synthetic model datasets, offline evaluation tooling/tests and historical outputs; not production inference |
| `tests/fixture-server.mjs` | Manual-only loopback fixture server |

There is no build step, framework, remote service or dependency requirement for the extension.

## Architecture Validation And Governance

`npm run test:architecture` enforces minimum requirements rather than a frozen directory inventory. It requires canonical extension ownership, essential entry points/component directories, existing local manifest-declared script/popup/panel files, the four official documents, valid private package configuration, synchronized package/extension release versions, classified active tests and shared local-state exclusions. It also checks obsolete application references in active application source, not only tests.

Additional architecture documents, supporting decision records, components, resources, test suites and non-Chrome applications are structurally permitted. Dependency maps may contain nonempty string declarations; no dependency is installed or approved by this check. Release-form version synchronization is retained without requiring a permanently zero major version or a literal current version. Generated worktrees/dependencies/build output and the dedicated test-fixture tree are not alternative active Chrome implementations.

The single active Chrome extension remains required; accepting another application's directory does not permit another copy of this extension. Temporary synthetic repository fixtures exercise both permitted expansion and rejected structural violations, without introducing those additions into the application.

Structural success is not authorization. [AGENTS.md](../../AGENTS.md) still requires explicit approval for additional applications, dependencies, frameworks, component responsibility changes and other significant architectural work. Reviewers must prevent competing authoritative specifications; automated tests cannot decide whether a supplementary document or a new component has been approved. Dependency declaration checks do not replace npm/package compatibility review, and lexical path checks do not constitute full import resolution or Chrome manifest acceptance.

## Privacy and Limits

Declared scripts cover all accessible HTTP(S) websites, including ordinary sensitive sites, not an allowlist. Chrome site-access settings and browser restrictions still govern injection. Broad access can expose sensitive titles, descriptions, headings and submitted searches even without body excerpts. Filters and URL redaction are not exhaustive secret detection.

Metadata captured under `extractionEnabled` stays in the extension and temporary session cache; it is not durable browsing history. Independent `pageReadingConsent` authorizes necessary local assessment content only during a focus session with an active task. Observing applications and reading window titles are two further permissions. None of the four includes another. [Data governance](../requirements.md#data-governance) distinguishes transient content, policy copies and authorized desktop persistence. Only local application assessment may use consented live content in its prompt; coding-agent prompts, diagnostics and tests use synthetic data. Blocking remains voluntary and bypassable.

## Historical Provenance

The six former architecture specifications and the accepted DNR decision are preserved in Git at `73f44f0`. Their chronological instructions are history, not the current workflow. Metadata-only panel capture supersedes that lane's earlier body/random-sampling designs; separately authorized local assessment remains distinct. The native side panel is implemented, not a future prerequisite. Consolidation and Stage 1 documentation do not create a release or establish browser acceptance.
