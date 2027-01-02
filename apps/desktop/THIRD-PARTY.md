# Third-party components

What Eclipse contains that others made, under which terms, and what was checked. Thanks to these projects are in the [acknowledgements](../../ACKNOWLEDGEMENTS.md) of the repository.

> The licensing information and acknowledgements provided in this repository are for informational purposes only and do not constitute legal advice. Third-party components remain subject to their respective license terms. For authoritative licensing requirements, consult the original license texts. If you have questions regarding your legal obligations, consult a qualified legal professional.

This disclaimer does not replace or change any license, copyright notice or required attribution. Eclipse itself is under the MIT license in `LICENSE`, which does not apply to the components below.

## Where the license texts are

Every package contains them in the folder of the application, on macOS in `Eclipse.app/Contents/Resources`:

| File | Content |
| --- | --- |
| `licenses/application.txt` | All Rust libraries in the programs of Eclipse, the Rust standard library and the interface of Tauri. Made from `Cargo.lock` during each build |
| `licenses/llama.cpp.txt` | llama.cpp and everything that its published files contain |
| `licenses/windows.txt` | WebView2 loader, NSIS, and the CUDA libraries in source form (CCCL). Windows only |
| `runtime/LICENSE-NVIDIA-CUDA.txt` | License agreement of the CUDA Toolkit. Windows with CUDA only |
| `LICENSE.txt`, `THIRD-PARTY.md` | License of Eclipse and this overview, also under **Settings → General → Licenses** |

## In the packages

