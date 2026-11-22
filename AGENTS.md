# Project Eclipse — Instructions for Coding Agents

This repository is currently for the **first Chrome Manifest V3 extension prototype**, not the complete Eclipse product.

## Source of truth

- Before proposing or editing code, read `docs/architecture/chrome-extension-prototype.md`.
- Follow its scope, component responsibilities, permission limits, message contracts, milestones, and acceptance tests.
- If a requirement conflicts with current Chrome documentation, explain the conflict and propose the smallest correction; do not silently broaden the scope.

## Workflow

- Work on **one milestone at a time**. Do not start the next milestone until the developer approves.
- Before making changes, summarize the files to be added/modified and the expected permissions.
- Keep changes localized to the relevant files; do not overwrite existing files without explanation.
- Use vanilla JavaScript, HTML, and CSS for this prototype. No frameworks, remote services, AI models, or desktop code.
- After each milestone, report what changed, what was tested, how to test it manually in Chrome, and known limitations.
- Do not claim tests passed unless they were actually run.
- Never commit, push to GitHub, publish, or change repository settings without the developer's explicit approval.

## Security and privacy

- The developer explicitly approves extraction on **all accessible HTTP(S) websites** using `content_scripts.matches: ["http://*/*", "https://*/*"]`. Do not narrow this to a test-site allowlist. This is broad access, so disclose its privacy implications and avoid additional unnecessary permissions.
- Never exfiltrate or persist browsing content as a durable browsing history.
- Never read passwords, form values, editable fields, cookies, or authentication tokens. Ordinary sensitive HTTP(S) sites are not domain-excluded, but input/form fields and hidden text are excluded.
- Treat extracted page text as untrusted; render using `textContent`, not `innerHTML`.
- Persist only the blocking on/off state durably; keep the latest per-tab extracted content ephemeral or in session storage. Make service-worker restarts safe.
- Explain what Chrome's APIs can and cannot enforce. Do not claim unbypassable blocking.
