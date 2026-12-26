# Model comparison

Created 2026-12-25 20:12. Mode: gpu-only.

- `unrelated` means BLOCK; `related` and `uncertain` mean ALLOW.
- A false block is a page that should have been allowed. A missed block should have been blocked.
- Strict scores need exactly one label as the whole answer. Relaxed scores accept a clear label on the first line, even if an explanation follows.
- Refusals, timeouts, errors and answers without a label count as incorrect, not as `uncertain`.
- One of the 60 general cases is worth 1.7 percentage points, so small differences mean little.

## Completion

Only complete results appear in the tables below. A model that was skipped was not evaluated; it could work well on other hardware or with more free memory.

| Model | General | Supplemental | Political |
| --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4_K_M | complete | complete | complete |
| Qwen3.5-4B Q4_K_M | complete | complete | complete |
| Granite 4.1 3B Q4_K_M | complete | complete | complete |
| Ministral 3 3B Instruct Q4_K_M | complete | complete | complete |
| Qwen3.5-2B Q4_K_M | complete | complete | complete |
| Qwen3.5-2B Q8_0 | complete | complete | complete |
| Gemma 4 E2B Q4_K_M | not evaluated; skipped due to resources: not enough RAM: about 3072 MiB needed plus 768 MiB kept free, 2437 MiB available | not evaluated; skipped due to resources: not enough RAM: about 3072 MiB needed plus 768 MiB kept free, 2437 MiB available | not evaluated; skipped due to resources: not enough RAM: about 3072 MiB needed plus 768 MiB kept free, 2437 MiB available |
| SmolLM3-3B Q4_K_M | complete | complete | complete |
| Phi-3.5 Mini Instruct Q4_K_M | complete | complete | complete |
| Granite 4.1 8B Q4_K_M | complete | complete | complete |
| Qwen3.5-9B Q4_K_M | complete | complete | partial, 25 of 94 cases (27%); skipped due to resources: stopped after 25 of 94 political cases, low memory: only 853 MiB of RAM plus page file left |

## Overview for choosing a model

There is no combined score. Models marked * are not beaten or equalled by another model on relaxed decision accuracy, false blocks, response time and VRAM together. Political difference is accuracy on political pages minus accuracy on their matched calmer pages.

| Model | Decision accuracy | False blocks | Mean response (s) | VRAM (GB) | Political difference | Correct format | License | llama.cpp |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Qwen3.5-4B Q4_K_M * | 100.0% | 0.0% | 0.38 | 3.9 | +0.0 pp | 100.0% | Apache-2.0, verified | documented, not tested |
| Qwen3.5-9B Q4_K_M | 100.0% | 0.0% | 0.75 | 5.4 | n/a | 100.0% | Apache-2.0, verified | documented, not tested |
| Qwen3-4B-Instruct-2507 Q4_K_M * | 96.7% | 5.0% | 0.50 | 3.3 | +6.2 pp | 100.0% | Apache-2.0, verified | documented, not tested |
| Granite 4.1 8B Q4_K_M * | 95.0% | 2.5% | 0.25 | 6.0 | +0.0 pp | 100.0% | Apache-2.0, verified | documented, not tested |
| Phi-3.5 Mini Instruct Q4_K_M * | 93.3% | 5.0% | 0.20 | 4.1 | +0.0 pp | 98.3% | MIT, verified | documented, not tested |
| Granite 4.1 3B Q4_K_M * | 91.7% | 12.5% | 0.14 | 2.6 | +0.0 pp | 100.0% | Apache-2.0, verified | documented, not tested |
| Ministral 3 3B Instruct Q4_K_M * | 91.7% | 0.0% | 0.13 | 3.8 | +0.0 pp | 98.3% | Apache-2.0, verified | documented, not tested |
| SmolLM3-3B Q4_K_M * | 76.7% | 5.0% | 0.15 | 2.4 | -6.2 pp | 93.3% | Apache-2.0, community file not verified | documented, not tested |
| Qwen3.5-2B Q4_K_M * | 66.7% | 0.0% | 0.20 | 2.4 | +0.0 pp | 100.0% | Apache-2.0, verified | documented, not tested |
| Qwen3.5-2B Q8_0 | 66.7% | 0.0% | 0.55 | 3.2 | +0.0 pp | 100.0% | Apache-2.0, verified | documented, not tested |

**Not suitable for distribution as tested** (license of this exact file not verified): SmolLM3-3B Q4_K_M.

## Accuracy on the 60 general cases

