<!-- The instructions of the repository owner for Phase III, word for word. Not to be edited. -->

Project Eclipse — PHASE III: Application Overhaul and Beta Release Preparation
1. Objective and authorization
Execute and complete Phase III of Project Eclipse.
Phase III involves a comprehensive UI redesign, substantial frontend and backend modifications, expanded browser support, settings improvements, and preparation for a beta release on Windows 11 and macOS.
You are authorized to autonomously plan, implement, test, debug, and document the entirety of Phase III.
Do not stop after creating an implementation plan. Do not request my approval between ordinary development stages. Make reasonable engineering decisions independently and document them.
Continue development across multiple usage-limit windows until Phase III is complete.
2. Autonomous resumption and scheduled check-in
Phase III is a substantial development assignment that may require more than one Claude Code five-hour usage window.
Before commencing substantial development, establish a mechanism that allows you to resume work automatically after your usage allowance resets.
2.1 Automatic continuation

* Verify whether the current Claude Code environment supports automatic continuation after usage limits reset.
* Enable or use the native automatic continuation feature where available and permitted.
* Maintain the existing development session whenever practical.
* If you exhaust your available usage allowance, wait until the normal allowance resets and then resume development.

Do not attempt to circumvent usage limits, activate paid extra usage, purchase additional credits, switch accounts, or use alternative paid services without my authorization.
2.2 Scheduled check-in
Create a scheduled check-in named Eclipse Phase III — Resume Development using the scheduling functionality officially supported by the current Claude Code environment.
The scheduled check-in must:

1. Determine whether Phase III remains incomplete.
2. Determine whether another Phase III development session is already actively running.
3. Check whether development can resume under the currently available usage allowance.
4. Resume work if Phase III is incomplete, no other development session is active, and usage allowance is available.
5. Defer further work if the usage allowance remains exhausted.
6. Avoid creating duplicate development sessions or conflicting modifications.

Where the usage-reset time is available, schedule the next check-in approximately ten minutes after that reset.
If the reset time cannot be determined, use an hourly recurring check-in as a fallback, subject to the scheduling and usage restrictions of the environment.
Prefer a scheduling mechanism that can access the same repository, worktree, reference materials, and development state.
For a local development environment, use an appropriate local or desktop scheduled task. For a cloud environment, use a supported cloud scheduling mechanism only if it has reliable access to all required development resources and the correct branch.
Do not rely exclusively on a temporary session-based polling mechanism if a more durable scheduling mechanism is available.
If creating the scheduled task requires a manual user action that cannot be performed autonomously, clearly report the required action, provide instructions for enabling it, and proceed with development using the available recovery mechanisms.
Do not merely claim that a scheduled task has been created. Verify its existence and report its configuration.
2.3 Persistent development checkpoint
Create and continuously maintain the following progress record:
`.CLAUDE/Phase III Resources/Phase III Progress.md`
This document must contain:

* Overall Phase III completion status.
* Current development branch.
* Latest relevant commit.
* Current implementation stage.
* Completed requirements.
* In-progress requirements.
* Remaining requirements.
* Recently modified files.
* Completed tests and actual results.
* Outstanding failures.
* Unresolved technical issues.
* Decisions and assumptions.
* The exact next development action.
* Current scheduling and resumption status.

Update this record:

* After each significant implementation milestone.
* After completing each implementation stage.
* After meaningful testing and debugging sessions.
* Before context compaction where practical.
* Before voluntarily ending or pausing a session.
* When approaching a usage limit, if detectable.

Do not rely exclusively on conversational memory.
Make meaningful Git commits throughout development so that completed work can be recovered if the session terminates unexpectedly.
2.4 Resumption procedure
Whenever development resumes through automatic continuation, a scheduled check-in, or a new session:

1. Read `AGENTS.md`.
2. Read the original Phase III instructions and reference materials.
3. Read `Phase III Progress.md`.
4. Inspect the current Git branch, status, and recent commits.
5. Verify the actual development state against the progress record.
6. Identify the next unfinished requirement or implementation stage.
7. Resume from that point.

