# Third-party components

The Project Eclipse installer contains these components. Their licenses apply to them.

| Component | License | Use |
| --- | --- | --- |
| [llama.cpp](https://github.com/ggml-org/llama.cpp), including ggml | MIT, Copyright (c) 2023-2026 The ggml authors | `runtime/llama-server` and its libraries, unmodified |
| [Tauri](https://github.com/tauri-apps/tauri) and its official plugins | MIT or Apache-2.0 | Desktop shell |
| [Tokio](https://github.com/tokio-rs/tokio) | MIT | Asynchronous runtime |
| [windows-rs](https://github.com/microsoft/windows-rs) | MIT or Apache-2.0 | Windows API access |

`Cargo.lock` lists all Rust dependencies with their exact versions, and
`package-lock.json` lists all npm dependencies.

No AI model is included. Models have their own licenses. The recommended Qwen3.5-4B is
published under Apache-2.0; check the license of the file you download.