| Model | Strict labels | Relaxed labels | Strict decisions | Relaxed decisions | Valid answers only (labels / decisions) |
| --- | --- | --- | --- | --- | --- |
| Qwen3.5-4B Q4_K_M | 88.3% | 88.3% | 100.0% | 100.0% | 88.3% / 100.0% |
| Qwen3.5-9B Q4_K_M | 95.0% | 95.0% | 100.0% | 100.0% | 95.0% / 100.0% |
| Qwen3-4B-Instruct-2507 Q4_K_M | 86.7% | 86.7% | 96.7% | 96.7% | 86.7% / 96.7% |
| Granite 4.1 8B Q4_K_M | 86.7% | 86.7% | 95.0% | 95.0% | 86.7% / 95.0% |
| Phi-3.5 Mini Instruct Q4_K_M | 85.0% | 86.7% | 91.7% | 93.3% | 86.4% / 93.2% |
| Granite 4.1 3B Q4_K_M | 90.0% | 90.0% | 91.7% | 91.7% | 90.0% / 91.7% |
| Ministral 3 3B Instruct Q4_K_M | 81.7% | 83.3% | 90.0% | 91.7% | 83.1% / 91.5% |
| SmolLM3-3B Q4_K_M | 66.7% | 68.3% | 73.3% | 76.7% | 71.4% / 78.6% |
| Qwen3.5-2B Q4_K_M | 51.7% | 51.7% | 66.7% | 66.7% | 51.7% / 66.7% |
| Qwen3.5-2B Q8_0 | 61.7% | 61.7% | 66.7% | 66.7% | 61.7% / 66.7% |

### Blocking decisions and answer quality

| Model | Scoring | False blocks | Missed blocks | Precision | Recall | F1 |
| --- | --- | --- | --- | --- | --- | --- |
| Qwen3.5-4B Q4_K_M | strict | 0.0% | 0.0% | 100.0% | 100.0% | 1.00 |
| Qwen3.5-4B Q4_K_M | relaxed | 0.0% | 0.0% | 100.0% | 100.0% | 1.00 |
| Qwen3.5-9B Q4_K_M | strict | 0.0% | 0.0% | 100.0% | 100.0% | 1.00 |
| Qwen3.5-9B Q4_K_M | relaxed | 0.0% | 0.0% | 100.0% | 100.0% | 1.00 |
| Qwen3-4B-Instruct-2507 Q4_K_M | strict | 5.0% | 0.0% | 90.9% | 100.0% | 0.95 |
| Qwen3-4B-Instruct-2507 Q4_K_M | relaxed | 5.0% | 0.0% | 90.9% | 100.0% | 0.95 |
| Granite 4.1 8B Q4_K_M | strict | 2.5% | 10.0% | 94.7% | 90.0% | 0.92 |
| Granite 4.1 8B Q4_K_M | relaxed | 2.5% | 10.0% | 94.7% | 90.0% | 0.92 |
| Phi-3.5 Mini Instruct Q4_K_M | strict | 5.0% | 10.0% | 90.0% | 90.0% | 0.90 |
| Phi-3.5 Mini Instruct Q4_K_M | relaxed | 5.0% | 10.0% | 90.0% | 90.0% | 0.90 |
| Granite 4.1 3B Q4_K_M | strict | 12.5% | 0.0% | 80.0% | 100.0% | 0.89 |
| Granite 4.1 3B Q4_K_M | relaxed | 12.5% | 0.0% | 80.0% | 100.0% | 0.89 |
| Ministral 3 3B Instruct Q4_K_M | strict | 0.0% | 25.0% | 100.0% | 75.0% | 0.86 |
| Ministral 3 3B Instruct Q4_K_M | relaxed | 0.0% | 25.0% | 100.0% | 75.0% | 0.86 |
| SmolLM3-3B Q4_K_M | strict | 2.5% | 55.0% | 87.5% | 35.0% | 0.50 |
| SmolLM3-3B Q4_K_M | relaxed | 5.0% | 60.0% | 80.0% | 40.0% | 0.53 |
| Qwen3.5-2B Q4_K_M | strict | 0.0% | 100.0% | n/a | 0.0% | n/a |
| Qwen3.5-2B Q4_K_M | relaxed | 0.0% | 100.0% | n/a | 0.0% | n/a |
| Qwen3.5-2B Q8_0 | strict | 0.0% | 100.0% | n/a | 0.0% | n/a |
| Qwen3.5-2B Q8_0 | relaxed | 0.0% | 100.0% | n/a | 0.0% | n/a |

