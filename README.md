# Project Eclipse

Project Eclipse is an experimental focus-management project. Its implemented application is a local Chrome Manifest V3 extension with voluntary website blocking, independent opt-in metadata capture, and a native current-tab side panel. Desktop integration, AI classification, and remote processing are not implemented.

## Current Application

The only active source is **`apps/chrome-extension/`**. The application and private development package are version **`0.4.1`**. This is the side-panel compatibility patch baseline; it does not imply publication or a release tag.

- Redirect matching main-frame navigations for YouTube, Instagram, X, TikTok, and Facebook using DNR.
- Keep independent, persistent blocking and extraction switches in the popup.
- Capture only sanitized URL, title, publisher description, eligible headings, recognized submitted search/provider, and capture time after consent.
- Show only verified current active-tab metadata in each side panel's own Chrome window.
- Keep snapshots in private session storage; no excerpts, body sampling, external transmission, or permanent browsing history.

## Repository Organization

```text
apps/chrome-extension/    Canonical browser application
docs/architecture/       Overall and browser architecture
docs/requirements.md     Approved requirements and verification status
docs/roadmap.md          Implemented objectives and future candidates
tests/unit/              Isolated components and architecture checks
tests/integration/       Worker, storage, navigation, producer workflows
tests/manual/            Chrome procedures and regression migration ledgers
tests/fixtures/          Synthetic pages and supporting resources
tests/fixture-server.mjs  Loopback-only manual fixture server
```

## Official Documentation

- [Architecture overview](docs/architecture/overview.md)
- [Chrome extension architecture](docs/architecture/chrome-extension.md)
- [Requirements](docs/requirements.md)
- [Roadmap and version conventions](docs/roadmap.md)
- [Repository governance](AGENTS.md)

## Setup And Chrome Loading

Use Chrome **116+** and Node.js **22.7+**; development checks have been executed with Node `26.13.0` and npm `11.20.0`. There are no runtime/development dependencies and no build or install step is required.

1. Review the official documentation and `AGENTS.md` before changing the application.
2. Open `chrome://extensions` and enable Developer mode.
3. Choose Load unpacked and select **`apps/chrome-extension/`**.
4. Review Chrome's site-access warning. Both controls start OFF on a fresh install, subject to documented legacy blocking-rule migration.
5. Open Chrome's Extensions menu, optionally pin Project Eclipse Prototype, and open its popup.
6. Wait for confirmed state, then use Website blocking. Controls are disabled while loading/updating; success is not optimistic.
7. Read the Page extraction disclosure before opting in. Reload existing synthetic test tabs or navigate to a new page; no automatic injection/reload is performed.
8. Click Open Side Panel. The button pre-resolves its own window ID; opening runs directly from the click and never enables extraction. Toolbar clicks still open the popup.

After later source edits, use Reload on the same extension card. Disable older test copies so their DNR rules cannot interfere.

**Relocation warning:** The former unpacked source path was consolidated. Chrome may assign a different extension ID when loading a different directory. Permissions, settings and session state are associated with extension identity and do not automatically transfer. This task does not copy browser state, add an identity key, or migrate an old profile. Review the new installation's permissions and consent rather than assuming prior preferences survived.

## Side Panel And Recovery

Each panel remains bound to its own window, never the last-focused window. Refresh reads existing verified metadata only; it does not enable extraction or force capture. Missing consent, snapshot, site access, or verifiable identity produces an honest empty/disabled/unavailable state. Navigation and opt-out immediately remove old fields and capture time. Metadata is inert text, not automatic links or HTML.

On first opening, the panel makes one local query navigation to identify its own document instance before requesting metadata. Chrome can omit a non-tab sender's document ID and report its context window as `-1`; the worker therefore verifies the unique native panel URL binding instead of requiring those optional associations. See the [read boundary](docs/architecture/chrome-extension.md#native-panel-read-boundary) for the trusted-code boundary. After updating, reload the extension and close/reopen the panel so its script and document binding are refreshed.

Popup errors distinguish confirmed from unknown state and provide bounded Retry behavior. The worker reconciles preferences and rules; browser APIs are not one atomic transaction, so recovery is best effort. See the architecture for migration, opt-out cancellation, restart verification and cleanup contracts.

## Testing

Run from the repository root:

```sh
npm test
npm run test:unit
npm run test:integration
npm run test:architecture
npm run test:server
```

The server is manual-only, binds loopback on port 8765, and is stopped with Ctrl+C. Use synthetic pages such as `http://127.0.0.1:8765/p4/robotics`; it makes no external requests. The retained `/p4/` fixture prefix is a test route, not a release or development-stage convention.

- [Blocking verification](tests/manual/blocking.md)
- [Metadata and privacy verification](tests/manual/metadata.md)
- [Two-window side-panel verification](tests/manual/sidepanel.md)
- [Extraction test migration ledger](tests/manual/extraction-test-migration.md)
- [Blocking/viewer test migration ledger](tests/manual/blocking-viewer-test-migration.md)
- [Reorganization validation and source preservation](tests/manual/repository-validation.md)

Every active automated suite targets canonical source. Unit, VM, mocked API, syntax, and fixture smoke checks do not establish native Chrome acceptance. Browser results must be reported separately. Never use real email, banking, private searches, or real snapshots in fixtures, logs, or AI prompts.

## Privacy And Limits

- Approved content-script matches cover all accessible HTTP(S) sites, including ordinary sensitive sites. Consent precedes inspection/query parsing; filtering cannot recognize every secret in metadata.
- Only two Boolean settings are durable. Latest per-tab snapshots and identity/recovery bookkeeping are private session data; nothing is sent externally.
- Permissions remain `declarativeNetRequestWithHostAccess`, `storage`, `webNavigation`, and `sidePanel`. DNR host permissions remain limited to the five domains/subdomains. No broad `tabs`, `activeTab`, history, scripting, cookies or unlimited-storage permission is used.
- Blocking is voluntary, not system-level enforcement. Already-open pages are not closed; OFF does not restore an original URL from the block page. Site access, browser restrictions, other extensions and website service workers can affect behavior.
- Metadata filtering is heuristic; same-URL late-loading changes and publisher usefulness are not guaranteed. The preserved block page still has an obsolete developer-control note; use the popup, not that retired console control.

## Version Management And History

Use descriptive task names and SemVer `MAJOR.MINOR.PATCH`, beginning with zero before a stable release. Application `0.4.1`, Chrome's `manifest_version: 3`, minimum Chrome `116`, and historical component revisions are distinct concepts. Future versions, priorities, tags and releases need explicit approval; no release is inferred from an old development-stage number.

Historical source, tests and specifications remain recoverable in Git. Recovery commit `73f44f0621bf35b3e0fe0ed499b2e6f9f844652f` contains both pre-consolidation implementations. No duplicate source tree or parallel authoritative specification is retained. Managed worktrees remain isolated local development artifacts, not application source.

## License

The existing [MIT license](LICENSE) is unchanged.
