# Acknowledgements

Eclipse stands on the work of many open-source projects. Thank you to everyone who writes, maintains and shares them.

What Eclipse adds is its own: the focus sessions, schedules and limits, the rules for blocking, the questions to the model and the handling of its answers, the browser extension, and the interface. Running a language model, the model itself, and the connection to the operating system come from the projects below.

None of these projects, companies or people endorses, sponsors or is affiliated with Eclipse. Names and trademarks belong to their owners. This page is a voluntary thank-you. The required copyright and license notices are described in [Third-party components](apps/desktop/THIRD-PARTY.md) and are part of every package.

## Local AI

| Project | By | Role in Eclipse | License |
| --- | --- | --- | --- |
| [llama.cpp and ggml](https://github.com/ggml-org/llama.cpp) | The ggml authors | Runs the model on this computer. Part of every package | MIT |
| [Qwen3.5 and Qwen3](https://huggingface.co/Qwen) | Qwen team, Alibaba Cloud | Five of the seven models that can be downloaded, including the recommended Qwen3.5-4B | Apache-2.0 |
| [Granite 4.1](https://huggingface.co/ibm-granite) | IBM | Two of the seven models, with their files for llama.cpp | Apache-2.0 |
| [Unsloth](https://huggingface.co/unsloth) | Unsloth AI | Converted the Qwen models into the files for llama.cpp | Apache-2.0 |

Models are not part of Eclipse. They are downloaded from [Hugging Face](https://huggingface.co) only when the user asks for it.

## Desktop Application

| Project | By | Role in Eclipse | License |
| --- | --- | --- | --- |
| [Tauri](https://github.com/tauri-apps/tauri) and its [plugins](https://github.com/tauri-apps/plugins-workspace) | The Tauri community | Windows, tray, installer, updates and start at sign-in | MIT or Apache-2.0 |
| [Rust](https://www.rust-lang.org) | The Rust Project | Language and standard library of the application | MIT or Apache-2.0 |
| [Tokio](https://github.com/tokio-rs/tokio) | The Tokio contributors | Work that runs at the same time | MIT |
| [Serde](https://github.com/serde-rs/serde) | David Tolnay, Erick Tryzelaar and contributors | Reading and writing of data | MIT or Apache-2.0 |
| [reqwest](https://github.com/seanmonstar/reqwest) | Sean McArthur and contributors | Connection to the runtime, and downloads | MIT or Apache-2.0 |
| [RustCrypto](https://github.com/RustCrypto/hashes) | The RustCrypto developers | Checks of downloaded files | MIT or Apache-2.0 |
| [sysinfo](https://github.com/GuillaumeGomez/sysinfo) | Guillaume Gomez and contributors | Free memory and disk space | MIT |
| [windows-rs](https://github.com/microsoft/windows-rs) | Microsoft | Access to Windows | MIT or Apache-2.0 |
| [objc2](https://github.com/madsmtm/objc2) | Mads Marquart and contributors | Access to macOS | MIT, or Zlib or Apache-2.0 |
| [NSIS](https://nsis.sourceforge.io) | The NSIS contributors | Installer for Windows | Zlib, with parts under bzip2 and CPL-1.0 |

About 250 further libraries are used through these. Every package names all of them in `licenses/application.txt`.

## Development

These are not part of Eclipse, but it could not be built, tested or compared without them:

| Project | By | Role | License |
| --- | --- | --- | --- |
| [TypeScript](https://github.com/microsoft/TypeScript) | Microsoft | Language of the interface | Apache-2.0 |
| [Vite](https://github.com/vitejs/vite) | The Vite contributors | Builds the interface | MIT |
| [Playwright](https://github.com/microsoft/playwright) | Microsoft | Tests in real browsers | Apache-2.0 |
| [Ollama](https://github.com/ollama/ollama) | Ollama | [Comparison of the models](evaluations/README.md), which also names every other model that was compared | MIT |

Development has been assisted by Claude Code, Kilo Code and ChatGPT. These tools are not project owners or maintainers.

Two components come from companies under their own terms and not as open source: the NVIDIA CUDA libraries and the Microsoft Visual C++ runtime in the package for Windows.
