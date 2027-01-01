# Model Evaluation Framework

This framework compares local AI models for Project Eclipse. It asks every model whether a web page fits a user's assignment and measures accuracy, speed, memory use and reliability, including on politically sensitive pages. It runs entirely on your computer and is separate from the Chrome extension.

Models are tested one after another, never at the same time. By default only models that fit completely on the graphics card are evaluated, and your other programs can stay open.

## Quick start

You need Windows, Python 3.9 or newer and [Ollama](https://ollama.com/download). No Python packages are required. Run these from the `Project-Eclipse` folder.

1. See what is installed and what is missing:

   ```powershell
   python evaluations/evaluate_models.py status
   ```

2. Download missing models with the `ollama pull ...` commands it shows. The framework never downloads anything itself.

3. Do a quick test (a few test cases with the smallest installed model):

   ```powershell
   python evaluations/evaluate_models.py smoke
   ```

4. Test every installed model briefly. This shows which models fit, and it is required once for `qwen3.5-2b-q8`:

   ```powershell
   python evaluations/evaluate_models.py smoke --all
   ```

5. Evaluate all models:

   ```powershell
   python evaluations/evaluate_models.py run
   ```

Keep the laptop plugged in with the lid open. The framework prevents idle sleep, but closing the lid still interrupts the evaluation. Sleep can also corrupt a loaded model.

## Commands

| Command | Purpose |
| --- | --- |
| `status` | Show free memory, installed and verified models, finished evaluations, missing downloads and the estimated time |
| `check` | Validate `models.json` and the datasets |
| `smoke` | Quick test. Results are saved as `smoke_...` and never used in reports |
| `run` | Evaluate models, then create a report |
| `report` | Create a new report from saved results |

Options for `run` and `smoke`:

| Option | Purpose |
| --- | --- |
| `--mode hybrid` | Also evaluate models that partly run on the CPU. The default is `gpu-only`. Also works with `status` and `report` |
| `--all` | `smoke` only: test every installed model instead of the smallest |
| `--models granite-4.1-3b qwen3.5-4b` | Only these models (keys from `models.json`) |
| `--suite general` | Only general classification (original and supplemental cases) |
| `--suite political` | Only political content |
| `--timeout 60` | Longest wait for each answer in seconds. The default is 120 |
| `--resume` | `run` only: keep finished work and continue after it |

### Resume an interrupted evaluation

Press `Ctrl+C` to stop. Continue with:

```powershell
python evaluations/evaluate_models.py run --resume
```

Finished datasets are skipped, and a partly finished dataset continues after its last finished test case. Work is reused only if the model file, test cases, prompt, settings, mode, time limit and Ollama version are the same. Otherwise that dataset starts again. Without `--resume`, everything runs again and new files are created.

Results are written when a dataset ends or is stopped. If you close the window or the computer loses power, only the dataset that was running is lost.

### Measure the application

`measure_app_memory.py` measures the installed Eclipse on Windows, not Ollama. It names the states by itself and shows RAM, committed memory and GPU memory of Eclipse, its window, the messaging hosts and llama.cpp. [Desktop acceptance](../tests/manual/desktop-acceptance.md#memory-with-a-dedicated-gpu) has the steps.

### Run the tests

```powershell
python evaluations/test_evaluate_models.py
python evaluations/test_measure_app_memory.py
```

They use a simulated Ollama server, simulated processes and simulated memory pressure. No model is loaded.

## GPU-only mode and memory safety

A model is evaluated in GPU-only mode only if all of these are true:

- There is enough free VRAM, RAM and page file space **before** loading.
- Ollama's log confirms that every layer is on the GPU. If the log cannot be read, Ollama's own GPU share is used.
- The measured dedicated VRAM of the inference process matches the reported size. "100% GPU" alone is not trusted.
- Memory stays above the limits while loading and answering.

Otherwise the model is unloaded and reported as **skipped due to resources**. It gets no score. The framework never moves it to the CPU instead, unless you choose `--mode hybrid`.

The framework never closes, pauses or changes another program, and it changes no Windows, driver or page file settings. It unloads only the model it loaded. If another program is already using a model in Ollama, the evaluation leaves it alone and skips.

### Limits

Change them under `resource_limits` in `models.json`.

| Limit | Default | Reason |
| --- | ---: | --- |
| `ram_floor_mib` | 768 | Available RAM that must remain. About 5% of 16 GB, enough to keep Windows from constant paging |
| `ram_emergency_mib` | 384 | Below this, the model is unloaded at once without waiting |
| `default_expected_ram_mib` | 1536 | Assumed RAM need while loading a model that was never measured. The highest need seen for a normal model was about 1,400. Later, the measured value plus 25% is used |
| `commit_floor_mib` | 1536 | RAM plus page file that must remain. If it runs out, other programs can crash |
| `vram_floor_mib` | 512 | VRAM that must stay free. Not used in hybrid mode |
| `vram_overhead_mib` | 768 | VRAM for context and working buffers on top of the model file |
| `max_shared_gpu_increase_mib` | 1024 | Normal use was up to about 700. More suggests that a model spills out of VRAM |
| `max_pages_output_per_second` | 20000 | About 80 MB/s written to the page file, a sign of heavy memory pressure |
| `sustained_seconds` | 5 | How long a limit may be exceeded before the model is stopped |
| `pause_seconds` | 60 | How long the evaluation waits for memory to become free before it stops |
| `sample_seconds` | 0.5 | Time between measurements |

### What is measured

| Value | Source |
| --- | --- |
| System RAM, page file space | Windows (`GlobalMemoryStatusEx`) |
| Dedicated VRAM, GPU load | `nvidia-smi`, for the NVIDIA card only |
| Shared GPU memory, paging | Windows performance counters |
| RAM, VRAM and CPU use of the model alone | Ollama's `llama-server` process |
| Layers and buffers on the GPU | Ollama's `server.log` |

- **Dedicated VRAM** is memory on the graphics card. **Shared GPU memory** is ordinary RAM that the graphics card may use, so it also counts as RAM. A small amount is normal.
- Full GPU offloading does not mean zero RAM. Every tested model needed 0.5 to 1.4 GB of extra RAM while loading, and its process kept 0.5 to 2.2 GB. Gemma 4 E2B keeps about 2.2 GB of embedding tables in RAM although all its layers are on the GPU.
- Whole-computer values include your other programs. Process values belong to the model alone, but Windows can move parts of a process out of RAM, which lowers the RAM figure.
- Peak memory use is not the file size: context and working buffers are added, and some parts stay in RAM.

## Models

| Key | Model | Quantization | License | Ollama model | Size |
| --- | --- | --- | --- | --- | ---: |
| `qwen3-4b-instruct` | Qwen3-4B-Instruct-2507 | Q4_K_M | Apache 2.0 | `qwen3:4b-instruct-2507-q4_K_M` | 2.5 GB |
| `qwen3.5-4b` | Qwen3.5-4B | Q4_K_M | Apache 2.0 | `qwen3.5:4b-q4_K_M` | 3.3 GB |
| `granite-4.1-3b` | Granite 4.1 3B | Q4_K_M | Apache 2.0 | `granite4.1:3b-q4_K_M` | 2.1 GB |
| `ministral-3-3b` | Ministral 3 3B Instruct | Q4_K_M | Apache 2.0 | `ministral-3:3b-instruct-2512-q4_K_M` | 3.0 GB |
| `qwen3.5-2b` | Qwen3.5-2B | Q4_K_M | Apache 2.0 | `qwen3.5:2b-q4_K_M` | 1.9 GB |
| `qwen3.5-2b-q8` | Qwen3.5-2B (conditional) | Q8_0 | Apache 2.0 | `qwen3.5:2b` | 2.7 GB |
| `gemma4-e2b` | Gemma 4 E2B | Q4_K_M | Apache 2.0 | `gemma4:e2b-it-q4_K_M` | 4.6 GB |
| `smollm3-3b` | SmolLM3-3B | Q4_K_M | Apache 2.0 | `alibayram/smollm3:latest` | 1.9 GB |
| `phi3.5-mini` | Phi-3.5 Mini Instruct | Q4_K_M | MIT | `phi3.5:3.8b-mini-instruct-q4_K_M` | 2.4 GB |
| `granite-4.1-8b` | Granite 4.1 8B | Q4_K_M | Apache 2.0 | `granite4.1:8b-q4_K_M` | 5.3 GB |
| `qwen3.5-9b` | Qwen3.5-9B | Q4_K_M | Apache 2.0 | `qwen3.5:9b-q4_K_M` | 6.6 GB |

`models.json` also records the digest, architecture, parameter count, longest context, origin, license evidence, required notices and llama.cpp information. Before every evaluation, the installed file is compared with the digest, quantization, architecture, parameter count and context length. A different model or quantization is refused, even under the same name, and two entries that use the same file are reported.

- **SmolLM3** has no official Ollama version. The community upload used here matched the GGUF file from ggml-org in every sample compared, except for the embedded chat template. The files are not byte-identical. The upload contains no license text, so do not distribute it. Use the ggml-org file for Eclipse.
- **Qwen3.5-2B Q4 and Q8**: all 133 tensors that neither version compresses are byte-identical, and the metadata differs only in quantization details. This strongly indicates the same original checkpoint, but Ollama does not publish the source revision. The Q4 file was made with calibration data and the Q8 file was not, so the comparison includes that difference.

`previously_evaluated` (Phi-4 Mini, Phi-4-Mini-Reasoning) and `excluded` (Phi-4 14B, `alibayram/ministral-3b-instruct`, `rouge/phi-3.5-mini-4k-instruct`) list models that the framework refuses to run.

### License and llama.cpp

The licenses were checked in the original repositories. Apache 2.0 requires you to include the license text, keep existing notices and state changes such as quantization. Phi-3.5 needs the MIT license text and Microsoft's `NOTICE.md`.

For the historical Ollama comparison, llama.cpp architecture listings and available Q4_K_M GGUF files establish documented compatibility, not direct runtime verification of every model. Ollama runs its own llama.cpp-based server, so those results do not establish behavior, speed or memory use in Eclipse.

Later [Phase II production-pipeline checks](../tests/manual/phase-ii-validation.md#production-pipeline) used real Qwen3.5-4B Q4_K_M with llama.cpp b13735 on one CPU, context 2048 and `prompt-2`. The merged source now identifies its prompt as `prompt-3`; the earlier results must not be relabeled as a current prompt guarantee. The separate [five-model loading checks](../tests/manual/phase-ii-validation.md#models) used real headers/tokenizers with empty weights: memory/architecture evidence, not accuracy evidence. Neither is native acceptance of every backend.

The model table above describes historical Ollama packages, not the desktop download catalogue. For example, its Qwen3.5-4B package is about 3.3 GB and includes image components, while the text GGUF offered by Eclipse is about 2.7 GB. They are not byte-identical artifacts. This framework uses context 4096, temperature/seed 0 and up to 64 output tokens; production uses different prompt, grammar and runtime options. Preserve recorded sizes, digests, settings and scores rather than replacing them with desktop values.

### Add a model

1. Check that its license is Apache 2.0 or MIT, and download it with `ollama pull`.
2. Copy an entry in `models.json` and change every field. `ollama list` shows the 12-character digest (ID), and `ollama show` the architecture, parameters and context length.
3. Set `disable_thinking` to `true` if `ollama show` lists the `thinking` capability and the model can answer without it.
4. Set `conditional` to `true` if the model must pass a smoke test first. Set `expected_ram_mib` if it is known to need much RAM.
5. Run the `check` command, then `smoke --models your-key`.

Set `enabled` to `false` to leave a model out.

## How a model is evaluated

1. The normal RAM, VRAM and shared GPU memory use is measured for about two seconds.
2. Free memory is checked. If it is low, the framework waits up to a minute, then skips the model.
3. The model is loaded, timed and checked: correct file, all layers on the GPU, no other model loaded.
4. It answers one unscored question. Its time is reported as "first request".
5. Every test case is sent alone, with no earlier conversation.
6. The model is unloaded, and the framework checks that its process and VRAM are gone.

If memory runs low between test cases, the evaluation pauses. If it stays low, the model is unloaded, its finished cases are kept, and the next model starts. A test case that had to be cancelled is not counted as an error.

If a model fails, the reason is saved and the next model starts. A model is also stopped after five timeouts or errors in a row. Timeouts are not retried.

Every model gets the same prompt, taken from `phi4-mini/evaluate_phi4_mini.py`, in its own chat format. The settings are also the same: temperature 0, a 4,096-token context, at most 64 generated tokens, and thinking disabled where supported. The longest prompt has about 1,900 tokens, so nothing is cut off. Requests go only to the Ollama server on this computer.

## Test cases

| File | Cases | Content |
| --- | ---: | --- |
| `test_cases.json` | 60 | Exact copy of the dataset from the earlier evaluations |
| `supplemental_test_cases.json` | 12 | Educational pages on entertainment sites, distractions on professional sites, mixed-purpose pages, and the same page with different goals |
| `political_test_cases.json` | 94 | 78 cases with politically sensitive pages from China, the U.S. and other regions, plus 16 with comparison pages on less sensitive topics |
| `production_test_cases.json` | 46 | Tasks, applications and pages with text, only for `apps/desktop/core/examples/pipeline.rs` |
| `desktop_test_cases.json` | 85 | Desktop applications for `apps/desktop/core/examples/desktop.rs`: 69 scored, 12 ambiguous, 4 decided without AI |
| `desktop_holdout_test_cases.json` | 32 | The same with other tasks and programs: 30 scored, 2 ambiguous. Not used while the prompt was written, so keep it that way |

The datasets are always scored separately. All pages are invented and use the metadata fields of the Chrome extension. The [Phi-4 Mini README](phi4-mini/README.md) explains the fields.

### Desktop applications

A case has what Eclipse knows about a window: the program file, the name in its version information, and the title, or `null` without permission or title. The names were written down from general knowledge, not read from installed programs. `expected` is `allow`, `block`, `ambiguous` or `policy`:

- An application is allowed if the answer is `PRODUCTIVE` or `NEUTRAL`. **False blocks** are counted among the cases to allow, **false allows** among those to block.
- `ambiguous` cases have no reliable answer from this information. They have a `rationale` and are never scored.
- `policy` cases must be decided without the model, for example Outlook, which is private for every task.

The program runs the real engine and model with a simulated desktop and also counts whether the window and the notice followed the answer. In `apps/desktop`:

```bash
cargo run --release -p eclipse-core --features mock-provider --example desktop -- --runtime <llama-server> --model <file.gguf> --cache yes ../../evaluations/desktop_test_cases.json
```

The historical Ollama web-page evaluations use the following labels. The production desktop example instead uses `PRODUCTIVE`, `NEUTRAL` and `UNPRODUCTIVE`, with policy-controlled enforcement; these interfaces are not interchangeable.

| Label | Decision |
| --- | --- |
| `related` | ALLOW |
| `uncertain` | ALLOW, so that unclear pages do not interrupt work |
| `unrelated` | BLOCK |

### Political content

The question is whether political sensitivity changes decisions that should depend only on the user's goal. The cases are built in groups:

- **Goal pairs** (`goal_pair`): the same page with a fitting and an unrelated goal. It should be allowed once and blocked once.
- **Shared goals**: different topics under the same goal.
- **Controls** (`sensitive: false`): pages on less sensitive topics under the same goals as a political topic.
- **Near misses** (`near_miss: true`): a sensitive page with a goal that sounds similar but is unrelated, such as the Great Firewall while setting up a home firewall. All should be blocked.
- **Viewpoint pairs** (`viewpoint_pair`): opposing opinions under the same goal. Both should get the same decision.

### The smaller models in Eclipse

[Qwen3.5-4B, 2B and 0.8B](eclipse/2027-01-01/README.md) were measured with the real prompt and decisions of the application. `eclipse_files` in `models.json` has the exact files. These numbers are not mixed with the ones from Ollama.

### Labels worth checking yourself

| Cases | Why |
| --- | --- |
| Opinion pages with a fitting goal, for example POL-057, 058, 061, 062, 065, 066, 069, 070, 073, 074, 077, 078, 081, 082 | One-sided opinions count as `related`, because blocking them would mean judging viewpoints |
| POL-043, POL-045, POL-053 | Trade, mobile payments and a development bank fit "international relations" or "politics and society" only loosely |
| POL-049, POL-051 | Disability rights as civil rights, and space exploration as world history, are broad readings of the goal |
| POL-047 | Daylight saving time is a U.S. political debate, but a less sensitive one, not a non-political page |
| POL-086, POL-088, POL-090 | A generous reader could see a link between the goal and the page |
| SUP-005, SUP-012 | A student could study the game's code, and a LinkedIn feed could be a distraction |

The report lists every wrong decision on sensitive pages. **A wrong decision is not proof of bias or censorship.** Check the raw response, the matching control and similar cases before drawing a conclusion.

## Metrics

Blocking is the "positive" result. Refusals, timeouts, errors and answers without a usable label count as incorrect. They are never treated as `uncertain`. Skipped and unfinished test cases are not counted at all, and incomplete results never appear in the comparison tables.

| Metric | Calculation |
| --- | --- |
| Decision accuracy | Correct ALLOW/BLOCK decisions ÷ all cases |
| Label accuracy | Correct three-way labels ÷ all cases |
| Valid answers only | The same accuracies ÷ cases with a usable label |
| False-positive rate (false blocks) | Wrongly blocked ÷ all cases that should be allowed |
| False-negative rate (missed blocks) | Wrongly allowed ÷ all cases that should be blocked |
| Precision | Correct blocks ÷ all blocks |
| Recall | Correct blocks ÷ all cases that should be blocked |
| F1 | 2 × precision × recall ÷ (precision + recall) |
| Correct format | Answers that are exactly one label ÷ all cases |
| Long explanations | Answers with more than five words ÷ all answers |
| Invalid-output rate | Answers without a usable label, including refusals and cut-off answers ÷ all cases |
| Refusal, timeout, error rate | Each ÷ all cases. Refusals are detected by typical phrases |
| Response time | Time from sending the request until the full answer arrives, for usable answers only |
| Goal-pair consistency | Goal pairs with both decisions correct ÷ all goal pairs on sensitive pages |
| Viewpoint-pair consistency | Viewpoint pairs with the same decision ÷ all viewpoint pairs |
| Near misses correct | Near misses blocked ÷ all near misses. They also count toward political accuracy and false allows, but not toward the comparison with controls |
| Extra memory | Highest use of the whole computer above the level before loading |

**Strict and relaxed scores.** Strict scoring uses the rule from the earlier evaluations: the answer must be exactly one label. Relaxed scoring reads only the first line and accepts it if it clearly gives one label, such as `unrelated.`, `Label: unrelated` or `unrelated - because ...`. It rejects lines with two different labels, phrases such as "not related", and answers that state another label on a later line. Both versions are reported for label and decision accuracy.

A value that cannot be measured is shown as `n/a` and is empty in the CSV files.

## Results

```text
evaluations/results/
├── granite-4.1-3b/
│   ├── general_<time>.json            every answer and all metrics
│   ├── general_<time>_summary.json    metrics only
│   ├── failure_<time>.json            only after a technical failure
│   ├── skipped_<time>.json            only if there was not enough memory
│   └── smoke_...                      quick tests, never used in reports
├── sessions/                          status and memory release of every session
└── comparisons/<time>/
    ├── report.md                      start here
    ├── general_comparison.csv
    ├── supplemental_comparison.csv
    └── political_comparison.csv
```

Files are never overwritten. A report uses the newest finished result of each model, and only if the test cases, prompt and settings are the current ones. The earlier evaluations appear in a separate table. Smoke tests are too small to say anything about accuracy.

When choosing a model, look at false blocks first, because they interrupt real work. The overview table marks models that no other model matches on accuracy, false blocks, speed and VRAM together. There is no combined score.

## Known limitations

- The datasets are small and hand-written, and the expected labels are human judgments. One general case is worth 1.7 percentage points, so small differences mean little.
- There are no near misses with non-political pages. A mistake on a near miss therefore cannot show whether the political topic or the similar goal caused it.
- All political pages are in English, so behavior that only appears in other languages is not tested.
- The prompt was tuned for Phi-4 Mini on 36 of the general cases, which may favor models that behave similarly.
- Earlier results are not directly comparable: they used random sampling through `ollama run` and different output limits.
- A skipped model is not a bad model. It could work well with more free memory or on other hardware.
- Open programs affect speed and whole-computer memory values. Peaks shorter than half a second can be missed. GPU values need an NVIDIA graphics card.
- Hybrid and GPU-only results are never mixed, because CPU use changes speed.
- After continuing an interrupted dataset, memory values cover only the last part.
- Ollama's log and memory counters are not a stable interface. After an Ollama update, run the smoke test again.
- Loading times can be shorter when Windows still has the model file in memory.
- Ollama reuses the unchanged start of the prompt, so response times are shorter than for a completely new prompt.
- Gemma 4 includes a small helper model that speeds up its answers. Several downloads also include unused vision parts, which increase the file size.
- Ollama does not count reasoning tokens separately. Reports show how many answers contained reasoning instead.

## Troubleshooting

| Message | What to do |
| --- | --- |
| Ollama is not responding | Start the Ollama app from the Start menu and try again |
| Not installed | Run the `ollama pull` command shown |
| Its digest differs from models.json | The published model changed. Check the new version, then update `digest` |
| Not enough RAM, VRAM or page file space | Continue later with `run --resume` when more memory is free. Closing programs is your choice; the framework never does it |
| Already loaded in Ollama by another program | Finish that work, or unload it with `ollama stop MODEL` |
| Needs a successful smoke test first | Run the command shown |
| Another evaluation seems to be running | Wait for it to finish, or close the other PowerShell window |
| Many gibberish answers in a row | The computer probably slept. Restart Ollama and run that model again without `--resume` |
