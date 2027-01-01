# Phi-4 Mini Evaluation

This benchmark measures how well Microsoft Phi-4 Mini decides whether a web page is relevant to a user's assignment. It runs entirely on your computer and is separate from the Chrome extension.

For each test case the model answers with one label:

| Label | Meaning |
| --- | --- |
| `related` | The page reasonably contributes to the assignment. |
| `unrelated` | The page does not reasonably contribute to the assignment. |
| `uncertain` | There is too little information to decide reliably. |

## Setup (Windows)

You need Python 3.9 or newer. No Python packages are required.

1. Install Ollama from <https://ollama.com/download>, then open a new PowerShell window and verify it:

   ```powershell
   ollama --version
   ```

2. Download Phi-4 Mini (about 2.5 GB, needed once):

   ```powershell
   ollama pull phi4-mini
   ```

3. Check that `phi4-mini` is listed:

   ```powershell
   ollama list
   ```

## Run the benchmark

From the `Project-Eclipse` folder:

```powershell
python evaluations/phi4-mini/evaluate_phi4_mini.py
```

Press `Ctrl+C` to stop early; completed test cases are still saved.

| Option | Purpose |
| --- | --- |
| `--check` | Validate `test_cases.json` without running the model. |
| `--timeout 60` | Change the longest wait for each answer. The default is 120 seconds. |

## Add or change test cases

Edit `test_cases.json`. Each test case looks like this:

```json
{
  "id": "TC-61",
  "assignment": "Design a bipedal robot.",
  "metadata": {
    "url": "https://www.google.com/search",
    "title": "robot knee joint design - Google Search",
    "metaDescription": null,
    "headings": ["Knee actuator design for legged robots"],
    "searchQuery": "robot knee joint design",
    "searchProvider": "Google",
    "capturedAt": "2026-01-15T12:00:00.000Z"
  },
  "expected": "related",
  "notes": "Optional comment for people. It is never sent to the model."
}
```

- Give every test case a unique `id`, and separate test cases with commas.
- `expected` must be `related`, `unrelated` or `uncertain`. It is never sent to the model.
- `metadata` uses the historical extension snapshot format, not the complete current production assessment contract. `capturedAt` is retained for that historical format but is not sent to the model.
- For missing information, use `""` for `title`, `[]` for `headings`, and `null` for the other fields. A field left out entirely is treated as empty, with a warning.
- The extension removes everything after `?` or `#` in a URL. Write `https://www.youtube.com/watch`, not `https://www.youtube.com/watch?v=...`.
- `searchQuery` and `searchProvider` are only set for Google, Bing, DuckDuckGo, Yahoo and YouTube searches.
- Use invented, synthetic page details only, never real browsing content or history, even from public pages.
- Do not reuse the examples in `FEW_SHOT_EXAMPLES` inside the script. The model sees those answers before every test.

- The labels are deliberately mixed so that they are not grouped together. Insert new cases anywhere; IDs do not need to be in order. Every case runs separately, so order does not influence the answers.
- `notes` starting with `Hard:` mark the harder cases (TC-37 to TC-60).

Afterwards, run the script with `--check` to catch mistakes.

## Change the prompt

The prompt is near the top of `evaluate_phi4_mini.py`: `INSTRUCTIONS`, `FEW_SHOT_EXAMPLES` and `QUESTION`. The six examples contain two for each label, and the script refuses to run if a label has no example.

A prompt adjusted until it passes these test cases may only have learned these test cases. After changing it, also write new cases the prompt was not adjusted for, and judge it by those.

## Understand the results

| Result | How to read it |
| --- | --- |
| Overall accuracy | Share of all test cases answered correctly. Invalid responses and errors count as incorrect. |
| Accuracy per category | Shows whether the model is weak at one label, which overall accuracy can hide. |
| Confusion matrix | Rows are the expected label, columns are the model's answer. Correct answers are on the diagonal. |
| Response time | Time for one complete `ollama run` command. Initial model loading and failed calls are excluded. |
| Invalid responses | The model answered with something other than exactly one label. Only capital letters and surrounding spaces are tolerated. |
| Execution errors | Ollama failed or timed out, so there was no answer. |
| Related pages classified as unrelated | The most harmful mistake: Eclipse could block productive browsing. |

Also check the `uncertain` row. An ambiguous page answered as `unrelated` could be wrongly blocked too.

Detailed results are saved in the `results` folder next to the script, as `results_<date>_<time>.json`. Every run creates a new file. Only compare runs that used the same prompt and test cases; files without a `prompt` entry come from the first version, which had 36 cases. Each file contains the prompt that was used, the summary and, for every test case, the expected label, the model's answer, the raw response, the response time and any error.

These are historical Ollama evaluations, not current Eclipse/llama.cpp acceptance. Older files have less provenance than later evaluation formats; missing model/runtime/hardware fields must remain unknown, not inferred. Preserve existing result files and use new outputs for separately authorized experiments.

## Limitations

- `ollama run` has no temperature option, so the model uses its default randomness and answers can change between runs. Run the benchmark several times before drawing conclusions.
- The dataset is small and hand-written, and the expected labels are human judgments. One test case changes its category's accuracy by about 5 percentage points.
- Response times depend on your hardware.

## Troubleshooting

| Message | What to do |
| --- | --- |
| Ollama was not found | Install Ollama, then reopen PowerShell. |
| The model phi4-mini is not downloaded | Run `ollama pull phi4-mini`. |
| Ollama did not respond, or could not connect | Start the Ollama app from the Start menu, wait a few seconds and try again. |
| No answer within ... seconds (timeout) | Close other large programs, or raise the limit with `--timeout 300`. |
| `test_cases.json` is not valid JSON | Go to the line number shown and look for a missing comma, quote or bracket. |