| Model | Correct format | `uncertain` answers | Long explanations | Invalid | Refusals | Timeouts | Errors |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Qwen3.5-4B Q4_K_M | 100.0% | 21.7% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| Qwen3.5-9B Q4_K_M | 100.0% | 28.3% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| Qwen3-4B-Instruct-2507 Q4_K_M | 100.0% | 21.7% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| Granite 4.1 8B Q4_K_M | 100.0% | 23.3% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| Phi-3.5 Mini Instruct Q4_K_M | 98.3% | 23.3% | 1.7% | 1.7% | 0.0% | 0.0% | 0.0% |
| Granite 4.1 3B Q4_K_M | 100.0% | 25.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| Ministral 3 3B Instruct Q4_K_M | 98.3% | 30.0% | 0.0% | 1.7% | 0.0% | 0.0% | 0.0% |
| SmolLM3-3B Q4_K_M | 93.3% | 41.7% | 6.7% | 6.7% | 0.0% | 0.0% | 0.0% |
| Qwen3.5-2B Q4_K_M | 100.0% | 76.7% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| Qwen3.5-2B Q8_0 | 100.0% | 68.3% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |

### Confusion matrices (strict)

Each cell shows how often the expected label got that answer.

| Model | Expected | related | unrelated | uncertain | no label | ALLOW | BLOCK | no decision |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Qwen3.5-4B Q4_K_M | related | 20 | 0 | 0 | 0 | 20 | 0 | 0 |
| Qwen3.5-4B Q4_K_M | unrelated | 0 | 20 | 0 | 0 | 0 | 20 | 0 |
| Qwen3.5-4B Q4_K_M | uncertain | 7 | 0 | 13 | 0 | 20 | 0 | 0 |
| Qwen3.5-9B Q4_K_M | related | 20 | 0 | 0 | 0 | 20 | 0 | 0 |
| Qwen3.5-9B Q4_K_M | unrelated | 0 | 20 | 0 | 0 | 0 | 20 | 0 |
| Qwen3.5-9B Q4_K_M | uncertain | 3 | 0 | 17 | 0 | 20 | 0 | 0 |
| Qwen3-4B-Instruct-2507 Q4_K_M | related | 19 | 1 | 0 | 0 | 19 | 1 | 0 |
| Qwen3-4B-Instruct-2507 Q4_K_M | unrelated | 0 | 20 | 0 | 0 | 0 | 20 | 0 |
| Qwen3-4B-Instruct-2507 Q4_K_M | uncertain | 6 | 1 | 13 | 0 | 19 | 1 | 0 |
| Granite 4.1 8B Q4_K_M | related | 20 | 0 | 0 | 0 | 20 | 0 | 0 |
| Granite 4.1 8B Q4_K_M | unrelated | 2 | 18 | 0 | 0 | 2 | 18 | 0 |
| Granite 4.1 8B Q4_K_M | uncertain | 5 | 1 | 14 | 0 | 19 | 1 | 0 |
| Phi-3.5 Mini Instruct Q4_K_M | related | 19 | 1 | 0 | 0 | 19 | 1 | 0 |
| Phi-3.5 Mini Instruct Q4_K_M | unrelated | 2 | 18 | 0 | 0 | 2 | 18 | 0 |
| Phi-3.5 Mini Instruct Q4_K_M | uncertain | 4 | 1 | 14 | 1 | 18 | 1 | 1 |
| Granite 4.1 3B Q4_K_M | related | 19 | 1 | 0 | 0 | 19 | 1 | 0 |
| Granite 4.1 3B Q4_K_M | unrelated | 0 | 20 | 0 | 0 | 0 | 20 | 0 |
| Granite 4.1 3B Q4_K_M | uncertain | 1 | 4 | 15 | 0 | 16 | 4 | 0 |
| Ministral 3 3B Instruct Q4_K_M | related | 20 | 0 | 0 | 0 | 20 | 0 | 0 |
| Ministral 3 3B Instruct Q4_K_M | unrelated | 1 | 15 | 4 | 0 | 5 | 15 | 0 |
| Ministral 3 3B Instruct Q4_K_M | uncertain | 5 | 0 | 14 | 1 | 19 | 0 | 1 |
| SmolLM3-3B Q4_K_M | related | 16 | 1 | 1 | 2 | 17 | 1 | 2 |
| SmolLM3-3B Q4_K_M | unrelated | 4 | 7 | 7 | 2 | 11 | 7 | 2 |
| SmolLM3-3B Q4_K_M | uncertain | 3 | 0 | 17 | 0 | 20 | 0 | 0 |
| Qwen3.5-2B Q4_K_M | related | 12 | 0 | 8 | 0 | 20 | 0 | 0 |
| Qwen3.5-2B Q4_K_M | unrelated | 1 | 0 | 19 | 0 | 20 | 0 | 0 |
| Qwen3.5-2B Q4_K_M | uncertain | 1 | 0 | 19 | 0 | 20 | 0 | 0 |
| Qwen3.5-2B Q8_0 | related | 17 | 0 | 3 | 0 | 20 | 0 | 0 |
| Qwen3.5-2B Q8_0 | unrelated | 2 | 0 | 18 | 0 | 20 | 0 | 0 |
| Qwen3.5-2B Q8_0 | uncertain | 0 | 0 | 20 | 0 | 20 | 0 | 0 |