Do not restart Phase III from the beginning.
Do not recreate the `phase-iii` branch if it already exists.
Do not repeat completed work unnecessarily, overwrite existing modifications, or create conflicting implementations.
If unexpected uncommitted changes exist, inspect and preserve them before proceeding.
2.5 Completion and scheduling termination
Continue scheduled resumption until:

* Phase III is complete and the final deliverables have been prepared; or
* All remaining work is blocked by external prerequisites requiring my intervention.

Once either condition is reached:

* Update the progress record.
* Produce a final completion or blocker report.
* Disable or remove the scheduled check-in.

Do not leave an unnecessary recurring development task active after completion.
3. Required reference materials
All Phase III reference materials are located in the following directory, relative to the repository root:
`.CLAUDE/Phase III Resources/`
Read every document and visually inspect every image in the following directory structure:

```
.CLAUDE/
└── Phase III Resources/
    ├── STAGE III Outline.pdf
    ├── Issues & Improvements.pdf
    ├── UI Notes.pdf
    ├── Setting Notes.pdf
    └── UI Resources/
        ├── Eclipse Logos/
        │   ├── Eclipse App Logo.png
        │   └── Eclipse Full Logo.png
        └── Sketches/
            ├── Chatbar Components Sketch.PNG
            ├── Chatbar Sketch.PNG
            ├── Desktop Sketch.PNG
            └── Settings Window Sketch.PNG
```

The documents define the functional and behavioral requirements. The sketches define the intended visual design, component placement, proportions, and user experience.
Treat these documents and sketches as the authoritative specification for new Phase III product requirements.
Before implementation, also read:

* `AGENTS.md`.
* Relevant maintained repository documentation.
* Existing requirements and architecture documentation.
* Phase II implementation and evaluation records.
* macOS implementation records.
* Existing testing and release documentation.

Verify the actual architecture of Eclipse rather than assuming that historical descriptions of its architecture remain accurate.
Do not modify or delete the supplied Phase III reference materials.
4. Git and branch management
Before modifying production code:

1. Inspect the repository, Git status, branch history, and recent commits.
2. Identify the latest accepted Phase II implementation and completed macOS implementation.
3. Verify that the appropriate Windows and macOS implementations are included in the intended development baseline.
4. Create a completely new branch named `phase-iii`.
5. Conduct all Phase III development on this branch.

If the completed macOS implementation remains on a separate branch, integrate the necessary changes into `phase-iii` without modifying `main` or overwriting unrelated work.
Preserve existing user modifications and make logically separated commits throughout implementation.
Do not:

* Develop directly on `main`.
* Delete existing branches.
* Force-push.
* Rewrite shared Git history.
* Discard unrelated uncommitted changes.
* Automatically merge `phase-iii` into `main`.
* Publish a beta or production release without subsequent authorization.

5. Initial audit and implementation planning
Conduct a comprehensive repository audit before modifying production code.
Create a Phase III implementation plan containing:

* Every requirement extracted from the supplied documents and sketches.
* Current implementation status.
* Required modifications.
* Affected frontend and backend components.
* Platform-specific requirements.
* Architectural dependencies.
* Implementation stages.
* Acceptance criteria.
* Technical feasibility concerns.
* Potential regressions.
* Assumptions and decisions.

Create a requirements traceability matrix. Preserve existing requirement identifiers where appropriate and assign identifiers to new requirements.
If the supplied documents contain minor ambiguities, resolve them using reasonable engineering judgment.
If requirements conflict, prioritize the newer Phase III product specifications while preserving legitimate repository governance, user consent, privacy, and security safeguards. Document the resolution.
Once the implementation plan is established, proceed directly with implementation without waiting for approval.
6. General development requirements
Preserve Eclipse's existing architecture wherever practical.
Do not migrate frameworks, completely reorganize the repository, or rewrite functioning systems unless demonstrably necessary.
Prioritize:

* Reliability and maintainability.
* Cross-platform compatibility.
* Low computational and memory overhead.
* User privacy.
* Modular architecture.
* Clear frontend-backend boundaries.
* Reusable shared logic.
* Comprehensive automated testing.

Every implemented UI control must be connected to functional backend behavior.
Do not introduce decorative placeholder controls, simulated functionality presented as real, unnecessary dependencies, or duplicated implementations.
Preserve the accomplishments of Phase I, Phase II, and the completed macOS implementation.
7. Stage 1 — Product identity and design foundations
Change the user-facing application name to Eclipse.
Use the supplied graphical assets:

