# Eclipse  
Eclipse is a local-first productivity application that assesses whether the current website or desktop application relates to the user's task. AI assessment runs locally; browsing content is not sent to remote AI services. User-requested model downloads contact Hugging Face, builds with a source for updates look there once a day, and installer prerequisites may require downloads. See the [privacy and data boundaries](docs/requirements.md#data-governance).

## Current Progress
The development version remains **`0.4.1`**. Phase III, the new interface and the preparation of a beta, is on the branch `phase-iii`; its [report](tests/manual/phase-iii-report.md) says what was tested and what is open. The [browser extension](apps/chrome-extension/) and [desktop application](apps/desktop/) are implemented, with automated regression coverage and limited manual evidence, not completed native acceptance or a production-readiness claim.

The project owner manually confirms reliable enforcement against unrelated desktop applications during focus sessions. Desktop classification is less accurate than website classification because only program identity and optionally a window title are available, rather than page context. This is a classification limitation, not failure of the minimize/hide mechanism. Broader Windows/browser/hardware checks and real-Mac acceptance remain open; see [status and evidence](docs/requirements.md#post-stabilization-baseline).

The desktop application (Windows 11, early version for macOS) currently does:
- Ask for your task in a small chatbar and run focus sessions, by hand or by schedule.
- Cover the screen when a scheduled session begins, until you say what you are working on. You can always skip it.
- Check pages against the current tasks with a local AI model through llama.cpp.
- Let users explain in the chatbar why they need a blocked page.
- Offer evaluated models for download and estimate which fit the computer.
- Watch that the extension works in each browser, and minimize a browser that is not covered.
- Minimize applications that do not fit the current task. It never closes a program.
- Apply optional daily time limits to websites and applications, without AI.

The extension for Chrome, Edge, Brave, Opera, Vivaldi and Firefox currently does:
- Block the websites on the user's blocklist using DNR.
- Cover pages that do not fit the current tasks.
- Read page content only for an authorized check during a focus session; store no page content in extension storage. The desktop has [separate, limited persistence](docs/requirements.md#data-governance).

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
  beyond the browser, only after the agreement at the first start.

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

## Acknowledgements
- Thanks to the developers and maintainers of Rust, Tauri, Tokio, TypeScript, Vite, and the browser and OS integration libraries used by Eclipse. See the [third-party component summary](apps/desktop/THIRD-PARTY.md).
- Local inference builds on [llama.cpp and ggml](https://github.com/ggml-org/llama.cpp). Eclipse's model catalogue uses Qwen and IBM Granite models, with GGUF releases from Unsloth and IBM Granite. [Evaluation tooling](evaluations/README.md) also uses Ollama and records the other evaluated models and their provenance.
- Development has been assisted by Claude Code, Kilo Code, and ChatGPT. These tools are not project owners or maintainers.

Acknowledgement does not imply endorsement. Third-party licenses, copyright notices and redistribution obligations remain separate from this section.

## License
The existing [MIT license](LICENSE) is unchanged.