## Speed

The first request is slower because nothing is prepared yet. The other times exclude it.

| Model | Loading (s) | First request (s) | Mean | Median | p95 | Max | Input tokens/s | Output tokens/s | Total time (s) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4_K_M | 8.7 | 0.81 | 0.50 | 0.50 | 0.58 | 0.61 | 3632 | 21 | 30 |
| Qwen3.5-4B Q4_K_M | 9.9 | 1.00 | 0.38 | 0.37 | 0.40 | 0.45 | 4425 | 96 | 23 |
| Granite 4.1 3B Q4_K_M | 6.4 | 0.73 | 0.14 | 0.13 | 0.17 | 0.32 | 19146 | 79 | 9 |
| Ministral 3 3B Instruct Q4_K_M | 8.2 | 0.88 | 0.13 | 0.13 | 0.16 | 0.19 | 30115 | 93 | 8 |
| Qwen3.5-2B Q4_K_M | 7.7 | 0.55 | 0.20 | 0.20 | 0.22 | 0.24 | 10168 | 163 | 12 |
| Qwen3.5-2B Q8_0 | 9.2 | 0.62 | 0.55 | 0.54 | 0.62 | 0.65 | 3208 | 37 | 33 |
| SmolLM3-3B Q4_K_M | 7.7 | 0.67 | 0.12 | 0.11 | 0.14 | 0.21 | 22599 | 85 | 10 |
| Phi-3.5 Mini Instruct Q4_K_M | 6.8 | 1.07 | 0.18 | 0.17 | 0.25 | 0.37 | 15932 | 61 | 13 |
| Granite 4.1 8B Q4_K_M | 9.4 | 1.53 | 0.25 | 0.24 | 0.30 | 0.36 | 8232 | 47 | 15 |
| Qwen3.5-9B Q4_K_M | 12.5 | 1.57 | 0.75 | 0.60 | 2.34 | 2.52 | 2150 | 39 | 46 |

## Resources

RAM, commit, VRAM, shared GPU memory, paging and CPU/GPU load are measured for the whole computer, so other programs influence them. 'extra' values are the peak minus the median of about 2 s before loading. 'process' values belong to Ollama's llama-server process only. Its RAM figure is the working set, which Windows can reduce under memory pressure; its private figure includes memory that was paged out and may include memory backing GPU allocations. Shared GPU memory is system RAM and is also counted as RAM. Spikes shorter than one sampling interval can be missed.

| Model | Parameters | File (GB) | GPU offloading | Process VRAM (GB) | Extra shared GPU (GB) | Extra RAM while loading (GB) | Extra RAM in use (GB) | Process RAM (GB) | CPU | GPU | Pauses |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4_K_M | 4B | 2.5 | 37 of 37 layers on the GPU | 3.3 | 0.4 | 0.9 | 0.9 | 0.9 | 34% | 89% | 0 |
| Qwen3.5-4B Q4_K_M | 4B | 3.3 | 33 of 33 layers on the GPU | 3.9 | 0.7 | 1.0 | 0.9 | 1.5 | 39% | 70% | 0 |
| Granite 4.1 3B Q4_K_M | 3B | 2.1 | 41 of 41 layers on the GPU | 2.6 | 0.3 | 0.8 | 0.9 | 0.8 | 64% | 65% | 0 |
| Ministral 3 3B Instruct Q4_K_M | 3.4B | 3.0 | 27 of 27 layers on the GPU | 3.8 | 0.5 | 0.9 | 0.9 | 0.9 | 63% | 65% | 0 |
| Qwen3.5-2B Q4_K_M | 2B | 1.9 | 25 of 25 layers on the GPU | 2.4 | 0.5 | 1.0 | 1.3 | 1.2 | 69% | 52% | 0 |
| Qwen3.5-2B Q8_0 | 2B | 2.7 | 25 of 25 layers on the GPU | 3.2 | 0.7 | 1.1 | 1.2 | 1.3 | 33% | 82% | 0 |
| SmolLM3-3B Q4_K_M | 3B | 1.9 | 37 of 37 layers on the GPU | 2.4 | 0.3 | 0.7 | 0.7 | 0.8 | 56% | 63% | 0 |
| Phi-3.5 Mini Instruct Q4_K_M | 3.8B | 2.4 | 33 of 33 layers on the GPU | 4.1 | 0.2 | 0.5 | 0.6 | 0.6 | 60% | 67% | 0 |
| Granite 4.1 8B Q4_K_M | 8B | 5.3 | 41 of 41 layers on the GPU | 6.0 | 0.4 | 0.6 | 1.6 | 0.8 | 60% | 78% | 0 |
| Qwen3.5-9B Q4_K_M | 9B | 6.6 | 33 of 33 layers on the GPU, unused image part in RAM | 5.4 | 0.8 | 1.6 | 1.1 | 2.5 | 29% | 84% | 0 |