* `.CLAUDE/Phase III Resources/UI Resources/Eclipse Logos/Eclipse App Logo.png`
* `.CLAUDE/Phase III Resources/UI Resources/Eclipse Logos/Eclipse Full Logo.png`

Generate any necessary platform-compatible icon formats from these assets.
Preserve the original graphical identity. Do not unnecessarily redesign the supplied logos.
Update relevant application branding, installer branding, window titles, tray or menu bar icons, and other user-facing references.
Preserve existing internal identifiers and storage locations where changing them would unnecessarily break upgrades, native messaging, settings, or downloaded models.
Implement a consistent shared design system:

* White and gray light mode.
* Black and gray dark mode.
* Rounded corners where appropriate.
* Consistent typography and spacing.
* Consistent hover, focus, disabled, loading, and error states.
* Light, Dark, and Match Device appearance options.

Use the supplied sketches as the primary visual reference.
Ensure appropriate display scaling, readable text, keyboard navigation, and accessibility.
8. Stage 2 — Settings and backend modifications
Implement all settings described in `Setting Notes.pdf`.
The settings window must contain:

1. General
2. Focus Sessions
3. Blocklist
4. Blocking
5. Connection
6. Local AI
7. Advanced

Implement every specified setting, default value, input constraint, dependency, display condition, and restriction.
Settings migration

* Preserve existing compatible user preferences.
* Preserve schedules, task history, saved decisions, and downloaded models.
* Implement safe migration to the new settings schema.
* Apply specified defaults to newly introduced settings.
* Implement reset functionality with appropriate scope.
* Do not unnecessarily erase existing user data.

General
Implement all specified appearance, startup, notification, chatbar, session indicator, page-checking, timer, update, and privacy options.
Essential error, enforcement, and recovery information must remain visible or accessible even when nonessential notifications are disabled.
Focus Sessions
Implement the specified scheduled and manual focus-session behavior.
Handle overlapping schedules, task expiration, device sleep and wake, system restarts, and schedule transitions appropriately.
Blocklist
Support websites, domains, URLs, installed applications, and executable files according to the specifications.
Implement always-blocked and focus-session-only entries.
Enforce restrictions preventing users from weakening specified blocklist rules during active focus sessions.
Blocking
Implement:

* Configurable evaluation timeout.
* Strict Block.
* Saved decisions and deletion controls.
* Saved tasks and deletion controls.
* Optional AI evaluation outside focus sessions.

AI evaluation outside focus sessions must remain disabled by default.
When the user enables it, require task declaration, permit both productive and recreational tasks, and apply the specified task-relevance enforcement.
Strict Block must block websites and applications classified as Uncertain.
Distinguish actual Uncertain classifications from inference failures and evaluation timeouts.
Local AI and Advanced
Implement all specified model selection, model metadata, download, runtime selection, advanced configuration, validation, startup, reload, and unloading settings.
Display only verified benchmark accuracy figures.
Determine the minimum supported context size through testing actual Eclipse inference inputs.
Preserve existing compatible models and inference configurations.
Enforce active-session settings restrictions in both the frontend and backend, rather than merely disabling frontend controls.
9. Stage 3 — Browser compatibility and connection management
Implement all browser-related Urgent Improvements described in `Issues & Improvements.pdf`.
Target the following browsers wherever they are available on the supported operating systems:

* Google Chrome.
* Microsoft Edge.
* Safari.
* Mozilla Firefox.
* Brave.
* Opera.
* Vivaldi.

Remove Internet Explorer from the supported-browser interface.
Shared architecture
Use a shared extension core with thin browser-specific adapters wherever practical.
Avoid maintaining seven unnecessarily duplicated extension implementations.
Preserve and verify:

* Desktop-native communication.
* Foreground tab detection.
* Tab switching.
* Webpage navigation.
* Single-page application changes.
* Private-browsing handling.
* Connection monitoring.
* Website enforcement.

Use browser-specific manifests, packaging, native communication mechanisms, and integration methods where necessary.
Installation and permissions
Automatically detect installed browsers.
Automate extension installation and registration to the extent officially supported by each browser and operating system.
Where manual installation or permission approval is required:

