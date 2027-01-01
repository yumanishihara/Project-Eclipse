# CPU-only benchmark

Measures how well four local AI models classify web pages **without any GPU**, to find candidates for computers
with 8 GB RAM and no graphics card. The test cases, prompt, examples, label check and scoring are imported from
the [GPU evaluation](../README.md), so the results can be compared.

| Key | Model | File | Quantization |
| --- | --- | --- | --- |
| `qwen3.5-4b` | Qwen3.5-4B | 3.3 GB | Q4_K_M |
| `qwen3-4b-instruct` | Qwen3-4B Instruct 2507 | 2.5 GB | Q4_K_M |
| `ministral-3-3b` | Ministral 3 3B Instruct | 3.0 GB | Q4_K_M |
| `granite-4.1-3b` | Granite 4.1 3B | 2.1 GB | Q4_K_M |

These are the same files as in the GPU evaluation. They are checked by digest before every benchmark.
Nothing is ever downloaded.

## Prerequisites

- Python 3.10 or newer and [Ollama](https://ollama.com/download) with the four models installed.
- Windows 11: no packages and no administrator rights are needed.
- macOS and Linux: from the repository root, `python -m pip install -r evaluations/cpu-only/requirements.txt` installs the additional dependency. Install dependencies only when authorized. These systems have platform-specific code but no recorded native benchmark acceptance.
- Free RAM: the file size plus about 1.5 GiB, so 3.5 GiB (Granite) to 4.6 GiB (Qwen3.5). A model that does not fit is
  skipped with an explanation.

## Run

From the repository folder:

```powershell
python evaluations/cpu-only/evaluate_cpu.py --dry-run    # check the setup and free RAM, load nothing
python evaluations/cpu-only/evaluate_cpu.py --smoke      # 6 cases per model
python evaluations/cpu-only/evaluate_cpu.py              # full benchmark: 3 runs of 166 cases per model
```

| Option | Meaning | Default |
| --- | --- | --- |
| `--models KEY ...` | Only these models | all four |
| `--runs N` | Complete runs per model | 3 (smoke test: 1) |
| `--threads N` | CPU threads for inference | half of the physical cores |
| `--timeout SECONDS` | Longest wait per answer | 120 |
| `--interval SECONDS` | Time between resource measurements | 1 |
| `--min-free-ram MIB` | RAM that must stay available | 768 |
| `--max-cpu PERCENT` | Highest lasting CPU load of the whole computer | 95 |
| `--pause SECONDS` | How long to wait when resources are low | 60 |
| `--resume FOLDER` | Add missing runs to an earlier results folder | |

To compare thread counts, run the benchmark once per value, for example with `--threads 4` and `--threads 6`.
Each result records the number that the engine really used.

Press Ctrl+C to stop. Finished answers are kept, and `--resume` repeats only the runs that were not completed.

## How CPU-only is enforced

Setting "0 GPU layers" is not enough: Ollama then still starts an engine that can see the GPU, and the engine may send
parts of the prompt calculation there. The benchmark therefore starts its **own temporary Ollama server** on a random
local port, with every GPU hidden by environment variables. They apply only to this server. Your normal Ollama app
and its settings are not changed.

After loading and again after every run, all of this must be true, or the model is stopped and marked as failed:

- The engine reports only the device `cpu`, no GPU layers and no GPU buffers.
- The engine uses the requested number of threads.
- Ollama reports no GPU memory for the model.
- No CUDA, Vulkan, ROCm or Metal library is loaded in the processes (if the system allows reading this).
- Windows counts no GPU memory for the processes, on any graphics adapter.

This was checked on Windows with a tiny artificial model. The same check rejected a server that only used "0 GPU layers".

## Safety

- No other program is closed or changed. If a model is loaded in your normal Ollama, it is left alone and
  the benchmark skips its models until you unload it.
- Free RAM and page file space are checked before loading. While running, the benchmark pauses when a limit is exceeded
  and unloads the model if that lasts. It unloads immediately below 384 MiB RAM or 768 MiB RAM plus page file.
- The engine's store for old prompts, which can grow to 8 GB, is switched off in the private server. In the GPU evaluation
  these four models stored at most one prompt there, so the comparison is hardly affected.
- Normal shutdown stops the private server. Crash cleanup uses a Windows job object when setup succeeds; if it fails, the script warns that manual cleanup may be needed. Equivalent crash cleanup is not established on macOS/Linux.
- While the benchmark runs, Windows is asked not to go to sleep by itself. No power setting is changed.

## Results

The committed [2026-12-26 report](results/2026-12-26_11-57-51-630655/report.md) has zero completed runs for all four models because of resource limits. It is resource-skip evidence, not CPU accuracy, a completed CPU/GPU comparison, or proof of operation on an 8 GB computer. It remains unchanged as historical evidence.

Each benchmark creates `results/<time>/` (`smoke_<time>` for smoke tests):

| File | Content |
| --- | --- |
| `report.md` | Tables, comparison with the GPU, 8 GB targets, limitations |
| `summary.json` | Everything, including settings, hardware and proof of CPU-only mode |
| `model_comparison.csv` | One row per model |
| `test_case_results.csv` | Every answer, including warm-up requests |
| `resource_usage.csv` | RAM, CPU, paging, GPU and temperature per model and phase |
| `progress.jsonl` | Every answer, written immediately in case of a crash |

### Reading the metrics

`unrelated` means block. `related` and `uncertain` mean allow.

- **Decision accuracy:** correct block or allow decisions / all answers. **Label accuracy** needs the exact label.
- **False block rate:** wrongly blocked pages / all answers that should be allowed. This is the usual false positive rate.
- **Missed block rate:** wrongly allowed pages / all answers that should be blocked.
- **Invalid:** answers without a usable label. They count as wrong. Timeouts and errors are listed separately.
- **Response time:** the full wait for an answer. **Token speed** describes the engine alone. Ollama keeps the unchanged
  beginning of the prompt in memory, so the first answer after loading is much slower than later ones.
- **Warm-up:** 3 requests after loading. They are saved but not part of the averages. The first one is the cold start.
- **Extra RAM:** compared with about 2 s before loading. For the 2.5 GB target, the larger value of extra system RAM and the
  model processes' own RAM is used.
- **CPU load:** 100% means all logical CPUs. 4 busy threads of 16 are 25%.

`summary.json` lists the denominator of every percentage. Values that cannot be measured are empty or `n/a`, never 0.

## Limitations

- 8 GB computers are not simulated. A model that meets the targets is a promising candidate, not proven to work there.
- Other running programs influence time, CPU load and RAM.
- Temperature is the system's thermal zone, not certainly the CPU core. Some computers do not report it or the CPU power.
- Repeating runs shows how stable the results are. It does not replace more test cases.

## Tests

```powershell
python evaluations/cpu-only/test_evaluate_cpu.py
```

They use a simulated engine, so no model is loaded.