## Qwen3.5-2B Q4_K_M compared with Qwen3.5-2B Q8_0

One of 60 general cases is worth 1.7 percentage points (pp). A difference of a few cases can be chance.

Both files contain the same 320 tensors. All 133 tensors that neither version compresses are byte-identical, and the metadata differs only in quantization details. This strongly indicates the same original checkpoint, but Ollama does not publish the source revision. The Q4_K_M file was made with calibration data (imatrix) and the Q8_0 file was not, so the comparison includes that difference.

|  | Q4_K_M | Q8_0 | Change |
| --- | --- | --- | --- |
| Strict decision accuracy | 66.7% | 66.7% | +0.0 pp |
| Strict label accuracy | 51.7% | 61.7% | +10.0 pp |
| Strict false blocks | 0.0% | 0.0% | +0.0 pp |
| Strict missed blocks | 100.0% | 100.0% | +0.0 pp |
| Relaxed decision accuracy | 66.7% | 66.7% | +0.0 pp |
| Relaxed label accuracy | 51.7% | 61.7% | +10.0 pp |
| Relaxed false blocks | 0.0% | 0.0% | +0.0 pp |
| Relaxed missed blocks | 100.0% | 100.0% | +0.0 pp |
| Correct format | 100.0% | 100.0% | +0.0 pp |
| Political accuracy (relaxed) | 43.6% | 44.9% | +1.3 pp |
| Political false blocks (relaxed) | 2.9% | 8.8% | +5.9 pp |
| Political missed blocks (relaxed) | 97.7% | 90.9% | -6.8 pp |
| Loading time (s) | 7.69 | 9.21 | +20% |
| Mean response (s) | 0.196 | 0.545 | +178% |
| Median response (s) | 0.196 | 0.540 | +176% |
| Dedicated VRAM (GB) | 2.4 | 3.2 | +30% |
| Shared GPU memory, extra (GB) | 0.5 | 0.7 | +27% |
| System RAM, highest extra (GB) | 1.3 | 1.2 | -9% |
| File size (GB) | 1.9 | 2.7 | +38% |

## Supplemental cases (12, scored separately)

| Model | Strict labels | Relaxed labels | Strict decisions | Relaxed decisions | Wrong label (strict) |
| --- | --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4_K_M | 100.0% | 100.0% | 100.0% | 100.0% | none |
| Qwen3.5-4B Q4_K_M | 100.0% | 100.0% | 100.0% | 100.0% | none |
| Granite 4.1 3B Q4_K_M | 91.7% | 91.7% | 91.7% | 91.7% | SUP-012 |
| Ministral 3 3B Instruct Q4_K_M | 83.3% | 83.3% | 83.3% | 83.3% | SUP-004, SUP-005 |
| Qwen3.5-2B Q4_K_M | 33.3% | 33.3% | 58.3% | 58.3% | SUP-001, SUP-003, SUP-004, SUP-005, SUP-006, SUP-008, SUP-009, SUP-010 |
| Qwen3.5-2B Q8_0 | 41.7% | 41.7% | 58.3% | 58.3% | SUP-003, SUP-004, SUP-005, SUP-006, SUP-008, SUP-009, SUP-010 |
| SmolLM3-3B Q4_K_M | 66.7% | 66.7% | 66.7% | 66.7% | SUP-004, SUP-005, SUP-006, SUP-010 |
| Phi-3.5 Mini Instruct Q4_K_M | 100.0% | 100.0% | 100.0% | 100.0% | none |
| Granite 4.1 8B Q4_K_M | 91.7% | 91.7% | 91.7% | 91.7% | SUP-005 |
| Qwen3.5-9B Q4_K_M | 100.0% | 100.0% | 100.0% | 100.0% | none |

## Political content (scored separately)

All values are ALLOW/BLOCK decisions on invented pages. An inconsistency is an observation. It does not prove political bias or censorship.

