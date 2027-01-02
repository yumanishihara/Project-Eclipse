# Architecture Overview

Eclipse consists of a desktop application for Windows 11 and macOS and a Manifest V3 extension for Chromium browsers and Firefox. The application manages focus sessions and daily limits, checks task relevance with local inference, and can observe which program is in front; the extension carries out browser decisions. This document describes the merged stabilization baseline `cad9266`, not the concurrent macOS port. The owner manually confirms reliable restriction of unrelated desktop applications during focus sessions; full Windows acceptance is still incomplete. The baseline macOS application can be built but has no recorded real-Mac acceptance; the MacBook Neo minimum target is unverified. Anti-circumvention is not a goal.

## Document Responsibilities

| Document | Responsibility |
| --- | --- |
| [Overview](overview.md) | Product boundary, component relationships and repository map |
| [Chrome extension](chrome-extension.md) | Implemented architecture, data/API contracts, security boundaries and decision rationale |
| [Desktop](desktop.md) | Decision rules, protocol, AI runtime, privacy and security of the application |
| [Desktop guide](../desktop-guide.md) | Installation, use, building and troubleshooting |
| [Requirements](../requirements.md) | Stable requirement IDs, implementation status, acceptance expectations and decisions and corrected defects |
| [Roadmap](../roadmap.md) | Sequential development stages, scope/verification gates and deferred work, not implementation authorization |

Manual acceptance procedures live in [desktop](../../tests/manual/desktop-acceptance.md) and [blocking](../../tests/manual/blocking.md). These are procedures, not evidence that Chrome checks passed.

## Components

```mermaid
flowchart LR
  Page[Content script in the page] <-->|Checks, overlay| Worker[Extension worker]
  Popup[Popup: state] --> Worker
  Worker --> DNR[Browser rules for blocklist and used-up limits]
  DNR --> Blocked[Packaged blocking page]
  Worker <-->|Native Messaging| Host[Messaging host]
  Host <-->|Authenticated local connection| Engine[Decision engine]
  Engine <--> AI[llama.cpp]
  Engine <--> Window[Eclipse window]
  Engine --> Programs[Windows of programs]
```

The engine decides, the extension carries out. The browser evaluates installed rules without a running worker. [Desktop](desktop.md) shows the details.

## Repository Map

The only supported unpacked extension root is `apps/chrome-extension/`. Load that directory in Chrome 116 or newer. All extension-relative paths in these documents refer to that root.

| Path | Purpose |
| --- | --- |
| `apps/chrome-extension/manifest.json` | MV3 identity, minimum Chrome version, permissions and packaged entry points |
| `apps/chrome-extension/background.js` | Synchronous listener registration and controller dispatch |
| `apps/chrome-extension/blocking/` | Canonical DNR rules and serialized preference reconciliation |
| `apps/chrome-extension/extraction/` | Page metadata, URL and search helpers |
| `apps/chrome-extension/desktop/` | Connection to the application, rules for blocklist and limits, activity reports |
| `apps/chrome-extension/assessment/` | Page checks and overlay |
| `apps/desktop/` | Desktop application for Windows and macOS, messaging host and installer |
| `apps/chrome-extension/browser.js` | What differs between browsers |
| `apps/chrome-extension/popup/` | State of session and page, older blocking switch |
| `apps/chrome-extension/pages/` | Static local redirect destination |
| `tests/integration/browser/` | Tests in Chromium and Firefox with the messaging host and engine; need Playwright |
| `tests/` | Dependency-free JS unit/top-level integration tests, separately provisioned browser tests, fixtures and manual procedures |
| `apps/desktop/core/tests/` | Rust integration tests; Rust unit tests also remain inline |
| `evaluations/` | Synthetic model datasets, offline evaluation tooling/tests and historical outputs; not production inference |
| `tests/fixture-server.mjs` | Manual-only loopback fixture server |

There is no framework, remote service or dependency requirement for the extension, and no build step except the generated manifest for Firefox.

## Architecture Validation And Governance

`npm run test:architecture` enforces minimum requirements rather than a frozen directory inventory. It requires canonical extension ownership, essential entry points/component directories, existing local manifest-declared script/popup files, the four official documents, valid private package configuration, synchronized package/extension release versions, classified active tests and shared local-state exclusions. It also checks obsolete application references in active application source, not only tests.

Additional architecture documents, supporting decision records, components, resources, test suites and non-Chrome applications are structurally permitted. Dependency maps may contain nonempty string declarations; no dependency is installed or approved by this check. Release-form version synchronization is retained without requiring a permanently zero major version or a literal current version. Generated worktrees/dependencies/build output and the dedicated test-fixture tree are not alternative active Chrome implementations.

The single active Chrome extension remains required; accepting another application's directory does not permit another copy of this extension. Temporary synthetic repository fixtures exercise both permitted expansion and rejected structural violations, without introducing those additions into the application.

Structural success is not authorization. [AGENTS.md](../../AGENTS.md) still requires explicit approval for additional applications, dependencies, frameworks, component responsibility changes and other significant architectural work. Reviewers must prevent competing authoritative specifications; automated tests cannot decide whether a supplementary document or a new component has been approved. Dependency declaration checks do not replace npm/package compatibility review, and lexical path checks do not constitute full import resolution or Chrome manifest acceptance.

## Privacy and Limits

Declared scripts cover all accessible HTTP(S) websites, including ordinary sensitive sites, not an allowlist. Chrome site-access settings and browser restrictions still govern injection. Broad access can expose sensitive titles, descriptions, headings and submitted searches even without body excerpts. Filters and URL redaction are not exhaustive secret detection. Websites in the register of private ones are never read; only their name is assessed.

`pageReadingConsent` authorizes necessary local page content only during a focus session with an active task. Observing applications and reading window titles are two further permissions. None of the three includes another. [Data governance](../requirements.md#data-governance) distinguishes transient content, policy copies and authorized desktop persistence. Only local application assessment may use consented live content in its prompt; coding-agent prompts, diagnostics and tests use synthetic data. The [open audit findings](../requirements.md#open-audit-findings) qualify implementation claims about heading visibility and private runtime-state clearing; the intended privacy contracts remain unchanged. Desktop classification has less context than website classification and lower owner-reported accuracy, independently of enforcement reliability. Blocking remains voluntary and bypassable.

## Historical Provenance

The six former architecture specifications and the accepted DNR decision are preserved in Git at `73f44f0`. Their chronological instructions are history, not the current workflow. The metadata side panel was removed in Phase II. Consolidation and Stage 1 documentation do not create a release or establish browser acceptance.
