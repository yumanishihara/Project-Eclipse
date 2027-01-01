# Phi-4-Mini-Reasoning Evaluation

This benchmark tests whether Microsoft Phi-4-Mini-Reasoning is better than [Phi-4 Mini](../phi4-mini/README.md) at deciding whether a web page is `related`, `unrelated` or `uncertain` for a user's assignment. It runs entirely on your computer and is separate from the Chrome extension.

Both models get the same test cases, examples and scoring. The script imports these from `../phi4-mini/evaluate_phi4_mini.py`, so keep that folder. It only reads the original files and never changes them.

## Setup (Windows)

You need Python 3.9 or newer. No Python packages are required.

1. Install Ollama from <https://ollama.com/download>, then open a new PowerShell window and verify it:

   ```powershell
   ollama --version
   ```

2. Download the model (about 3.2 GB, needed once):

   ```powershell
   ollama pull phi4-mini-reasoning
   ```

3. Check that `phi4-mini-reasoning` is listed:

   ```powershell
   ollama list
   ```

## Run the benchmark

From the `Project-Eclipse` folder:

```powershell
python evaluations/phi4-mini-reasoning/evaluate_phi4_mini_reasoning.py
```

The model writes out its reasoning before every answer, so a full run can take 15 minutes or more. Avoid using other demanding programs meanwhile, because they affect the response times.

Keep the computer plugged in and the lid open. The script stops Windows from sleeping when idle, but closing the lid or choosing Sleep still interrupts it. Sleep can corrupt the loaded model, which makes all later answers invalid.

Press `Ctrl+C` to stop early; completed test cases are still saved.

| Option | Purpose |
| --- | --- |
| `--timeout 600` | Change the longest wait for each answer, reasoning included. The default is 300 seconds. |
| `--compare` | Compare results that are already saved, without running the model. |
| `--check` | Validate the dataset without running the model. |

A test case that reaches the timeout is recorded as an execution error, and the benchmark continues.

## How reasoning output is handled

Ollama prints this model's reasoning and answer together:

```
<think>
... reasoning, which may mention any label ...
</think>

Classification: related
```

The script ignores everything up to the last `</think>` and only reads the text after it. It accepts a line such as `Classification: related` or `Answer: related`, or an answer that is just the label. Capital letters, bold formatting, a final period and extra explanation are tolerated.

The response is recorded as invalid if:

- the reasoning never finishes, or nothing follows it;
- there is no line giving exactly one permitted label;
- the final lines name different labels.

The quality of the reasoning is not scored. The full text is saved in the result file so that you can read it.

## Differences from the original evaluation

| | Phi-4 Mini | Phi-4-Mini-Reasoning |
| --- | --- | --- |
| Last rule in the prompt | "Reply with one word only: related, unrelated or uncertain. No punctuation or explanation." | "Think first if you need to. After your reasoning, reply with exactly one line and no explanation, in this format: Classification: &lt;related, unrelated or uncertain&gt;" |
| Reading the answer | The whole response must be the label | Only the text after the reasoning is read |
| Default timeout | 120 seconds | 300 seconds |
| Built-in system message | None | "Your name is Phi, an AI math expert developed by Microsoft." |

The rest of the prompt, the six examples, the dataset and the scoring are identical. Ollama's default settings are used for both, because `ollama run` cannot set the temperature.

## Understand the results

| Result | How to read it |
| --- | --- |
| Overall accuracy | Share of all test cases answered correctly. Invalid responses and errors count as incorrect for both models. |
| Accuracy per category | Shows whether the model is weak at one label. |
| Confusion matrix | Rows are the expected label, columns are the model's answer. |
| Average, median and maximum response time | Total time per test case, reasoning included. Loading the model and execution errors, such as timeouts, are excluded. |
| Invalid responses | No clear final label, as described above. |
| Related pages classified as unrelated | The most harmful mistake: Eclipse could block productive browsing. |

## Compare with Phi-4 Mini

This is a historical Ollama comparison, not a production Eclipse performance claim. Preserve existing results, prompts and provenance; model/runtime/hardware fields absent from older Mini records remain unknown. Use synthetic cases only for separately authorized experiments.

A comparison is printed after every complete run. To repeat it without running the model:

```powershell
python evaluations/phi4-mini-reasoning/evaluate_phi4_mini_reasoning.py --compare
```

- Every complete saved run of each model is used if it has the same test cases and current prompt. Other files are listed as skipped.
- Metrics are averages over those runs. In the test case lists, a case counts as correct if it was correct in more than half of a model's runs.
- Answers vary between runs, so small differences may be chance. One test case is worth 1.7 percentage points of overall accuracy.
- Response times can only be compared fairly between runs on the same computer.

`test_cases.json` must stay an exact copy of the original dataset. If the two differ, the script warns you and does not compare the models.

## Where results are stored

Files are saved in the `results` folder next to the script, and existing files are never overwritten:

- `results_<date>_<time>.json`: every answer with its reasoning, the metrics, the prompt, and the configuration (model digest, quantization, Ollama version, context size and hardware).
- `comparison_<date>_<time>.json`: the comparison and the names of the result files it used.

## Troubleshooting

| Message | What to do |
| --- | --- |
| Ollama was not found | Install Ollama, then reopen PowerShell. |
| The model phi4-mini-reasoning is not downloaded | Run `ollama pull phi4-mini-reasoning`. |
| Ollama did not respond, or could not connect | Start the Ollama app from the Start menu, wait a few seconds and try again. |
| No answer within ... seconds (timeout) | Close other large programs, or raise the limit with `--timeout 600`. |
| Many invalid or gibberish answers in a row | The computer may have slept. Run `ollama stop phi4-mini-reasoning` to unload it. Preserve the suspect result and record why it is unsuitable for comparison; the existing automatic comparison may still include a matching complete file. Do not treat its aggregate as valid without reviewing the inputs. A new run needs a new result file. |
| Reasoning never finished, or no valid final classification | Usually very long reasoning that outgrew the context space (4,096 tokens in our run, shared by prompt and reasoning). The model can then forget the question. An occasional case is normal and counts as invalid. |
| The original evaluation script was not found | Restore the `evaluations/phi4-mini` folder. |
| No comparison | Follow the instruction shown: run the missing benchmark, or restore the matching dataset. |
