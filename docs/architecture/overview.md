# Architecture Overview

Project Eclipse consists of a Windows application, which manages focus sessions and checks pages with a local AI model, and a Chrome Manifest V3 extension, which enforces the result. The extension also works alone: voluntary website blocking, independently opt-in page metadata capture, and a native read-only side panel. Monitoring of desktop applications is not implemented, and anti-circumvention is not a goal.

## Document Responsibilities

| Document | Responsibility |
| --- | --- |
| [Overview](overview.md) | Product boundary, component relationships and repository map |
| [Chrome extension](chrome-extension.md) | Implemented architecture, data/API contracts, security boundaries and decision rationale |
| [Desktop](desktop.md) | Decision rules, protocol, AI runtime, privacy and security of the application |
| [Desktop guide](../desktop-guide.md) | Installation, use, building and troubleshooting |
| [Requirements](../requirements.md) | Stable requirement IDs, implementation status, acceptance expectations and unresolved review items |
| [Roadmap](../roadmap.md) | Current maintenance target, verification gaps and unassigned future direction |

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
| `apps/chrome-extension/desktop/` | Connection to the application, blocklist rules |
| `apps/chrome-extension/assessment/` | Page checks and overlay |
| `apps/desktop/` | Windows application, messaging host and installer |
| `apps/chrome-extension/popup/` | Verified independent switches and gesture-based panel opener |
| `apps/chrome-extension/sidepanel/` | Own-window read controller and inert metadata presentation |
| `apps/chrome-extension/pages/` | Static local redirect destination |
| `tests/integration/browser/` | Tests in Chromium with the messaging host and engine; need Playwright |
| `tests/` | Dependency-free automated tests, synthetic fixtures and manual procedures |
| `tests/fixture-server.mjs` | Manual-only loopback fixture server |

There is no build step, framework, remote service or dependency requirement for the extension.

## Architecture Validation And Governance

`npm run test:architecture` enforces minimum requirements rather than a frozen directory inventory. It requires canonical extension ownership, essential entry points/component directories, existing local manifest-declared script/popup/panel files, the four official documents, valid private package configuration, synchronized package/extension release versions, classified active tests and shared local-state exclusions. It also checks obsolete application references in active application source, not only tests.

Additional architecture documents, supporting decision records, components, resources, test suites and non-Chrome applications are structurally permitted. Dependency maps may contain nonempty string declarations; no dependency is installed or approved by this check. Release-form version synchronization is retained without requiring a permanently zero major version or a literal current version. Generated worktrees/dependencies/build output and the dedicated test-fixture tree are not alternative active Chrome implementations.

The single active Chrome extension remains required; accepting another application's directory does not permit another copy of this extension. Temporary synthetic repository fixtures exercise both permitted expansion and rejected structural violations, without introducing those additions into the application.

Structural success is not authorization. [AGENTS.md](../../AGENTS.md) still requires explicit approval for additional applications, dependencies, frameworks, component responsibility changes and other significant architectural work. Reviewers must prevent competing authoritative specifications; automated tests cannot decide whether a supplementary document or a new component has been approved. Dependency declaration checks do not replace npm/package compatibility review, and lexical path checks do not constitute full import resolution or Chrome manifest acceptance.

## Privacy and Limits

Declared scripts cover all accessible HTTP(S) websites, including ordinary sensitive sites, not an allowlist. Chrome site-access settings and browser restrictions still govern injection. Broad access can expose sensitive titles, descriptions, headings and submitted searches even without body excerpts. Filters and URL redaction are not exhaustive secret detection.

Metadata captured for the side panel stays in the local extension context and temporary session cache; it is not durable browsing history. Page checks send a text sample to the local application, see [desktop](desktop.md#privacy-and-security). Use only synthetic data in diagnostics, prompts and test artifacts. Blocking is voluntary, affects eligible new main-frame requests, and can be bypassed by disabling/uninstalling the extension or withholding access.

## Historical Provenance

The six former architecture specifications and the accepted DNR decision are preserved in Git at `73f44f0`. Their chronological implementation instructions are design history, not the current development workflow. The metadata-only contract supersedes earlier body/excerpt/random-sampling designs; independent consent, lifecycle safety and blocking recovery remain requirements. The native side panel is implemented, not a future prerequisite. Consolidation does not create a new release or establish browser acceptance.
