# Project Eclipse  
Project Eclipse aims to build a productivity App that allows users to productively use social media and browse the internet. It does so by using a local AI model that assesses whether the app or website open right now is related to the task on hand. The application is completely local, with no data shared outside of users' computers.

## Current Progress
Right now, the application is on version **`0.4.1`**. The [Chrome extension](apps/chrome-extension/) and the [Windows application](apps/desktop/) are implemented. The Windows application still needs to be tested on real Windows computers.

The Windows application currently does:
- Manage tasks, focus sessions and schedules.
- Check pages against the current tasks with a local AI model through llama.cpp.
- Let users explain why a blocked page is relevant.
- Minimize applications that do not fit the current tasks, if the user allows it.
- Apply optional daily time limits to websites and applications, without AI.

The Chrome extension currently does:
- Block the websites on the user's blocklist using DNR, with or without the Windows application.
- Cover pages that do not fit the current tasks.
- Capture URL, title, publisher, headings of loaded websites.
- Store snapshots in private session storage, does not store permanent browsing history.

## Repository Content
- [`apps/chrome-extension/`](apps/chrome-extension/) — Chrome extension implementation
- [`apps/desktop/`](apps/desktop/) — Windows application, messaging host and installer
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

### Desktop Application
- **Decision Engine:** Applies sessions, website lists and AI results.
- **Local AI Engine:** Evaluates the relevance of captured content to
  the user's current task.
- **Native Messaging Host:** Connects the Chrome extension to the
  application.
- **Application Monitoring:** Extends context-aware interventions
  beyond the browser, only with permission.

## Setup
The [desktop guide](docs/desktop-guide.md) explains how to install and build the
Windows application, select a model and solve problems.

The Chrome extension can also be used alone:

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
