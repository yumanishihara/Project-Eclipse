# Third-party components

The Project Eclipse installer and the macOS application contain these components. CUDA and Visual C++ are for Windows only. Their licenses apply to them.

| Component | License | Use |
| --- | --- | --- |
| [llama.cpp](https://github.com/ggml-org/llama.cpp), including ggml | MIT, Copyright (c) 2023-2026 The ggml authors | `runtime/llama-server` and its libraries, unmodified. `ggml-cuda.dll` is compiled from the same source |
| [NVIDIA CUDA Toolkit](https://docs.nvidia.com/cuda/eula/index.html) 13.1: `cudart64_13.dll`, `cublas64_13.dll`, `cublasLt64_13.dll` | NVIDIA CUDA Toolkit EULA; redistributable with an application under its Attachment A. Text in `runtime/LICENSE-NVIDIA-CUDA.txt` | GPU inference on NVIDIA GPUs, unmodified |
| [Microsoft Visual C++ runtime](https://learn.microsoft.com/visualstudio/releases/2026/redistribution): `msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll` | Microsoft Software License Terms for Visual Studio; redistributable with an application | Needed by llama.cpp, unmodified |
| [Tauri](https://github.com/tauri-apps/tauri) and its official plugins | MIT or Apache-2.0 | Desktop shell |
| [Tokio](https://github.com/tokio-rs/tokio) | MIT | Asynchronous runtime |
| [windows-rs](https://github.com/microsoft/windows-rs) | MIT or Apache-2.0 | Windows API access |
| [objc2](https://github.com/madsmtm/objc2) and its framework crates | MIT, or Zlib or Apache-2.0 | macOS API access, in the macOS application only |
| [reqwest](https://github.com/seanmonstar/reqwest) with [native-tls](https://github.com/sfackler/rust-native-tls) | MIT or Apache-2.0 | Connection to the runtime, and model downloads with the TLS of the system |

`Cargo.lock` lists all Rust dependencies with their exact versions, and
`package-lock.json` lists all npm dependencies.

No AI model is included. The models that Eclipse offers to download are published under
Apache-2.0; check the license of a file you choose yourself.
