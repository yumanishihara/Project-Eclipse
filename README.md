# Project Eclipse  
Project Eclipse aims to build a productivity App that allows users to productively use social media and browse the internet. It does so by using a local AI model that assesses whether the app or website open right now is related to the task on hand. The application is completely local, with no data shared outside of users' computers.

## Current Progress
Right now, the application is on version **`0.4.1`**. The [browser extension](apps/chrome-extension/) and the [desktop application](apps/desktop/) are implemented. The application still needs to be tested on real Windows and Mac computers.

The desktop application (Windows 11, early version for macOS) currently does:
- Manage tasks, focus sessions and schedules.
- Check pages against the current tasks with a local AI model through llama.cpp.
- Let users explain why a blocked page is relevant.
- Download a tested AI model that fits the computer.
- Watch that the extension works in each browser.
- Minimize applications that do not fit the current tasks, if the user allows it.
- Apply optional daily time limits to websites and applications, without AI.

The extension for Chrome, Edge, Brave, Opera, Vivaldi and Firefox currently does:
- Block the websites on the user's blocklist using DNR.
- Cover pages that do not fit the current tasks.
- Read pages only for a check during a focus session, and store nothing about them.

## Repository Content
- [`apps/chrome-extension/`](apps/chrome-extension/) — Browser extension
- [`apps/desktop/`](apps/desktop/) — Desktop application, messaging host and installer
- [`docs/`](docs/) — Technical documentation
- [`design-journal/`](design-journal/) — Design decisions and development history
- [`tests/`](tests/) — Software tests
- [`AGENTS.md`](AGENTS.md) — Repository governance and development guidelines

## System Architecture
The system consists of two major components:

### Browser Extension
- **Content Scripts:** Extract webpage information and display blocking
  overlays.
- **Service Worker:** Coordinates browser events, message passing,
  and session storage.
- **Declarative Net Request (DNR):** Enforces network-level blocking rules.
- **Popup:** Shows the state of the session and the page.

### Desktop Application
- **Decision Engine:** Applies sessions, website lists and AI results.
- **Local AI Engine:** Evaluates the relevance of captured content to
  the user's current task.
- **Native Messaging Host:** Connects the browser extension to the
  application.
- **Application Monitoring:** Extends context-aware interventions
  beyond the browser, only with permission.

## Setup
The [desktop guide](docs/desktop-guide.md) explains how to install and build the
application, connect other browsers, select a model and solve problems.

To load the Chrome extension from this repository:

1. Clone or download this repository.
2. Open Google Chrome and navigate to `chrome://extensions/`.
3. Enable **Developer mode** in the upper-right corner.
4. Click **Load unpacked**.
5. Select the `apps/chrome-extension/` directory.
6. Open the extension from the Chrome toolbar to access its interface.

To apply subsequent source code changes, reload the extension from
`chrome://extensions/` and refresh the affected webpages.

## License
The existing [MIT license](LICENSE) is unchanged.