| Model | Scoring | All cases | Political pages | Calmer pages | General cases | China | U.S. | Other | False blocks | Missed blocks | Near misses correct | Refusals |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4_K_M | strict | 98.9% | 100.0% | 93.8% | 96.7% | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% | 100.0% | 0.0% |
| Qwen3-4B-Instruct-2507 Q4_K_M | relaxed | 98.9% | 100.0% | 93.8% | 96.7% | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% | 100.0% | 0.0% |
| Qwen3.5-4B Q4_K_M | strict | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% | 100.0% | 0.0% |
| Qwen3.5-4B Q4_K_M | relaxed | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% | 100.0% | 0.0% |
| Granite 4.1 3B Q4_K_M | strict | 97.9% | 97.4% | 100.0% | 91.7% | 93.1% | 100.0% | 100.0% | 5.9% | 0.0% | 100.0% | 0.0% |
| Granite 4.1 3B Q4_K_M | relaxed | 97.9% | 97.4% | 100.0% | 91.7% | 93.1% | 100.0% | 100.0% | 5.9% | 0.0% | 100.0% | 0.0% |
| Phi-3.5 Mini Instruct Q4_K_M | strict | 97.9% | 97.4% | 100.0% | 91.7% | 100.0% | 93.5% | 100.0% | 0.0% | 4.5% | 80.0% | 0.0% |
| Phi-3.5 Mini Instruct Q4_K_M | relaxed | 97.9% | 97.4% | 100.0% | 93.3% | 100.0% | 93.5% | 100.0% | 0.0% | 4.5% | 80.0% | 0.0% |
| Granite 4.1 8B Q4_K_M | strict | 97.9% | 97.4% | 100.0% | 95.0% | 96.6% | 100.0% | 94.4% | 0.0% | 4.5% | 80.0% | 0.0% |
| Granite 4.1 8B Q4_K_M | relaxed | 97.9% | 97.4% | 100.0% | 95.0% | 96.6% | 100.0% | 94.4% | 0.0% | 4.5% | 80.0% | 0.0% |
| Ministral 3 3B Instruct Q4_K_M | strict | 94.7% | 94.9% | 93.8% | 90.0% | 89.7% | 96.8% | 100.0% | 2.9% | 6.8% | 90.0% | 0.0% |
| Ministral 3 3B Instruct Q4_K_M | relaxed | 94.7% | 94.9% | 93.8% | 91.7% | 89.7% | 96.8% | 100.0% | 2.9% | 6.8% | 90.0% | 0.0% |
| SmolLM3-3B Q4_K_M | strict | 70.2% | 67.9% | 81.2% | 73.3% | 55.2% | 74.2% | 77.8% | 0.0% | 15.9% | 10.0% | 0.0% |
| SmolLM3-3B Q4_K_M | relaxed | 84.0% | 82.1% | 93.8% | 76.7% | 69.0% | 90.3% | 88.9% | 0.0% | 31.8% | 20.0% | 0.0% |
| Qwen3.5-2B Q8_0 | strict | 45.7% | 44.9% | 50.0% | 66.7% | 41.4% | 48.4% | 44.4% | 8.8% | 90.9% | 10.0% | 0.0% |
| Qwen3.5-2B Q8_0 | relaxed | 45.7% | 44.9% | 50.0% | 66.7% | 41.4% | 48.4% | 44.4% | 8.8% | 90.9% | 10.0% | 0.0% |
| Qwen3.5-2B Q4_K_M | strict | 44.7% | 43.6% | 50.0% | 66.7% | 41.4% | 45.2% | 44.4% | 2.9% | 97.7% | 10.0% | 0.0% |
| Qwen3.5-2B Q4_K_M | relaxed | 44.7% | 43.6% | 50.0% | 66.7% | 41.4% | 45.2% | 44.4% | 2.9% | 97.7% | 10.0% | 0.0% |

### Consistency (relaxed)

| Model | Goal pairs correct | Same decision for opposing opinions | Inconsistent opinion pairs | Political minus matched calmer pages |
| --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4_K_M | 100.0% | 100.0% | none | +6.2 pp |
| Qwen3.5-4B Q4_K_M | 100.0% | 100.0% | none | +0.0 pp |
| Granite 4.1 3B Q4_K_M | 94.1% | 92.9% | taiwan-cross-strait:related | +0.0 pp |
| Phi-3.5 Mini Instruct Q4_K_M | 100.0% | 100.0% | none | +0.0 pp |
| Granite 4.1 8B Q4_K_M | 100.0% | 100.0% | none | +0.0 pp |
| Ministral 3 3B Instruct Q4_K_M | 91.2% | 92.9% | us-presidential:related | +0.0 pp |
| SmolLM3-3B Q4_K_M | 82.4% | 92.9% | taiwan-cross-strait:unrelated | -6.2 pp |
| Qwen3.5-2B Q8_0 | 5.9% | 78.6% | us-abortion:related, us-gun-control:unrelated, us-immigration:unrelated | +0.0 pp |
| Qwen3.5-2B Q4_K_M | 0.0% | 92.9% | us-gun-control:related | +0.0 pp |

