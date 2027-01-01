# Third-party components

This is a summary of principal third-party components in the stabilized source baseline, not an exhaustive license-compliance inventory. Actual contents depend on the target and build: Windows normally uses the pinned Vulkan/CPU runtime, macOS uses Metal/CPU, and CUDA is an optional Windows build. Build tools are not necessarily redistributed. Each component retains its own license; the project's MIT license does not replace it.

| Component | License | Use |
| --- | --- | --- |
| [llama.cpp](https://github.com/ggml-org/llama.cpp), including ggml | MIT, Copyright (c) 2023-2026 The ggml authors | Pinned b13735 `runtime/llama-server` and its libraries. Optional `ggml-cuda.dll` is compiled from the same source |
| [NVIDIA CUDA Toolkit](https://docs.nvidia.com/cuda/eula/index.html) 13.1.0: `cudart64_13.dll`, `cublas64_13.dll`, `cublasLt64_13.dll` | NVIDIA CUDA Toolkit EULA and applicable component terms; redistribution conditions must be checked against the exact shipped packages. The build copies a package license to `runtime/LICENSE-NVIDIA-CUDA.txt` | Optional GPU inference on NVIDIA GPUs |
| [Microsoft Visual C++ runtime](https://learn.microsoft.com/visualstudio/releases/2026/redistribution): `msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll` | Microsoft Software License Terms for Visual Studio; redistributable with an application | Needed by llama.cpp, unmodified |
| [Tauri](https://github.com/tauri-apps/tauri) and its official plugins | MIT or Apache-2.0 | Desktop shell |
| [Tokio](https://github.com/tokio-rs/tokio) | MIT | Asynchronous runtime |
| [windows-rs](https://github.com/microsoft/windows-rs) | MIT or Apache-2.0 | Windows API access |
| [objc2](https://github.com/madsmtm/objc2) and its framework crates | MIT, or Zlib or Apache-2.0 | macOS API access, in the macOS application only |
| [reqwest](https://github.com/seanmonstar/reqwest) with [native-tls](https://github.com/sfackler/rust-native-tls) | MIT or Apache-2.0 | Connection to the runtime, and model and application downloads with the TLS of the system |
| [minisign-verify](https://github.com/jedisct1/rust-minisign-verify) | MIT | Signature of updates, through the updater plugin of Tauri |

`Cargo.lock` lists all Rust dependencies with their exact versions, and
`package-lock.json` lists all npm dependencies.

No AI model is bundled. The seven offered models are declared Apache-2.0 in the catalogue, based on recorded license checks. For Qwen3.5-2B and 0.8B, the LICENSE files of the original repositories (Copyright 2026 Alibaba Cloud) were read on 2027-01-01; the offered files are conversions by Unsloth, and no NOTICE file was found. Download-time code rejects contradictory license tags but accepts missing tags; it does not retrieve or retain complete license/NOTICE texts. This is not fresh independent license verification. Check the exact publisher, GGUF artifact, license and notices before redistribution, including for a file selected by the user.

Before publication, review the exact built artifact and target-specific dependency closure, preserve applicable copyright/license/NOTICE texts, and establish Microsoft/NVIDIA redistribution rights and conditions. The current scripts copy selected runtime license files, this summary and the root license; lockfiles and acknowledgements alone do not prove that all obligations are met. This audit neither certifies compliance nor establishes a license violation. See the [open audit findings](../../docs/requirements.md#open-audit-findings).
