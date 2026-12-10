# Project Eclipse: Repository Governance

Project Eclipse is a local-first productivity application under active development. Consult the official architecture and roadmap documentation for the current implementation status. Preserve the existing technology stack unless a change is explicitly approved. New frameworks, dependencies, AI models, desktop components, and other significant architectural additions require explicit user approval. Remote processing of browsing content is prohibited.

## Authoritative Documentation

Before significant work, read this file and the relevant official documents:

- [Architecture overview](docs/architecture/overview.md): system boundaries and implemented versus planned components.
- [Chrome extension architecture](docs/architecture/chrome-extension.md): actual components, messages, state, permissions, and limitations.
- [Requirements](docs/requirements.md): approved functional, privacy, security, and performance obligations.
- [Roadmap](docs/roadmap.md): descriptive development objectives and version conventions, not automatic implementation authorization.

Do not maintain parallel authoritative specifications. Report conflicts between requirements, source behavior, or current Chrome APIs; do not silently resolve them or broaden scope.

README.md is a concise, human-facing introduction to Project Eclipse. It summarizes the project's purpose, current implementation status, repository organization, setup, and license. Detailed technical specifications, implementation requirements, and development procedures belong in the official documentation and AGENTS.md.

Keep README.md concise, adhering to its current format. Do not expand it into a comprehensive technical specification or duplicate detailed information maintained elsewhere.

## One Canonical Implementation

- The only active Chrome extension implementation is `apps/chrome-extension/`.
- Extend or refactor existing components. Do not create nested copies, backup applications, phase directories, or version-specific source trees.
- Preserve previous implementations through Git history, not filesystem copies.
- Keep blocking, extraction, extension pages, popup, side panel, worker, and content script responsibilities separated.
- Do not create speculative directories for applications that are not implemented.

## Approval And Workflow

Before significant modifications: read the documentation, inspect the repository and relevant implementation, check Git status, identify affected files/tests, present a plan, and obtain explicit user approval. Do not silently deviate from the approved plan.

Explicit approval is required before major directories or entry points are created/moved/renamed, significant architecture or dependency changes, framework replacement, significant source deletion, public message/schema changes, or changes to established privacy/security guarantees. Destructive operations and unrelated work require explicit authorization. Tool-level permission controls always remain in effect; never change permission configuration to facilitate a task.

Protect unrelated user changes. Never create, modify, delete, move, or rename any files or directories within `design-journal/`, including the directory itself, without explicit, task-specific permission from the user. General repository maintenance or reorganization authorization does not override this restriction. Managed worktrees are isolated development environments, never canonical application sources. Inspect preservation status before proposing cleanup; do not alter or remove worktrees with unique, uncommitted, or unmerged work without explicit approval.

The design-journal/ directory contains the project owner's personal engineering documentation and historical decision-making process. It is distinct from official technical documentation. Its contents must not be treated as authoritative implementation requirements or automatically synchronized with docs/.

Never commit, merge, push, reset/rewrite history, publish, create release tags, delete branches/worktrees/stashes, or change repository settings without explicit user approval. Use noninteractive Git commands. Do not create source backup directories or stash user work as a workaround.

## Testing

- Every active automated test must target the canonical implementation.
- Put isolated tests in `tests/unit/`, component/API workflows in `tests/integration/`, manual procedures in `tests/manual/`, and synthetic resources in `tests/fixtures/`.
- Preserve active regression coverage. Never weaken, bypass, or delete requirements to obtain passing results; report implementation defects instead.
- Run applicable architecture and functional checks after significant changes. Use the dependency-free root npm scripts.
- Distinguish executed unit/mock/syntax checks from real Chrome acceptance. Report actual counts, failures, unexecuted checks, limitations, and required manual verification.
- Use synthetic data for fixtures and diagnostics. Never put real extracted browsing content into logs, tests, issue reports, or AI prompts.

## Privacy And Security

- Extraction remains explicitly opt-in and independent of blocking. Broad HTTP(S) script matches are approved on all accessible sites, including ordinary sensitive sites; do not replace them with a domain allowlist. Disclose this access and avoid unnecessary permissions.
- The current contract is metadata only: sanitized URL, title, publisher description, visible eligible headings, recognized submitted query/provider, and capture time. Do not restore body paragraphs, excerpts, word counts, or random sampling without separate approval.
- Never read passwords, form values, editables, hidden body text, cookies, authentication tokens, keystrokes, page storage, or network responses. The narrow approved exception is description attributes in designated head meta tags; it is not permission to inspect arbitrary hidden content.
- No browsing content may be transmitted externally or persisted as permanent history. Durable application data is limited to `blockingEnabled` and `extractionEnabled`; snapshots and navigation/recovery bookkeeping remain private session data.
- Require consent before DOM inspection/query parsing. Preserve worker-derived tab/document/frame identity, route/generation verification, opt-out cancellation, cleanup, recovery, and restart safety.
- Treat metadata as untrusted. Render with `textContent` and safe DOM creation, never HTML interpretation, remote assets, or automatic links.
- Preserve own-window/active-tab viewer isolation, permission checks, read-only refresh, and immediate stale-data removal. Do not force extraction by opening the panel.
- Chrome blocking is voluntary and bypassable. Explain API limitations; never claim unbypassable or system-level enforcement.

## Versions And Documentation Maintenance

Use descriptive task names and `MAJOR.MINOR.PATCH` application versions beginning with zero during initial development. Manifest schema `manifest_version`, Chrome minimum version, historical component revisions, and application versions are different concepts. Do not infer releases from historical phase names. Version changes, release tags, publication, and future target versions need approval.

Maintain accurate official architecture, approved requirements, and the implemented/planned distinction. Update affected documentation and links with source changes. Preserve useful historical rationale through Git and the consolidated architecture, not duplicate active specifications. Shared agent configuration must remain trackable; generated worktrees and local session state must not be committed.

## Definition Of Done

A task is complete only when approved requirements and architecture constraints are satisfied, no unauthorized duplicate implementation exists, applicable structural/functional tests have been executed, official documentation is accurate, unrelated work is preserved, known limitations and unresolved issues are disclosed, and a final change/validation summary is provided. Approval for one task never becomes standing permission for future work.