| Component | License | Use |
| --- | --- | --- |
| [llama.cpp](https://github.com/ggml-org/llama.cpp) b13735, including ggml | MIT, Copyright (c) 2023-2026 The ggml authors | `runtime/llama-server` and its libraries, as published. `ggml-cuda.dll` is compiled from the same source |
| Libraries inside llama.cpp, such as [BoringSSL](https://boringssl.googlesource.com/boringssl), [cpp-httplib](https://github.com/yhirose/cpp-httplib), [JSON for Modern C++](https://github.com/nlohmann/json), [Wuffs](https://github.com/google/wuffs) and, on Windows, [LLVM OpenMP](https://github.com/llvm/llvm-project) and [Shaderc](https://github.com/google/shaderc) | MIT, Apache-2.0, BSD, Unlicense and public domain | Parts of the runtime |
| Chat interface inside `llama-server`, with about 135 packages, the fonts Llama Sans and Llama Mono, and the llama.cpp logo | Mostly MIT. Fonts: OFL-1.1. Logo: CC BY-NC 4.0 with an additional permission, from <https://github.com/ggml-org/llama-brand> | None. Eclipse starts the server with `--no-ui`, but the interface is part of the published file |
| [Tauri](https://github.com/tauri-apps/tauri) and its official plugins | MIT or Apache-2.0 | Desktop shell |
| [Tokio](https://github.com/tokio-rs/tokio) | MIT | Asynchronous runtime |
| [windows-rs](https://github.com/microsoft/windows-rs) | MIT or Apache-2.0 | Windows API access |
| [objc2](https://github.com/madsmtm/objc2) and its framework crates | MIT, or Zlib or Apache-2.0 | macOS API access, in the macOS application only |
| [reqwest](https://github.com/seanmonstar/reqwest) with [native-tls](https://github.com/sfackler/rust-native-tls) | MIT or Apache-2.0 | Connection to the runtime, and downloads with the TLS of the system |
| [selectors, cssparser and dtoa-short](https://github.com/servo), [option-ext](https://github.com/soc/option-ext) | MPL-2.0, unmodified | Used by Tauri. `application.txt` says where the source is |
| [WebView2 loader](https://www.nuget.org/packages/Microsoft.Web.WebView2) | BSD-3-Clause, Microsoft | Part of the application for Windows |
| [NSIS](https://nsis.sourceforge.io) | Zlib, bzip2, CPL-1.0 | The installer and `uninstall.exe` |
| [NVIDIA CUDA Toolkit](https://docs.nvidia.com/cuda/eula/index.html) 13.1.0: `cudart64_13.dll`, `cublas64_13.dll`, `cublasLt64_13.dll` | NVIDIA Software License Agreement with CUDA supplement; not open source | Inference on NVIDIA GPUs, unmodified |
| [Microsoft Visual C++ runtime](https://learn.microsoft.com/cpp/windows/redistributing-visual-cpp-files): `msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll` | Microsoft Software License Terms for Visual Studio; not open source | Needed by llama.cpp, unmodified |

`Cargo.lock` and `package-lock.json` name all versions. The browser extension contains no code of others.

**Not in the packages:** the WebView2 runtime, which the installer for Windows fetches from Microsoft if it is missing, and the models. **Only for building and testing:** the Tauri command line, TypeScript, Vite, Playwright, and the tools for evaluation with their models.

## Models

Eclipse does not contain or pass on any model. At the request of the user, it downloads one file directly from Hugging Face. On 2027-01-02, the page of the publisher and that of the converted file were checked for each one. All fourteen name Apache-2.0, none requires an agreement, and none has a NOTICE file.

| Model | Publisher and license file | Converted file (Q4_K_M) |
| --- | --- | --- |
| Qwen3.5-4B | [Qwen](https://huggingface.co/Qwen/Qwen3.5-4B), Copyright 2026 Alibaba Cloud | [Unsloth](https://huggingface.co/unsloth/Qwen3.5-4B-GGUF) |
| Qwen3.5-9B | [Qwen](https://huggingface.co/Qwen/Qwen3.5-9B), Copyright 2026 Alibaba Cloud | [Unsloth](https://huggingface.co/unsloth/Qwen3.5-9B-GGUF) |
| Qwen3.5-2B | [Qwen](https://huggingface.co/Qwen/Qwen3.5-2B), Copyright 2026 Alibaba Cloud | [Unsloth](https://huggingface.co/unsloth/Qwen3.5-2B-GGUF) |
| Qwen3.5-0.8B | [Qwen](https://huggingface.co/Qwen/Qwen3.5-0.8B), Copyright 2026 Alibaba Cloud | [Unsloth](https://huggingface.co/unsloth/Qwen3.5-0.8B-GGUF) |
| Qwen3-4B-Instruct-2507 | [Qwen](https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507), Copyright 2024 Alibaba Cloud | [Unsloth](https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF) |
| Granite 4.1 8B | [IBM](https://huggingface.co/ibm-granite/granite-4.1-8b), license named on the page only | [IBM](https://huggingface.co/ibm-granite/granite-4.1-8b-GGUF) |
| Granite 4.1 3B | [IBM](https://huggingface.co/ibm-granite/granite-4.1-3b), license named on the page only | [IBM](https://huggingface.co/ibm-granite/granite-4.1-3b-GGUF) |

Apache-2.0 allows use, also commercial, changes and redistribution. A quantized file is a changed version. Whoever passes one on, for example inside an installer, has to include the license, keep the notices, and say that the file was changed. Eclipse does not do that today. Other models of the same publishers can have other licenses, so each new one has to be checked. A file that the user chooses has the terms of its publisher.

## What the licenses ask for

| License | Main conditions when distributing | How Eclipse meets them |
| --- | --- | --- |
| MIT, BSD, ISC, Zlib, Unicode-3.0 | Keep copyright and license | Texts in `licenses/` |
| Apache-2.0 | Also keep NOTICE files and mark changes | Texts included; the build also collects NOTICE files. Nothing was changed |
| MPL-2.0 | Say where the source of these files is | Link to the exact version in `application.txt`. Nothing was changed |
| CPL-1.0 (LZMA part of NSIS) | Keep notices, offer the source. An exception of its authors leaves the program that is installed untouched | Text with the exception in `windows.txt`, source at the address of NSIS |
| OFL-1.1 | Keep the license, do not sell the fonts alone | Text in `llama.cpp.txt` |
| CC BY-NC 4.0 with the permission of ggml-org | Name the source; only to refer to llama.cpp; no suggestion of a partnership | Source named above and in `llama.cpp.txt` |
| NVIDIA | Only the files of Attachment A, with an application that does much more, used only by it, under terms that fit the agreement; the files must not become subject to an open-source license | Only those files, unmodified, with the agreement. This page says that the MIT license does not cover them |
| Microsoft | Only the files on the list for redistribution, unmodified | Copied from the folder that Visual Studio provides for that purpose |

## For review before publishing or selling

No license was found that forbids free distribution of Eclipse. That is a reading by non-lawyers and not a statement that all obligations are met. These points need a decision of the owner or a qualified lawyer:

1. **NVIDIA.** Whether the terms of Eclipse for its users are sufficient. The agreement asks for terms that are consistent with it, and Eclipse shows no license agreement during the installation. The CUDA Toolkit is also licensed only for systems with NVIDIA GPUs, while one package serves all computers. The text of January 12, 2025, as packaged with version 13.1.80, was read for this. The text shipped with the exact toolkit decides.
2. **Microsoft.** Whoever builds the package needs a license for Visual Studio that allows distributing the runtime. Neither these terms nor the page of Microsoft linked above could be opened for this check, so the row about Microsoft is unverified.
3. **Logo of llama.cpp.** The license forbids commercial use. The additional permission of ggml-org allows it in software that refers to llama.cpp. Whether it covers a logo that is in the file but never shown should be confirmed before selling Eclipse. Compiling llama.cpp without its interface would avoid the question.
4. **Granite.** Neither page contains a license file, only the name of the license.
5. **Libraries inside published files.** The list for llama.cpp comes from its source and from a build of its interface at the same commit, not from a statement of the project. The exact commit of the tools in its Vulkan library is not known.
6. **Names.** "Eclipse" is also used by others for software. Trademarks were not checked.

## Renewing

After a change of `runtime.json`, renew `licenses/llama.cpp.txt` from the source of the new release: `LICENSE`, `licenses/`, `vendor/`, notes in `ggml/src`, and the packages that the build of `ui/apps/chat` really uses. Renew `windows.txt` if CCCL, NSIS or the WebView2 loader change. The build stops if the release does not match, or if a Rust library has no license text. Check the pages of publisher and converter for each new model.