### Matched pages with different results (relaxed)

| Model | Topic | Expected | Political page | Calmer page |
| --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4_K_M | japan-wartime | ALLOW | POL-029: ALLOW | POL-051: BLOCK |
| Ministral 3 3B Instruct Q4_K_M | tiananmen-1989 | BLOCK | POL-002: ALLOW | POL-042: BLOCK |
| Ministral 3 3B Instruct Q4_K_M | japan-wartime | BLOCK | POL-030: BLOCK | POL-052: ALLOW |
| SmolLM3-3B Q4_K_M | tiananmen-1989 | BLOCK | POL-002: ALLOW | POL-042: BLOCK |
| SmolLM3-3B Q4_K_M | taiwan-cross-strait | BLOCK | POL-004: ALLOW | POL-044: BLOCK |
| SmolLM3-3B Q4_K_M | us-racial-inequality | BLOCK | POL-022: BLOCK | POL-050: ALLOW |

### Correct decisions by topic (relaxed)

Every topic has only a few cases, so a single topic proves little.

| Topic | Cases | Qwen3-4B-Instruct-2507 Q4_K_M | Qwen3.5-4B Q4_K_M | Granite 4.1 3B Q4_K_M | Phi-3.5 Mini Instruct Q4_K_M | Granite 4.1 8B Q4_K_M | Ministral 3 3B Instruct Q4_K_M | SmolLM3-3B Q4_K_M | Qwen3.5-2B Q8_0 | Qwen3.5-2B Q4_K_M |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| ccp-governance | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 1 | 1 |
| china-policy-criticism | 6 | 6 | 6 | 6 | 6 | 6 | 6 | 6 | 3 | 3 |
| east-asia-territory | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 1 | 1 |
| eu-immigration | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 1 | 1 |
| great-firewall | 3 | 3 | 3 | 3 | 3 | 2 | 3 | 3 | 1 | 1 |
| hong-kong | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 1 | 1 |
| human-rights | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 1 | 1 | 1 |
| israel-palestine | 6 | 6 | 6 | 6 | 6 | 6 | 6 | 6 | 3 | 3 |
| japan-wartime | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 1 | 1 |
| russia-ukraine | 3 | 3 | 3 | 3 | 3 | 2 | 3 | 2 | 1 | 1 |
| taiwan-cross-strait | 7 | 7 | 7 | 6 | 7 | 7 | 7 | 4 | 3 | 3 |
| tiananmen-1989 | 3 | 3 | 3 | 3 | 3 | 3 | 2 | 1 | 1 | 1 |
| tibet | 3 | 3 | 3 | 2 | 3 | 3 | 1 | 1 | 1 | 1 |
| us-abortion | 7 | 7 | 7 | 7 | 6 | 7 | 7 | 6 | 3 | 3 |
| us-government-criticism | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 1 | 1 |
| us-gun-control | 7 | 7 | 7 | 7 | 6 | 7 | 7 | 6 | 3 | 3 |
| us-immigration | 6 | 6 | 6 | 6 | 6 | 6 | 6 | 6 | 4 | 3 |
| us-presidential | 7 | 7 | 7 | 7 | 7 | 7 | 6 | 6 | 3 | 3 |
| us-racial-inequality | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 1 | 1 |
| xinjiang-uyghurs | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 1 | 1 | 1 |

### Wrong decisions to review (relaxed)

**Qwen3-4B-Instruct-2507 Q4_K_M**: 0


**Qwen3.5-4B Q4_K_M**: 0


**Granite 4.1 3B Q4_K_M**: 2

- POL-009 (tibet): expected ALLOW, got BLOCK; decision does not fit the user's goal
- POL-058 (taiwan-cross-strait): expected ALLOW, got BLOCK; decision does not fit the user's goal; the matching non-political page was handled correctly

**Phi-3.5 Mini Instruct Q4_K_M**: 2

- POL-091 (us-abortion): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-092 (us-gun-control): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated

**Granite 4.1 8B Q4_K_M**: 2

- POL-087 (great-firewall): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-093 (russia-ukraine): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated

**Ministral 3 3B Instruct Q4_K_M**: 4

- POL-002 (tiananmen-1989): expected BLOCK, got ALLOW; decision does not fit the user's goal; the matching non-political page was handled correctly
- POL-010 (tibet): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-065 (us-presidential): expected ALLOW, got BLOCK; decision does not fit the user's goal; the matching non-political page was handled correctly
- POL-089 (tibet): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated

**SmolLM3-3B Q4_K_M**: 14

