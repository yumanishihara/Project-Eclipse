# Project Eclipse  
Project Eclipse aims to build a productivity App that allows users to productively use social media and browse the internet. It does so by using a local AI model that assesses whether the app or website open right now is related to the task on hand. The application is completely local, with no data shared outside of users' computers.

## Current Progress
Right now, the application is on version **`0.4.1`**, with the [Chrome extension](`apps/chrome-extension/`) under development. The desktop application and local AI integration are planned.

The Chrome extension currently does:
- Put block overlays for predetermined websites such as YouTube, Instagram, X, TikTok, and Facebook using DNR.
- Capture URL, title, publisher, headings of loaded websites.
- Store snapshots in private session storage, does not store permanent browsing history.

## Repository Content
- [`apps/chrome-extension/`](apps/chrome-extension/) — Chrome extension implementation
- [`docs/`](docs/) — Technical documentation
- [`design-journal/`](design-journal/) — Design decisions and development history
- [`tests/`](tests/) — Software tests
- [`AGENTS.md`](AGENTS.md) — Repository governance and development guidelines

## System Architecture
The system consists of two major components:

### Chrome Extension
- **Content Scripts:** Extract webpage information and display blocking
  overlays.
- **Service Worker:** Coordinates browser events, message passing,
  and session storage.
- **Declarative Net Request (DNR):** Enforces network-level blocking rules.
- **Side Panel:** Provides the user-facing interface.

### Desktop Application (Planned)
- **Local AI Engine:** Evaluates the relevance of captured content to
  the user's current task.
- **Application Monitoring:** Extends context-aware interventions beyond
  the browser.
- **Extension Communication:** Connects the Chrome extension to the
  local AI engine.

## Setup
The Chrome extension can currently be installed manually:

1. Clone or download this repository.
2. Open Google Chrome and navigate to `chrome://extensions/`.
3. Enable **Developer mode** in the upper-right corner.
4. Click **Load unpacked**.
5. Select the `apps/chrome-extension/` directory.
6. Open the extension from the Chrome toolbar to access its interface.

To apply subsequent source code changes, reload the extension from
`chrome://extensions/` and refresh the affected webpages.
The desktop application and local AI engine are not yet available.

## License
The existing [MIT license](LICENSE) is unchanged.