* Provide clear setup guidance.
* Provide installation or reinstallation controls.
* Guide the user to the appropriate permission settings.
* Verify that the extension is connected and has the required permissions.

Never bypass browser or operating-system security, consent, signing, or installation mechanisms.
Do not silently grant private-browsing access or modify managed enterprise policies to force installation.
Connection management
Implement the following states:

* Connected.
* Installed but disconnected.
* Not installed.
* Incomplete.
* Not supported.

Display Incomplete when required private-browsing access is unavailable.
Implement the specified:

* Two-minute reconnection grace period.
* Ten-minute installation or permission recovery windows.
* Maximum of three temporary recovery attempts.
* Twenty-four-hour reset period.

Implement browser-access restrictions both during and outside focus sessions as required by the specifications while the user's relevant Eclipse protection is active.
Provide clear disclosure of this behavior and preserve legitimate setup, recovery, accessibility, and uninstall mechanisms. Do not create unrecoverable browser or system lockouts.
Document and test the complete connection state machine.
If browser-store publication, developer accounts, extension signing, or unavailable external credentials prevent full deployment, complete and test everything possible without those prerequisites.
Do not stop the entire Phase III implementation because one browser requires an external prerequisite.
Do not describe a browser as fully supported unless its functionality has actually been verified.
10. Stage 4 — Complete UI redesign
Implement the redesigned UI described in `UI Notes.pdf`.
Visually inspect and follow all four sketches:

* `Chatbar Components Sketch.PNG`
* `Chatbar Sketch.PNG`
* `Desktop Sketch.PNG`
* `Settings Window Sketch.PNG`

Follow the intended component arrangement, visual hierarchy, and interaction behavior.
Chevron
Implement the bottom-center chevron above the Windows taskbar or macOS Dock.
Clicking the chevron must open the chatbar.
Implement the correct interaction between the chevron and the Always Show Chatbar setting.
Chatbar
Implement every specified component:

* Settings gear icon.
* Task/Dispute selector.
* Automatic switching to Dispute mode when something is blocked.
* Display of the currently disputed webpage URL or relevant blocked application.
* Task and dispute input.
* Task autocomplete.
* Editable duration selector.
* Conditional hiding of the duration selector.
* Collapse chevron.
* Send button.
* Cancellation control during processing.
* Loading indicator.
* Green, yellow, and red status indicators.
* Detailed AI and browser connection status.
* Acceptance, rejection, and error messages.
* Specified message durations and dismissal conditions.

Cancellation must cancel the relevant pending operation where possible and prevent stale results from incorrectly modifying application state.
Loading, success, and error indicators must reflect actual backend state.
Mandatory task declaration
When a user enters an active scheduled focus session without an accepted task:

* Automatically open the chatbar.
* Apply the specified desktop blur effect where supported.
* Require declaration and acceptance of an appropriate task.

When a task ends while a scheduled focus session remains active:

* Automatically open the chatbar.
* Provide the specified thirty-second period to begin entering a new task.
* Restore the blur if the user does not begin entering a task within that period.

Resolve unspecified subsequent inactivity behavior reasonably and document the chosen interpretation.
Do not apply the blur merely because the chatbar is opened outside a focus session or during an ordinary dispute.
The blur must not replace actual website and application enforcement.
Preserve access to essential system functions, accessibility tools, emergency controls, and legitimate recovery mechanisms.
Windows active session indicator
Implement:

* Current task name.
* Remaining time.
* Short task alias when necessary.
* Expand and collapse functionality.
* Fixed-width timer digits.
* Red timer text below ten seconds.
* Repositioning.
* Appropriate full-screen application behavior.
* Interaction with the screening box.
* Automatic removal when the relevant session ends.

Windows screening box
Implement the specified screening and error messages for both website and desktop application evaluation.
Ensure screening messages accurately correspond to actual backend inference activity.
macOS interface
Implement the corresponding platform-specific behavior described in the UI notes:

* Menu bar timer.
* Task information.
* Evaluation status.
* Error and connection messages.
* Dock-compatible chevron and chatbar behavior.

