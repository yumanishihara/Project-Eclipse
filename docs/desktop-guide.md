# Desktop Guide

For the branch `phase-iii`: Windows 11 x64, and an early version for macOS on Apple Silicon. Browsers: Chrome 116 or newer, Edge, Brave, Opera, Vivaldi and Firefox 128 or newer. Acceptance on real computers is incomplete; this is a setup guide, not a compatibility certificate. See [browser evidence](architecture/desktop.md#browsers) and the [Phase III report](../tests/manual/phase-iii-report.md). Eclipse is unsigned prototype software; only proceed through a SmartScreen warning after verifying the installer source.

## Install

1. Run `Eclipse_0.4.1_x64-setup.exe`. It installs for the current user, needs no administrator rights, and replaces an earlier "Project Eclipse". Tasks, settings and models stay.
2. Start Eclipse. Its setup opens: it explains what Eclipse observes and blocks, and you agree or quit; before that, nothing is observed. Then it guides you through the browser, the permissions, the AI model and a short tutorial, and notices by itself what is done. You can skip steps, choose **Finish later**, and open it again under **Settings → General → Setup and tutorial**.
3. In the step **Browser**, choose yours and then **Begin**; the folder of the extension opens, and the browser can be used for 10 minutes. Later, the same is under **Settings → Connection**.
4. Add the extension:
   - **Chrome, Edge, Brave, Opera, Vivaldi**: open the page that Eclipse names, such as `chrome://extensions`, turn on **Developer mode**, choose **Load unpacked** and select that folder.
   - **Firefox**: open `about:debugging#/runtime/this-firefox`, choose **Load Temporary Add-on** and select `manifest.json` in that folder. Then choose the Eclipse icon and allow it on all websites. Firefox forgets it when it is closed, so repeat this after each start.
5. Allow private windows. This is part of the installation, and a browser without it counts as incomplete: **Allow in Incognito** (Edge: **Allow in InPrivate**) in the details of the extension, or **Run in Private Windows** in Firefox. Only you can do this.
6. Reload pages that were already open and check that the browser is shown as connected. If it refuses a blocking rule, the popup of the extension says so.
7. At the end, **Delete this file** removes the setup file that you downloaded. Eclipse names it and touches nothing else. On macOS this needs the disk image to be still open.

**Safari** is not supported. [Why](architecture/desktop.md#browsers)

**macOS**: there is no published download. [Build the application](#build-it-yourself), move it to **Applications** before the first start, and allow it under **System Settings → Privacy & Security**, because it is not signed by Apple. You can drag the extension folder from the Finder window to the page of the browser.

**Update**: run the new installer over the old version; tasks, settings and models stay. Builds with a source for updates also find them under **Settings → General**. When the new version starts, the extension in Chrome, Edge, Brave, Opera and Vivaldi reloads itself, as long as it was loaded from the folder that Eclipse opens and **Developer mode** is still on. Then reload open pages. Once, for an extension from before this was added, and always in Firefox, load the extension again yourself.

If you already loaded the extension from a repository folder, remove that copy first. Its settings start again.

## Choose a Model

Eclipse does not include a model. The setup proposes one for your computer, downloads it if you want, and starts it once to see that it works. All choices are under **Settings → Local AI**:

- **Download a model** lists seven models with evaluation results. Eclipse estimates which fit on your GPU, shared with the CPU, or on the CPU; this is not measured compatibility. Qwen3.5-4B Q4_K_M is recommended (about 2.7 GB for the offered GGUF). Qwen3.5-2B (1.3 GB) and Qwen3.5-0.8B (0.5 GB) need less memory, but let many unrelated pages through, the smallest one nearly all; Eclipse never chooses them by itself. The user-requested download contacts Hugging Face for public metadata and model bytes, can be stopped and continued, and is checked before use. There is no telemetry or remote assessment. Build/install dependencies, including WebView2 when absent, may require separate downloads.
- **Choose GGUF file** takes a chat model you already have. Check its publisher and license. Its quality is unknown to Eclipse.

As a rough guide, at the default context: Qwen3.5-4B needs about 3.6 GB of free RAM on the CPU, the 8B and 9B models about 6 GB, Qwen3.5-2B about 1.5 to 2.2 GB and Qwen3.5-0.8B about 0.8 to 1.3 GB, plus a reserve of 768 MB. On a Mac, the reserve is 256 MB and counts only while the memory pressure is yellow. When a dedicated GPU holds the whole model, the runtime admission threshold is 600 MB of free RAM while Eclipse runs. About 850 MB before starting Eclipse combines that threshold with one owner's roughly 250 MB application observation. These are configuration-dependent estimates and limited measurements, not guaranteed requirements for every model or driver; see [memory evidence](../tests/manual/phase-ii-validation.md#memory-with-a-dedicated-gpu).

Memory and performance depend on model, quantization, runtime/backend, context and other applications. Eclipse estimates system RAM and dedicated VRAM separately; integrated/unified/shared memory is not an additional VRAM budget, and the limit that Metal reports on a Mac is not free memory. No verified minimum memory or GPU-family guarantee is established here. CPU-only and GPU/split mechanisms exist but require native validation. Keep drivers compatible with the pinned runtime. Without a model, deterministic blocklists still work. **GPU only** never runs on the CPU alone; it shows an error instead.

## Use

A small arrow above the middle of the taskbar or Dock opens the **chatbar**.

1. Write what you want to get done, such as "Biology chapter 4 summary". While you type, Eclipse suggests your earlier tasks, also by words in the middle or with a small typing error.
2. Choose the minutes and send it. AI first checks whether the task is clear and productive. If it is rejected, describe it better or choose **Use this task anyway**. Without AI the session starts at once.
3. Task and remaining time appear at the bottom right of the screen, above the notice of a check if there is one, on macOS in the menu bar. You can move the box. **Finish task** and **End session** are behind the status light of the chatbar, and in the menu of the tray icon.
4. A page that does not fit is covered, a program is minimized. Explain with **Dispute** in the chatbar why you need it. This is not possible for pages in private windows, because Eclipse does not list them. The blocklist and used-up limits accept no explanation.

**Schedules** (**Settings → Focus Sessions**) start sessions at fixed times. If no task is declared then, Eclipse covers the screen except the taskbar and the chatbar and asks for one. **Skip this session** is always possible. After you finished a task in such a session, you have 30 seconds for the next one.

If you already know what you will do, turn on **Assign a specific task** in the schedule and describe it. The session then begins with this task and without a question, and AI does not check whether it is productive. Until the session begins, you can change or remove it with **Edit**. During the session, the chatbar shows it, and it cannot be changed or finished early. You can still explain something blocked with **Dispute**, and end the session.

**During a focus session** some settings are locked: removing entries of the blocklist, the running schedule, the model and the advanced settings. You can end the session at any time.

**Blocklist**: each website or application is blocked either always or only during focus sessions. **Daily limits** are on the same page: minutes per day for a website or a program, without AI. If Eclipse cannot see whether the target is in use, the limit says so.

**Applications**: Eclipse sees which program is in front, and during a session its window title. It minimizes programs that do not fit and never closes them. With **Show a small notice** under **General → While a page/app is checked**, a small label such as "Evaluating Steam…" shows when something is checked. Chats, assistants and notes can only be judged by their title. Email programs and password managers are never judged; add them to the blocklist if they distract you. On macOS, titles also need the Accessibility permission of the system; without it, Eclipse hides the whole application. Applications are judged less accurately than websites, because there is less to go by.

**Browsers without the extension** are minimized, also outside of sessions: 20 seconds after you begin to use one without a working extension, or after 2 minutes if the extension worked before. **Open for 10 minutes** under **Connection** gives time to install or repair it, three times; after that it is available again 24 hours later. As soon as the extension works, the browser stays open. Quitting Eclipse ends this too.

**Without a focus session** nothing is checked by AI. If you turn on **Keep AI evaluation active outside focus sessions** under **Blocking**, you always declare what you do, also something recreational, and what does not belong to it is blocked.

Closing the settings keeps Eclipse running. **Quit Eclipse** in the menu of the tray icon ends every restriction and the AI runtime. During a focus session, it is not available: end or skip the session first. Task Manager, Force Quit, signing out and shutting down always work. If you used the blocking switch of an earlier version, the extension popup still shows it and offers **Move to Eclipse**. After a redirect to the block page, enter the address again.

Use synthetic pages for tests, and never send real page content to external AI services.

Your earlier tasks stay under **Settings → Blocking → Saved tasks** until you delete them. After Eclipse accepted an explanation, **Keep for this task** allows that page whenever you work on the same task. Pages from private windows cannot be kept.

## Build It Yourself

Install [Rust](https://rustup.rs) 1.90 or newer, the Visual Studio C++ build tools/Windows SDK, and the WebView2 runtime required by Tauri. Use Node.js 24 as configured in CI; the locked desktop Vite dependency requires at least Node 22.12 within the 22.x line. The tests at the root need Node 22.18 or newer, which reads the TypeScript of the interface directly. In Windows PowerShell, if the npm PowerShell shim is disabled by execution policy, use the installed `npm.cmd` entry point without changing policy. Then, in `apps/desktop`:

```powershell
npm ci
```

```powershell
npm run bundle
```

For the optional CUDA backend, run `scripts/build-cuda.ps1` with PowerShell 7 first. It needs Visual Studio 2022, CMake, Git, Ninja, network access and substantial build disk/time; inspect the script and `runtime.json` for pinned toolchain/download details. Without this build, the bundle collector warns that CUDA is absent and includes the official Vulkan/CPU runtime. Actual device execution still needs verification.

On a Mac with Apple Silicon, install Rust, Node.js and the Xcode command line tools, and use `npm run bundle:mac` instead. The application is in `apps/desktop/build/release/bundle/macos`.

`npm run build:firefox` writes the extension for Firefox to `apps/desktop/build/firefox-extension`.

The installer is in `apps/desktop/build/release/bundle/nsis`. Default bundling downloads the pinned runtime archive named in `runtime.json`, verifies its SHA-256 and collects native-host, extension and runtime resources; it does not download a model. It also locates the redistributable Visual C++ runtime in Visual Studio. To use your own runtime folder, run `npm run prepare:bundle -- --runtime "<folder with llama-server.exe>"`, then `npm run tauri -- build --config src-tauri/tauri.bundle.conf.json`. The override bypasses the pinned archive download/check and needs independently verified provenance. Building/installing requires dependencies/network access and is outside this documentation-only audit. See [third-party redistribution caveats](../apps/desktop/THIRD-PARTY.md).

For development, `npm run dev` builds the host and launches Tauri/Vite. Load the canonical extension and verify/repair native registration; development startup alone does not prove a connection or supply a selected model/runtime.

## Tests

| Command | Where | Covers |
| --- | --- | --- |
| `npm test` | root | Dependency-free JS unit and top-level integration tests, including architecture/links; excludes Rust, Python and nested browser suites |
| `npm run test:architecture` | root | Canonical layout/configuration structural checks; uses temporary synthetic repository fixtures |
| `node --test tests/unit/documentation-links.test.mjs` | root | Existing local-link check; finite document list, does not validate heading fragments |
| `cargo test --locked -p eclipse-core -p eclipse-native-host --features eclipse-core/mock-provider` | `apps/desktop` | Rust engine/storage/protocol/IPC/inference-manager tests; real-runtime cases may skip without environment variables |
| `npm run ui:check` / `npm run ui:build` | `apps/desktop` | TypeScript checking / desktop frontend build, after `npm ci` |
| `npm run test:browser` | root | Chromium extension/host/headless-engine/UI workflows; requires Rust, separately installed Playwright/Chromium and built desktop UI |
| the same with `ECLIPSE_CHROMIUM=<program>` | root | The same in Edge or another Chromium browser |
| the same with `ECLIPSE_FIREFOX` and `ECLIPSE_GECKODRIVER`, or both programs on PATH | root | Also the tests in Firefox (Linux only); skipped without the required programs |
| `ECLIPSE_TEST_HUGGING_FACE=1 cargo test --locked -p eclipse-core --features mock-provider --test library` | `apps/desktop` | Also receives the first megabytes of each model from Hugging Face |
| `python evaluations/test_evaluate_models.py` | root | Evaluation-tool regression tests, not model accuracy or production inference |
| `python evaluations/test_measure_app_memory.py` | root | Simulated memory-measurement-tool regressions, not real desktop memory acceptance |
| `python evaluations/cpu-only/test_evaluate_cpu.py` | root | CPU evaluation-tool regressions; see its README for platform/dependency prerequisites |

To provision browser tests when explicitly authorized, use the CI-pinned Playwright version from the repository root:

```powershell
npm install --no-save --no-package-lock playwright@1.63.0
npx playwright install chromium
```

Build the UI with `npm ci` then `npm run ui:build` in `apps/desktop`; return to the root for `npm run test:browser`. Linux CI additionally uses Playwright's `--with-deps` option for system prerequisites. No root manifest/lockfile change is required. Browser tests use a simulated classifier unless `ECLIPSE_LLAMA_SERVER` and `ECLIPSE_MODEL` name local real files; the optional model browser check currently assumes Qwen architecture. Rust real-runtime tests instead use `ECLIPSE_TEST_LLAMA_SERVER` and `ECLIPSE_TEST_MODEL`. Do not set either pair for a lightweight documentation check. The shipped application has no simulated classifier.

Rust unit tests remain inline and integration tests in `core/tests`; Python tests remain beside evaluation tools. Root `test:integration` excludes `tests/integration/browser/`. Browser workflows/headless engine tests do not prove Windows WebView2/tray or installed Chrome behavior. CI configures Windows CPU tests with a random synthetic model and CUDA-library loading, not real GPU inference/model accuracy. Record actual commands, counts/skips and environments; do not reuse historical suite totals as current results.

Then follow the [manual checklist](../tests/manual/desktop-acceptance.md).

## Troubleshooting

| Problem | Solution |
| --- | --- |
| A browser is not connected | Start Eclipse, then choose **Repair connections** under **Connection**. Check on the extension page of the browser that the ID is the one shown there. Restart the browser. In Firefox, load the extension again. |
| A browser is minimized | Its extension does not answer or is not allowed in private windows. **Connection** says which. Choose **Open for 10 minutes** and follow the steps there. |
| A download fails | Eclipse tries again several times and keeps what it received. Choose **Continue** later. If the website is blocked in your network, download the file elsewhere and use **Choose GGUF file**. |
| "No AI model" | Download one or select a GGUF file. If it was moved, select it again. |
| llama.cpp is missing | Install Eclipse again, or choose your own `llama-server.exe` under **Advanced**. |
| AI error | Read the message under **Settings → Local AI** and choose **Try again**. Update the GPU driver, or choose **CPU only**. |
| AI runs on the CPU although there is a GPU, or **GPU only** shows an error | The reason is shown under **Settings → Local AI**, with details in `ai.log` (**Settings → General → Open data folder**). Update the GPU driver, close programs that use much GPU memory, then choose **Try again**. "No GPU support" means that a CPU-only `llama-server` is in use: install Eclipse again, or choose **Restore bundled runtime** under **Advanced**. |
| AI paused to free memory | The message says whether system RAM or GPU memory is missing. Use the GPU if RAM is short, or choose a smaller model. |
| Websites stay open during a session | Look at the button of the extension: "!" means that Eclipse cannot check pages now, "…" that the model is loading. The page, the popup and the status light of the chatbar say why. |
| Page checks take too long | Use the GPU, a smaller model, or a longer limit under **Blocking**. |
| A page is not checked | A check needs a session and a clear task. Pages with a visible password/OTP field are skipped. Private sites such as mail and banking are checked by their name only, and not at all in private windows; unavailable visibility APIs also skip it. Reload pages open before installation. The popup shows the reason. |
| A website stays blocked without a session | Check the older blocking switch in the extension popup if it is shown, and whether the entry under **Blocklist** applies always, or its daily limit is used up. |
| A program is minimized again and again | It is on your list, its limit is used up, or it does not fit your task. The chatbar says which. Explain it there with **Dispute**. |
| A limit says **Not tracked** | Connect the browser. Time before that is not counted. |
| The chatbar is in the way | The arrow above it closes it. In full screen it disappears by itself. |
| Eclipse does not start | Another copy may be running. Look in the notification area. Settings are in `%LOCALAPPDATA%\ProjectEclipse`; a damaged file is kept and replaced. |

## Remove

Uninstall **Eclipse** in the Windows settings and remove the extension in each browser. Choose to delete the application data to remove tasks, settings and downloaded models too. A model file you chose yourself stays where it is. On macOS, quit Eclipse, delete the application and, if you want, `~/Library/Application Support/ProjectEclipse`.
