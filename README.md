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

Documentation and repository setup. Chrome extension implementation begins at **Milestone 1: DNR redirect blocking**.

## Development environment

Use Google Chrome, VS Code with Kilo Code, and Git. Open the entire repository folder in VS Code, not the document alone. Review the architecture and `AGENTS.md` before starting a coding task.

## Running the prototype

Once Milestone 1 has created the extension files, open `chrome://extensions`, enable Developer mode, choose **Load unpacked**, and select `apps/chrome-extension/`. Before then, there is no runnable extension.

## Project scope

This is a local-only prototype. It does not upload webpage text, perform AI inference, or provide operating-system-level enforcement. Its content script requests broad HTTP(S) site access; it must not read passwords, form values, editable fields, or hidden content. Chrome internal/restricted pages and unsupported schemes are not accessible, and incognito requires separate permission.
