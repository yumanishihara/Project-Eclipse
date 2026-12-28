# Desktop Guide

For Windows 11 (x64) and Chrome 116 or newer. Eclipse is unsigned prototype software, so Windows SmartScreen shows a warning: choose **More info**, then **Run anyway**.

## Install

1. Run `Project Eclipse_0.4.1_x64-setup.exe`. It installs for the current user and needs no administrator rights.
2. Start Eclipse and decide whether it may read pages during sessions.
3. In Eclipse, open **Settings → Browser and help → Open extension folder**.
4. In Chrome, open `chrome://extensions`, turn on **Developer mode**, choose **Load unpacked** and select that folder.
5. Reload pages that were already open. Eclipse shows **Chrome connected**.

If you already loaded the extension from a repository folder, remove that copy first. Its settings start again.

## Choose a Model

Eclipse does not include or download a model.

1. Download a GGUF chat model. Recommended: Qwen3.5-4B as `Q4_K_M`, about 3 GB. **Settings → AI → Find models online** opens a search. Check the publisher and license.
2. Choose **Choose GGUF file**.

With a GPU, plan about 5.5 GB of free dedicated GPU memory and 1.5 GB of free system RAM for this model. With less GPU memory, the rest of the model needs RAM. Without a GPU, plan 4.5 GB of free RAM. NVIDIA GPUs from the RTX 20 series on need driver 580 or newer for CUDA; other GPUs use Vulkan. Without a model, the blocklist still works.

## Use

1. Write a task in the main window. Only tasks marked **Working on this** count.
2. Choose a length and start the session.
3. A page that does not fit is covered. Choose **This page is relevant** to explain why you need it.

Closing the window keeps Eclipse in the notification area. **Quit Eclipse** in its menu ends all blocking. For schedules, turn on **Start Eclipse when you sign in**.

## Build It Yourself

Install [Rust](https://rustup.rs) 1.90 or newer with the Visual Studio C++ build tools, and Node.js 22.7 or newer. Then, in `apps/desktop`:

```powershell
npm ci
```

```powershell
npm run bundle
```

For the CUDA backend, run `scripts/build-cuda.ps1` with PowerShell 7 first. It needs Visual Studio 2022, CMake and about 15 GB of disk space, and takes a long time. Without it, NVIDIA GPUs use Vulkan.

The installer is in `apps/desktop/build/release/bundle/nsis`. The command downloads the llama.cpp release named in `runtime.json` and checks its SHA-256. To use your own build, first run `npm run prepare:bundle -- --runtime <folder with llama-server.exe>`, then `npm run tauri -- build --config src-tauri/tauri.bundle.conf.json`.

For development, `npm run dev` starts the application from the source and connects it to Chrome.

## Tests

| Command | Where | Covers |
| --- | --- | --- |
| `npm test` | root | Extension units, repository rules |
| `cargo test -p eclipse-core -p eclipse-native-host --features eclipse-core/mock-provider` | `apps/desktop` | Engine, storage, protocol, inference manager |
| `npm run test:browser` | root | Extension, host and engine in Chromium. Needs Playwright and `npm run ui:build` |

Browser tests use a simulated classifier unless `ECLIPSE_LLAMA_SERVER` and `ECLIPSE_MODEL` name real files. The application itself contains no simulated classifier.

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
| A page is not checked | It needs a session, an active task and consent. Private sites, login pages and the whitelist are not checked. Reload pages that were open before the extension was installed. |
| A website stays blocked without a session | Check **Website blocking** in the extension popup and **Also block outside sessions** in Eclipse. |
| Eclipse does not start | Another copy may be running. Look in the notification area. Settings are in `%LOCALAPPDATA%\ProjectEclipse`; a damaged file is kept and replaced. |

## Remove

Uninstall **Project Eclipse** in the Windows settings and remove the extension in Chrome. Choose to delete the application data to remove tasks and settings too. The model file stays where you saved it.
