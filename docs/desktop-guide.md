# Desktop Guide

Current target: Windows 11 x64 and Chrome 116 or newer. Native Windows/Chrome/WebView2/GPU acceptance is incomplete; this is a setup guide, not a compatibility certificate. macOS/Apple Silicon, including the intended MacBook Neo minimum target, remains planned and unverified. Eclipse is unsigned prototype software; only proceed through a SmartScreen warning after verifying the installer source.

## Install

1. Run `Project Eclipse_0.4.1_x64-setup.exe`. It installs for the current user and needs no administrator rights.
2. Start Eclipse and decide whether it may read pages during sessions.
3. In Eclipse, open **Settings → Browser and help → Open extension folder**.
4. In Chrome, open `chrome://extensions`, turn on **Developer mode**, choose **Load unpacked** and select that folder.
5. Reload pages that were already open and verify **Chrome connected**. If Chrome refuses a blocking rule, the popup of the extension says so.

If you already loaded the extension from a repository folder, remove that copy first. Its settings start again.

## Choose a Model

Eclipse does not include or download a model.

1. Obtain a local GGUF chat model. The existing recommendation remains Qwen3.5-4B as `Q4_K_M`; it is not bundled or preselected. **Settings → AI → Find models online** opens a search. Check publisher, file provenance and license.
2. Choose **Choose GGUF file**.

Memory and performance depend on model, quantization, runtime/backend, context and other applications. Eclipse estimates system RAM and dedicated VRAM separately; integrated/unified/shared memory is not an additional VRAM budget. No verified minimum memory or GPU-family guarantee is established here. CPU-only and GPU/split mechanisms exist but require native validation. Keep drivers compatible with the pinned runtime. Without a model, deterministic blocklists still work. **GPU only** never runs on the CPU alone; it shows an error instead.

## Use

1. Write what you want to get done, such as "Biology chapter 4 summary", and mark it **Working on this**. While you type, Eclipse suggests your earlier tasks.
2. Choose a length and start the session. If AI is available, it first checks whether the task is clear. If it is not, change the task or choose **Keep it as it is**. Without AI the session starts at once.
3. A page that does not fit is covered. Choose **This page is relevant** to explain why you need it. The blocklist and used-up limits accept no explanation.

**Schedules** start sessions at fixed times. If no task is declared then, Eclipse opens its window and asks for one, and ordinary websites and applications wait. **Skip this session** is always possible. Turn on **Start Eclipse when you sign in** for schedules.

**Applications** (Windows): under **Settings → Applications** you can allow Eclipse to see which program is in front, and separately to read window titles. During sessions, Eclipse then minimizes programs that do not fit. It never closes them.

**Limits**: under **Settings → Limits** you choose minutes per day for a website or a program. Limits also work without a session and never use AI. A limit for a program needs the permission above. If Eclipse cannot see whether the target is in use, the limit says so.

Closing a window keeps Eclipse running in the notification area. **Quit Eclipse** ends every restriction of Eclipse and the AI runtime. The separate **Website blocking** switch in the extension popup stays as it is. After a redirect to the block page, enter the address again.

**Page extraction** in the extension is a separate permission for the metadata panel. No permission includes another one. Use synthetic pages for tests, and never send real page content to external AI services.

Your earlier tasks stay in the list until you remove them or choose **Delete finished tasks**.

## Build It Yourself

Install [Rust](https://rustup.rs) 1.90 or newer, the Visual Studio C++ build tools/Windows SDK, and the WebView2 runtime required by Tauri. Use Node.js 24 as configured in CI; the locked desktop Vite dependency requires at least Node 22.12 within the 22.x line. The root dependency-free test package's Node 22.7 minimum is not the desktop build minimum. In Windows PowerShell, if the npm PowerShell shim is disabled by execution policy, use the installed `npm.cmd` entry point without changing policy. Then, in `apps/desktop`:

```powershell
npm ci
```

```powershell
npm run bundle
```

For the optional CUDA backend, run `scripts/build-cuda.ps1` with PowerShell 7 first. It needs Visual Studio 2022, CMake, network access and substantial build disk/time; inspect the script and `runtime.json` for pinned toolchain/download details. Without this build, the bundle collector warns that CUDA is absent and includes the official Vulkan/CPU runtime. Actual device execution still needs verification.

The installer is in `apps/desktop/build/release/bundle/nsis`. Bundling downloads the runtime named in `runtime.json`, verifies its SHA-256 and collects native-host, extension and runtime resources; it does not download a model. It also locates the redistributable Visual C++ runtime in Visual Studio. To use your own runtime folder, run `npm run prepare:bundle -- --runtime "<folder with llama-server.exe>"`, then `npm run tauri -- build --config src-tauri/tauri.bundle.conf.json`. Building/installing requires dependencies/network access and is not part of documentation-only Stage 1.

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
| `python evaluations/test_evaluate_models.py` | root | Evaluation-tool regression tests, not model accuracy or production inference |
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
| Chrome not connected | Start Eclipse, then choose **Repair connection**. Check on `chrome://extensions` that the ID is the one shown in Eclipse. Restart Chrome. |
| Choose an AI model | Select a GGUF file. If it was moved, select it again. |
| llama.cpp is missing | Install Eclipse again, or choose your own `llama-server.exe` under **Advanced**. |
| AI error | Read the message under **Settings → AI** and choose **Try again**. Update the GPU driver, or choose **CPU only**. |
| AI runs on the CPU although there is a GPU, or **GPU only** shows an error | The reason is shown under **Settings → AI**, with details in `ai.log` (**Settings → Privacy → Open data folder**). Update the GPU driver, close programs that use much GPU memory, then choose **Try again**. "No GPU support" means that a CPU-only `llama-server` is in use: install Eclipse again, or choose **Use the included version** under **Advanced**. |
| AI paused to free memory | The message says whether system RAM or GPU memory is missing. Use the GPU if RAM is short, choose a smaller model or lower the limits under **Advanced**. |
| Page checks take too long | Use the GPU, a smaller model, or a longer limit. |
| A page is not checked | A check needs a session, a clear task and the permission to read pages. Private sites, the whitelist and pages with a password field are skipped. Reload pages that were open before the extension was installed. The popup shows the reason. |
| A website stays blocked without a session | Check **Website blocking** in the extension popup, and **Also block outside sessions** and **Limits** in Eclipse. |
| A program is minimized again and again | It is on your list, its limit is used up, or it does not fit your task. The window of Eclipse says which. Add it to **Allowed applications**, or explain it there. |
| A limit says **Not tracked** | Connect Chrome, or allow Eclipse to see the program in front. Time before that is not counted. |
| Eclipse does not start | Another copy may be running. Look in the notification area. Settings are in `%LOCALAPPDATA%\ProjectEclipse`; a damaged file is kept and replaced. |

## Remove

Uninstall **Project Eclipse** in the Windows settings and remove the extension in Chrome. Choose to delete the application data to remove tasks and settings too. The model file stays where you saved it.
