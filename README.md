Project Eclipse aims to build a productivity App that allows users to productively use social media and browse the internet. It does so by using a local AI model that assesses whether the app or website open right now is related to the task on hand. The application is completely local, with no data shared outside of users' computers.

## Current Progress
Right now, the application is on version **`0.4.1`**, with the [Chrome extension](`apps/chrome-extension/`) created. The desktop application is yet to be completed.
The Chrome extension does:
- Put block overlays for predetermined websites such as YouTube, Instagram, X, TikTok, and Facebook using DNR.
- Capture URL, title, publisher, headings of loaded websites.
- Store snapshots in private session storage, does not store permanent browsing history.

## Repository Content
The repository contains all files for the chrome extension in `apps/chrome-extension`, documentation in `docs` and `design-journal`, relevant tests in `tests`, and repository governance rules in `AGENTS.md`.

## Setup
Coming soon.

## License
The existing [MIT license](LICENSE) is unchanged.