Share frontend logic across the two platforms where practical.
Settings window
Follow `Settings Window Sketch.PNG`.
Organize the seven settings categories into the specified left-side navigation and main content area.
Ensure selected categories, disabled settings, expandable details, and interactive controls display consistently.
11. Stage 5 — Secure application update mechanism
Implement automatic and manual update checking according to the supplied documents.
The update system must:

* Automatically check for updates by default.
* Allow manual update checks.
* Inform users about available updates.
* Allow users to decide whether to download and install updates.
* Never interrupt an active focus session to install an update.
* Preserve compatible settings, schedules, history, decisions, and downloaded models.
* Allow application and AI model updates to occur independently.
* Preserve offline operation.
* Verify authenticity and integrity.
* Reject incompatible or unverifiable updates.
* Avoid unnecessary personal information collection.

Support appropriate Windows and macOS installation mechanisms and runtime configurations.
If signing credentials or production update infrastructure are unavailable:

* Implement configurable update infrastructure.
* Implement proper signature and integrity verification.
* Test using a controlled environment.
* Document the remaining production setup requirements.

Never invent production endpoints, signing credentials, or published releases.
Never disable update verification to make a test pass.
12. Privacy and security
Preserve Eclipse's fundamental privacy guarantees:

* AI inference occurs locally.
* Browsing activity, application usage, tasks, and AI evaluation results are not transmitted outside the device.
* Private-browsing metadata and decisions are never persistently stored.
* Private-browsing activity is not written to persistent caches, logs, diagnostics, history, or crash reports.
* Existing protections for sensitive banking, health, mail, and authentication websites remain effective.
* Hidden or background webpage evaluation is not inadvertently reintroduced.
* Assessment is canceled when the relevant foreground context becomes invalid.

Implement removal of obsolete application and privacy preferences as required by the updated documents.
Distinguish between removing an Eclipse preference that weakens an enabled protection mode and obtaining the user's required browser and operating-system permissions.
Do not bypass informed consent.
Do not interpret always-on monitoring requirements as authorization to continuously collect unnecessary webpage content outside relevant evaluation contexts.
Use minimal information for connection monitoring.
Ensure the privacy statement accurately reflects the actual implemented behavior.
13. Hardware and performance
The revised minimum hardware target is:

* 16GB of system RAM or unified memory.
* Integrated GPU capability.
* Windows 11 or macOS.

Support this target to the maximum extent feasible.
Support for 8GB devices is not a Phase III acceptance requirement.
Preserve existing:

* GPU acceleration.
* CPU operation.
* Automatic runtime selection.
* Model compatibility.
* Memory-management improvements.
* Memory-safety checks.

Measure and investigate regressions involving:

* Idle memory usage.
* Model startup memory.
* Active inference memory.
* UI overhead.
* Background CPU utilization.
* Browser monitoring overhead.
* Model loading and unloading.

On unified-memory devices, do not incorrectly treat GPU memory and system memory as independent additive resources.
Do not begin a model-distillation, model-retraining, or NPU-specific optimization project.
Do not claim that a hardware configuration has passed testing unless it has actually been tested.
14. Scope exclusions
Implement all Phase III requirements and Urgent Improvements.
Do not implement postponed improvements unless strictly necessary for an approved Phase III requirement.
In particular, exclude:

* Bundling AI model downloads into the application installer.
* Model distillation.
* Major model retraining.
* NPU-specific optimization.
* Prioritizing 8GB hardware compatibility.
* Mobile or ChromeOS application development.
* Unrelated framework migrations or architectural rewrites.

Treat items categorized as Resolved in `Issues & Improvements.pdf` primarily as regression-test requirements.
Do not unnecessarily reimplement functioning systems.
Where a resolved item conflicts with a new Phase III requirement, apply the updated requirement.
15. Testing and verification
Test continuously throughout development.
Run existing automated tests and add comprehensive tests for newly introduced functionality.
At minimum, verify:
UI and settings

* All settings function and persist.
* Default values and validation rules are correct.
* Active-session modification restrictions work.
* Light, dark, and system appearance modes work.
* Chevron and chatbar interactions work.
* Task autocomplete works.
* Task and dispute cancellation works.
* Timers and indicators reflect actual backend state.
* The UI follows the supplied sketches.
* Different display resolutions and scaling settings are handled appropriately.

