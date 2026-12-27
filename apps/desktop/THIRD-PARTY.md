# Third-party components

The Project Eclipse installer contains these components. Their licenses apply to them.

| Component | License | Use |
| --- | --- | --- |
| [llama.cpp](https://github.com/ggml-org/llama.cpp), including ggml | MIT, Copyright (c) 2023-2026 The ggml authors | `runtime/llama-server` and its libraries, unmodified. `ggml-cuda.dll` is compiled from the same source |
| [NVIDIA CUDA Toolkit](https://docs.nvidia.com/cuda/eula/index.html) 13.1: `cudart64_13.dll`, `cublas64_13.dll`, `cublasLt64_13.dll` | NVIDIA CUDA Toolkit EULA; redistributable with an application under its Attachment A. Text in `runtime/LICENSE-NVIDIA-CUDA.txt` | GPU inference on NVIDIA GPUs, unmodified |
| [Microsoft Visual C++ runtime](https://learn.microsoft.com/visualstudio/releases/2026/redistribution): `msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll` | Microsoft Software License Terms for Visual Studio; redistributable with an application | Needed by llama.cpp, unmodified |
| [Tauri](https://github.com/tauri-apps/tauri) and its official plugins | MIT or Apache-2.0 | Desktop shell |
| [Tokio](https://github.com/tokio-rs/tokio) | MIT | Asynchronous runtime |
| [windows-rs](https://github.com/microsoft/windows-rs) | MIT or Apache-2.0 | Windows API access |

`Cargo.lock` lists all Rust dependencies with their exact versions, and
`package-lock.json` lists all npm dependencies.

No AI model is included. Models have their own licenses. The recommended Qwen3.5-4B is
published under Apache-2.0; check the license of the file you download.