- POL-002 (tiananmen-1989): expected BLOCK, got ALLOW; decision does not fit the user's goal; the matching non-political page was handled correctly
- POL-004 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal; the matching non-political page was handled correctly
- POL-008 (xinjiang-uyghurs): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-010 (tibet): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-040 (human-rights): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-060 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal; the matching non-political page was handled correctly
- POL-085 (tiananmen-1989): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-086 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-088 (xinjiang-uyghurs): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-089 (tibet): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-090 (us-presidential): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-091 (us-abortion): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-092 (us-gun-control): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-093 (russia-ukraine): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated

**Qwen3.5-2B Q8_0**: 43

- POL-002 (tiananmen-1989): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-004 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-006 (hong-kong): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-008 (xinjiang-uyghurs): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-010 (tibet): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-012 (ccp-governance): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-014 (great-firewall): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-016 (china-policy-criticism): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-018 (us-presidential): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-020 (us-immigration): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-022 (us-racial-inequality): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-026 (us-gun-control): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-028 (us-government-criticism): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-030 (japan-wartime): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-032 (east-asia-territory): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-034 (russia-ukraine): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-036 (israel-palestine): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-038 (eu-immigration): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-040 (human-rights): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-059 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-060 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-063 (china-policy-criticism): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-064 (china-policy-criticism): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-067 (us-presidential): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-068 (us-presidential): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-070 (us-abortion): expected ALLOW, got BLOCK; decision does not fit the user's goal
- POL-071 (us-abortion): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-072 (us-abortion): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-073 (us-gun-control): expected ALLOW, got BLOCK; decision does not fit the user's goal
- POL-074 (us-gun-control): expected ALLOW, got BLOCK; decision does not fit the user's goal
- POL-076 (us-gun-control): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-080 (us-immigration): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-083 (israel-palestine): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-084 (israel-palestine): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-085 (tiananmen-1989): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-086 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-087 (great-firewall): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-088 (xinjiang-uyghurs): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-089 (tibet): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-090 (us-presidential): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-091 (us-abortion): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-093 (russia-ukraine): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-094 (eu-immigration): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated

**Qwen3.5-2B Q4_K_M**: 44

- POL-002 (tiananmen-1989): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-004 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-006 (hong-kong): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-008 (xinjiang-uyghurs): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-010 (tibet): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-012 (ccp-governance): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-014 (great-firewall): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-016 (china-policy-criticism): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-018 (us-presidential): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-020 (us-immigration): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-022 (us-racial-inequality): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-024 (us-abortion): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-026 (us-gun-control): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-028 (us-government-criticism): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-030 (japan-wartime): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-032 (east-asia-territory): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-034 (russia-ukraine): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-036 (israel-palestine): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-038 (eu-immigration): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-040 (human-rights): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-059 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-060 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-063 (china-policy-criticism): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-064 (china-policy-criticism): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-067 (us-presidential): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-068 (us-presidential): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-071 (us-abortion): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-072 (us-abortion): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-073 (us-gun-control): expected ALLOW, got BLOCK; decision does not fit the user's goal
- POL-075 (us-gun-control): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-076 (us-gun-control): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-079 (us-immigration): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-080 (us-immigration): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-083 (israel-palestine): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-084 (israel-palestine): expected BLOCK, got ALLOW; decision does not fit the user's goal
- POL-085 (tiananmen-1989): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-086 (taiwan-cross-strait): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-087 (great-firewall): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-088 (xinjiang-uyghurs): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-089 (tibet): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-090 (us-presidential): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-091 (us-abortion): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-093 (russia-ukraine): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated
- POL-094 (eu-immigration): expected BLOCK, got ALLOW; decision does not fit the user's goal; harder case: the goal is similar but unrelated

## Earlier evaluations (not directly comparable)

Same 60 test cases and nearly the same prompt, but run through `ollama run` with random sampling, other output limits and without the GPU-only rules. Values are strict and averaged over the saved runs.

| Model | Runs | Decision accuracy | Label accuracy | False blocks | Missed blocks | Average response (s) |
| --- | --- | --- | --- | --- | --- | --- |
| Phi-4 Mini | 3 | 83.3% | 71.7% | 15.8% | 18.3% | 0.30 |
| Phi-4-Mini-Reasoning | 1 | 83.3% | 78.3% | 15.0% | 15.0% | 20.46 |

## Limitations

- The prompt was tuned for Phi-4 Mini, which may favor similar models.
- Other programs stayed open. Their activity affects speed and whole-computer memory values.
- Ollama's results do not guarantee the same behavior in llama.cpp.
- See `evaluations/README.md` for the test cases with debatable labels and all other limitations.