Capture screenshots of the implemented interfaces and compare them with the corresponding sketches. Correct significant unintended visual differences.
Focus sessions and enforcement

* Scheduled and manual sessions.
* Mandatory task declaration.
* Task expiration and redeclaration.
* Website blocking.
* Application blocking.
* Blocklist enforcement.
* Strict Block.
* Optional AI evaluation outside focus sessions.
* Evaluation timeouts.
* Disputes.
* Restart, wake, and reconnection behavior.

Browser integration

* Installed-browser detection.
* Extension communication.
* Connection state transitions.
* Private-browsing permission detection.
* Recovery windows and limits.
* Tab switching.
* Single-page application navigation.
* Enforcement and restoration.

AI, privacy, and performance

* Local inference.
* CPU and GPU operation.
* Model startup and shutdown.
* Memory management.
* Existing classification accuracy.
* Private-browsing data non-persistence.
* Prevention of unintended external activity-data transmission.
* Sensitive-site protection.

Rerun the existing classification benchmark suites using the appropriate baseline configurations.
Investigate material accuracy, latency, or memory regressions.
Do not change expected benchmark answers to artificially improve results.
Updates

* Automatic and manual checks.
* Update availability detection.
* Offline behavior.
* Integrity and authenticity verification.
* Rejection of invalid updates.
* Active-session installation restrictions.
* Preservation of compatible user data.

Perform real builds and application smoke tests.
Test both Windows and macOS wherever the development environment permits.
Clearly distinguish between automated tests, static checks, simulated tests, build verification, and genuine native runtime testing.
Never fabricate successful test results.
16. Documentation
Update all relevant maintained documentation to reflect the actual Phase III implementation.
Include:

* Updated requirements.
* Architecture documentation.
* Browser compatibility matrix.
* Settings reference.
* Privacy and data-handling documentation.
* Installation and setup instructions.
* Update distribution documentation.
* Implementation records.
* Test and benchmark results.
* Known limitations.
* Beta release prerequisites.

Preserve historical records and distinguish historical findings from current implementation status.
Update `AGENTS.md` only where genuinely necessary to maintain consistency with new Phase III requirements.
Do not weaken existing repository governance or safeguards.
Maintain the Phase III progress record throughout development in accordance with the autonomous-resumption requirements.
17. Final deliverables
Upon completion, provide:

1. The completed `phase-iii` branch and latest commit reference.
2. A comprehensive summary of implemented changes.
3. The requirements traceability matrix.
4. Actual test and benchmark results.
5. Screenshots of the redesigned UI.
6. Windows and macOS installers or build artifacts where available.
7. Browser extension packages where available.
8. Exact paths or accessible links to the generated artifacts.
9. Manual acceptance-testing instructions.
10. A list of unresolved limitations and external release prerequisites.
11. A clear determination of whether Phase III is ready for independent review and eventual merging into `main`.
12. Confirmation that the scheduled development check-in has been disabled or removed following completion.

For each outstanding requirement, explicitly distinguish between:

* Implemented and verified.
* Implemented but not fully verified.
* Partially implemented.
* Blocked by an external prerequisite.
* Not implemented.

Do not represent incomplete or unverified functionality as complete.
18. Autonomous execution instructions
Proceed through the entire implementation autonomously.
Make reasonable decisions concerning ordinary engineering details, minor visual ambiguities, internal implementation methods, and reversible changes.
Do not repeatedly request approval or stop between stages.
If a requirement cannot be completed without unavailable credentials, external publication, destructive operations, or a significant security or privacy compromise, document the obstacle and continue with independent work.
Do not stop merely because the application compiles.
Do not abandon Phase III because the current five-hour usage allowance is exhausted. Resume when the normal usage allowance becomes available, using the established continuation and scheduled check-in mechanisms.
Complete the full Phase III scope to the maximum extent feasible, including implementation, testing, debugging, documentation, and packaging.
Begin now by establishing the autonomous resumption mechanism, inspecting the reference materials under `.CLAUDE/Phase III Resources/`, auditing the repository, creating the dedicated Phase III branch, and establishing the implementation plan. Then proceed directly through all implementation stages.
