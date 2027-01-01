# Qwen3.5-4B, 2B and 0.8B in Eclipse

Measured on 2027-01-01 with the programs of `apps/desktop/core/examples`, so with the prompt (`prompt-3`), answer format, options and block decision of the application: llama.cpp b13735, Q4_K_M, context 2048, thinking off, CPU only, 4 cores of a server processor (Xeon, 2.1 GHz), one run each. The files and their digests are under `eclipse_files` in [`models.json`](../../models.json), and the 4B has the SHA-256 `00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4`. The datasets are unchanged.

| | 4B | 2B | 0.8B |
| --- | ---: | ---: | ---: |
| **Websites**, 166 cases: right decisions | 164 (98.8%) | 123 (74.1%) | 93 (56.0%) |
| Wrongly blocked, of 89 | 1 (1.1%) | 3 (3.4%) | 2 (2.2%) |
| Wrongly allowed, of 77 | 1 (1.3%) | 40 (51.9%) | 71 (92.2%) |
| Answer "unclear" (22 cases are unclear) | 16 (9.6%) | 16 (9.6%) | 150 (90.4%) |
| Exact label | 159 | 117 | 29 |
| Invalid answers or errors | 0 | 0 | 0 |
| Average time of a check | 5.3 s | 2.2 s | 1.2 s |
| **Tasks, applications, pages with text**, 46 cases: right decisions | 46 | 44 | 34 |

- The first 60 of the website cases are the ones whose count Eclipse shows: 58, 45 and 44. For the 4B, Eclipse shows the earlier result with Ollama, 60.
- The answers can only be one of three, because a grammar allows nothing else. That no answer was invalid says nothing about the models.
- Other programs were compiled while the 2B ran, so its time may be too high.
- **Neither small model is good enough to replace the 4B.** The 0.8B answers almost always "unclear", which leaves pages open.

Memory and the behavior with little memory on virtual Macs are in [the macOS document](../../../docs/platforms/macos-port.md).
