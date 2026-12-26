"""Benchmark Phi-4-Mini-Reasoning and compare it with Phi-4 Mini.

Prompt, examples, dataset checks, Ollama calls and scoring are imported from
../phi4-mini/evaluate_phi4_mini.py so that both models are tested the same way.
The original evaluation is only read, never changed.

    python evaluate_phi4_mini_reasoning.py            run the benchmark, then compare
    python evaluate_phi4_mini_reasoning.py --compare  compare saved results only
    python evaluate_phi4_mini_reasoning.py --check    validate the dataset only
"""

import argparse
import copy
import ctypes
import importlib.util
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
from datetime import datetime
from pathlib import Path

MODEL = "phi4-mini-reasoning"
DEFAULT_TIMEOUT = 300  # seconds per test case, including the reasoning

BASE_DIR = Path(__file__).resolve().parent
TEST_CASES_FILE = BASE_DIR / "test_cases.json"
RESULTS_DIR = BASE_DIR / "results"
ORIGINAL_DIR = BASE_DIR.parent / "phi4-mini"
ORIGINAL_SCRIPT = ORIGINAL_DIR / "evaluate_phi4_mini.py"

# The only prompt change: the original rule forbids any text except the label,
# which would conflict with letting the model reason first.
ORIGINAL_OUTPUT_RULE = (
    "- Reply with one word only: related, unrelated or uncertain. No punctuation or explanation."
)
REASONING_OUTPUT_RULE = (
    "- Think first if you need to. After your reasoning, reply with exactly one line "
    "and no explanation, in this format:\n"
    "Classification: <related, unrelated or uncertain>"
)


def load_original():
    """Import the Phi-4 Mini evaluation without leaving cache files in its folder."""
    sys.dont_write_bytecode = True
    if not ORIGINAL_SCRIPT.is_file():
        sys.exit(
            "\nThe benchmark could not run.\n"
            f"The original evaluation script was not found: {ORIGINAL_SCRIPT}\n"
            "This benchmark reuses its prompt and scoring. Restore the evaluations/phi4-mini folder."
        )
    spec = importlib.util.spec_from_file_location("evaluate_phi4_mini", ORIGINAL_SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


base = load_original()
SetupError = base.SetupError
LABELS = base.LABELS


def current_prompt():
    """The prompt in the form stored in result files."""
    return {
        "instructions": base.INSTRUCTIONS,
        "question": base.QUESTION,
        "examples": [
            {"assignment": assignment, "metadata": metadata, "expected": label}
            for assignment, metadata, label in base.FEW_SHOT_EXAMPLES
        ],
    }


ORIGINAL_MODEL = base.MODEL
ORIGINAL_PROMPT = copy.deepcopy(current_prompt())


def use_reasoning_model():
    """Point the imported functions at the reasoning model (in memory only)."""
    if base.INSTRUCTIONS.count(ORIGINAL_OUTPUT_RULE) != 1:
        raise SetupError(
            "The output rule in the original prompt has changed, so it cannot be adapted.\n"
            f"Update ORIGINAL_OUTPUT_RULE in {Path(__file__).name} to match {ORIGINAL_SCRIPT.name}."
        )
    base.INSTRUCTIONS = base.INSTRUCTIONS.replace(ORIGINAL_OUTPUT_RULE, REASONING_OUTPUT_RULE)
    base.MODEL = MODEL


# --- Reasoning output -------------------------------------------------------

LABEL_PATTERN = "|".join(LABELS)
# A whole line such as "Classification: related" or "**Answer:** related."
FINAL_LINE = re.compile(
    rf"^[\s*_#>`-]*(?:final\s+)?(?:classification|answer)[\s*_`]*:[\s*_`]*({LABEL_PATTERN})[\s*_`.]*$",
    re.IGNORECASE | re.MULTILINE,
)
BARE_LABEL = re.compile(rf"[\s*_`]*({LABEL_PATTERN})[\s*_`.]*", re.IGNORECASE)


def extract_classification(response):
    """Return (label, final_answer, problem). Reasoning text is never searched for labels.

    Ollama prints this model's reasoning as <think>...</think>, followed by the answer.
    """
    if not response.strip():
        return None, "", "Empty response"
    if "</think>" in response:
        answer = response.rsplit("</think>", 1)[1].strip()
    elif "<think>" in response:
        return None, "", "Reasoning never finished, so there is no final answer"
    else:
        answer = response.strip()
    if not answer:
        return None, "", "Reasoning finished without a final answer"

    labels = {label.lower() for label in FINAL_LINE.findall(answer)}
    if not labels:
        bare = BARE_LABEL.fullmatch(answer)
        labels = {bare.group(1).lower()} if bare else set()
    if len(labels) == 1:
        return labels.pop(), answer, None
    if labels:
        return None, answer, f"Ambiguous final answer: {', '.join(sorted(labels))}"
    return None, answer, "No valid final classification after the reasoning"


# --- Evaluation -------------------------------------------------------------


def evaluate_case(ollama, case, timeout):
    prompt = base.build_prompt(case["assignment"], case["metadata"])
    response, error, seconds = base.ask_model(ollama, prompt, timeout)
    label, answer = None, None
    outcome = "error"
    if response is not None:
        label, answer, error = extract_classification(response)
        outcome = label or "invalid"
    return {
        "id": case["id"],
        "assignment": case["assignment"],
        "title": case["metadata"]["title"],
        "expected": case["expected"],
        "predicted": label,
        "outcome": outcome,
        "correct": label == case["expected"],
        "response_seconds": round(seconds, 3),
        "final_answer": answer,
        "raw_response": response,
        "error": error,
        "input_warnings": case["warnings"],
    }


def summarize(results):
    summary = base.summarize(results)
    times = [r["response_seconds"] for r in results if r["outcome"] != "error"]
    summary["median_response_seconds"] = round(statistics.median(times), 3) if times else None
    return summary


def print_summary(summary, results):
    # Show the final answer, not the start of the reasoning, for invalid responses.
    base.print_summary(summary, [{**r, "raw_response": r["final_answer"]} for r in results])
    median, slowest = summary["median_response_seconds"], summary["slowest_response_seconds"]
    print("\nResponse time including reasoning:")
    if median is None:
        print("  n/a")
    else:
        print(f"  median {median:.2f} s, maximum {slowest:.2f} s")


# --- Configuration ----------------------------------------------------------


def command_output(arguments):
    """Output of an informational command, or None if it is unavailable."""
    try:
        completed = subprocess.run(
            arguments, capture_output=True, encoding="utf-8", errors="replace", timeout=30
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    return completed.stdout.strip() if completed.returncode == 0 else None


def table_row(text, model):
    """Find a model's row in "ollama list" or "ollama ps" as {column: value}."""
    lines = (text or "").splitlines()
    for line in lines[1:]:
        values = re.split(r"\s{2,}", line.strip())
        if values[0] in (model, f"{model}:latest"):
            return dict(zip(re.split(r"\s{2,}", lines[0].strip()), values))
    return {}


def model_details(ollama, model):
    shown = command_output([ollama, "show", model]) or ""

    def field(name):
        found = re.search(rf"^\s*{name}\s{{2,}}(\S.*?)\s*$", shown, re.MULTILINE)
        return found.group(1) if found else None

    return {
        "model": model,
        "digest": table_row(command_output([ollama, "list"]), model).get("ID"),
        "parameters": field("parameters"),
        "quantization": field("quantization"),
        "custom_inference_parameters": command_output([ollama, "show", model, "--parameters"])
        or "none set in the model",
    }


def describe_configuration(ollama):
    """Call this while the model is loaded: "ollama ps" only lists loaded models."""
    loaded = table_row(command_output([ollama, "ps"]), MODEL)
    gpu = command_output(
        ["nvidia-smi", "--query-gpu=name,memory.total,driver_version", "--format=csv,noheader"]
    )
    return {
        "evaluated_model": model_details(ollama, MODEL),
        # The original results do not record this, so it describes today's installation.
        "original_model_as_installed_now": model_details(ollama, ORIGINAL_MODEL),
        "ollama_version": command_output([ollama, "--version"]),
        "context_tokens": loaded.get("CONTEXT"),
        "processor": loaded.get("PROCESSOR"),
        "sampling": "Ollama defaults; the ollama run command has no temperature or seed option",
        "operating_system": platform.platform(),
        "cpu": platform.processor() or None,
        "cpu_threads": os.cpu_count(),
        "gpu": gpu,
    }


# --- Dataset and saved runs -------------------------------------------------


def dataset_matches_original(cases):
    """True or False, or None if the original dataset cannot be read."""
    try:
        return cases == base.load_test_cases(base.TEST_CASES_FILE)
    except SetupError as problem:
        print(f"Warning: the original dataset could not be compared. {problem}")
        return None


def matching_runs(folder, cases, prompt):
    """Load complete runs that used these exact test cases and this exact prompt."""
    runs, skipped = [], []
    wanted = [(c["id"], c["assignment"], c["metadata"]["title"], c["expected"]) for c in cases]
    for path in sorted(folder.glob("results_*.json")):
        try:
            report = json.loads(path.read_text(encoding="utf-8"))
            tested = [
                (r["id"], r["assignment"], r["title"], r["expected"]) for r in report["results"]
            ]
            if report["completed"] and tested == wanted and report.get("prompt") == prompt:
                runs.append((path.name, report))
            else:
                skipped.append(path.name)
        except (OSError, ValueError, KeyError, TypeError):
            skipped.append(path.name)
    return runs, skipped


def average(values):
    known = [value for value in values if value is not None]
    return sum(known) / len(known) if known else None


def group_metrics(runs):
    """Average the metrics of several runs of one model."""
    summaries = [report["summary"] for _, report in runs]
    return {
        "runs": len(runs),
        "accuracy": average([s["accuracy"] for s in summaries]),
        "accuracy_by_category": {
            label: average([s["accuracy_by_category"][label]["accuracy"] for s in summaries])
            for label in LABELS
        },
        "incorrect": average([s["total"] - s["correct"] for s in summaries]),
        "related_classified_as_unrelated": average(
            [len(s["related_classified_as_unrelated"]) for s in summaries]
        ),
        "uncertain_classified_as_unrelated": average(
            [s["confusion_matrix"]["uncertain"]["unrelated"] for s in summaries]
        ),
        "average_response_seconds": average([s["average_response_seconds"] for s in summaries]),
        "invalid_response_rate": average([s["invalid_responses"] / s["total"] for s in summaries]),
        "execution_error_rate": average([s["execution_errors"] / s["total"] for s in summaries]),
    }


def usually_correct(runs):
    """IDs answered correctly in more than half of the runs."""
    counts = {}
    for _, report in runs:
        for result in report["results"]:
            counts[result["id"]] = counts.get(result["id"], 0) + result["correct"]
    return {case_id for case_id, count in counts.items() if count * 2 > len(runs)}


def build_comparison(cases, original_runs, reasoning_runs):
    original, reasoning = group_metrics(original_runs), group_metrics(reasoning_runs)
    old_correct, new_correct = usually_correct(original_runs), usually_correct(reasoning_runs)
    old_time = original["average_response_seconds"]
    new_time = reasoning["average_response_seconds"]
    ids = [case["id"] for case in cases]
    return {
        "note": (
            "Metrics are averages over the listed runs. For the test case lists, a case counts "
            "as correct if it was correct in more than half of a model's runs."
        ),
        "original_result_files": [name for name, _ in original_runs],
        "reasoning_result_files": [name for name, _ in reasoning_runs],
        "original": original,
        "reasoning": reasoning,
        "accuracy_change_percentage_points": (reasoning["accuracy"] - original["accuracy"]) * 100,
        "response_time_change_percent": (
            (new_time - old_time) / old_time * 100 if new_time and old_time else None
        ),
        "only_reasoning_correct": [i for i in ids if i in new_correct and i not in old_correct],
        "only_original_correct": [i for i in ids if i in old_correct and i not in new_correct],
        "both_incorrect": [i for i in ids if i not in old_correct and i not in new_correct],
    }


def print_comparison(comparison, cases):
    old, new = comparison["original"], comparison["reasoning"]

    def row(name, a, b, style):
        shown = ["n/a" if v is None else style.format(v) for v in (a, b)]
        print(f"{name:<34}{shown[0]:>14}{shown[1]:>22}")

    print("\n=== Comparison with Phi-4 Mini ===")
    print(f"{'':<34}{ORIGINAL_MODEL:>14}{MODEL:>22}")
    row("Runs averaged", old["runs"], new["runs"], "{}")
    row("Overall accuracy", old["accuracy"], new["accuracy"], "{:.1%}")
    for label in LABELS:
        row(f"  {label}", old["accuracy_by_category"][label], new["accuracy_by_category"][label], "{:.1%}")
    row("Incorrect classifications", old["incorrect"], new["incorrect"], "{:.1f}")
    for key, name in (
        ("related_classified_as_unrelated", "Related called unrelated"),
        ("uncertain_classified_as_unrelated", "Uncertain called unrelated"),
    ):
        row(name, old[key], new[key], "{:.1f}")
    row("Average response time (s)", old["average_response_seconds"], new["average_response_seconds"], "{:.2f}")
    row("Invalid response rate", old["invalid_response_rate"], new["invalid_response_rate"], "{:.1%}")
    row("Execution error rate", old["execution_error_rate"], new["execution_error_rate"], "{:.1%}")

    print(f"\nAccuracy change: {comparison['accuracy_change_percentage_points']:+.1f} percentage points")
    change = comparison["response_time_change_percent"]
    print("Response time change: " + ("n/a" if change is None else f"{change:+,.0f}%"))

    by_id = {case["id"]: case for case in cases}
    print("\nPer test case (correct = correct in more than half of a model's runs)")
    for key, heading in (
        ("only_reasoning_correct", f"Only {MODEL} correct"),
        ("only_original_correct", f"Only {ORIGINAL_MODEL} correct"),
        ("both_incorrect", "Both incorrect"),
    ):
        print(f"{heading}: {len(comparison[key])}")
        for case_id in comparison[key]:
            case = by_id[case_id]
            print(f"  {case_id} ({case['expected']}) {case['metadata']['title'] or '(no title)'}")


def save_json(kind, content):
    RESULTS_DIR.mkdir(parents=True, exist_ok=True)
    stamp = datetime.now().strftime("%Y-%m-%d_%H-%M-%S-%f")
    path = RESULTS_DIR / f"{kind}_{stamp}.json"
    # Mode "x" refuses to overwrite an existing file.
    with path.open("x", encoding="utf-8") as file:
        json.dump(content, file, indent=2, ensure_ascii=False)
        file.write("\n")
    return path


def compare(cases, same_dataset):
    """Compare all matching saved runs. Returns False if that is not possible."""
    print("\nLooking for saved results to compare...")
    if same_dataset is not True:
        print("No comparison: both models must be tested on identical test cases.")
        return False
    original_runs, original_skipped = matching_runs(base.RESULTS_DIR, cases, ORIGINAL_PROMPT)
    reasoning_runs, reasoning_skipped = matching_runs(RESULTS_DIR, cases, current_prompt())
    for name, runs, skipped in (
        (ORIGINAL_MODEL, original_runs, original_skipped),
        (MODEL, reasoning_runs, reasoning_skipped),
    ):
        print(f"{name}: {len(runs)} matching run(s), {len(skipped)} skipped.")
        if skipped:
            print("  Skipped (incomplete, unreadable, or a different dataset or prompt): " + ", ".join(skipped))
    if not original_runs:
        print(f"No comparison: run the original benchmark first with: python \"{ORIGINAL_SCRIPT}\"")
        return False
    if not reasoning_runs:
        print(f"No comparison: run this script without --compare to test {MODEL} first.")
        return False
    comparison = build_comparison(cases, original_runs, reasoning_runs)
    print_comparison(comparison, cases)
    print(f"\nComparison saved to: {save_json('comparison', comparison)}")
    return True


# --- Main -------------------------------------------------------------------


def keep_awake():
    """Stop Windows from sleeping when idle until this script exits.

    Sleep can corrupt a model loaded in GPU memory, which then answers with gibberish.
    """
    if sys.platform == "win32":
        continuous, system_required = 0x80000000, 0x00000001
        if ctypes.windll.kernel32.SetThreadExecutionState(ctypes.c_uint(continuous | system_required)):
            return
    print("Warning: could not prevent sleep. Keep the computer awake during the benchmark.")


def run_benchmark(cases, timeout, same_dataset):
    ollama = base.find_ollama()
    base.require_local_ollama()
    try:
        base.check_model(ollama)
    except SetupError as problem:
        # The original message states the download size of the other model.
        raise SetupError(str(problem).replace("about 2.5 GB", "about 3.2 GB")) from None

    keep_awake()
    print(f"Loading {MODEL} (not counted in response times)...")
    _, error, load_seconds = base.ask_model(
        ollama, "Reply with the word ready.", max(base.WARM_UP_TIMEOUT, timeout)
    )
    if error:
        raise SetupError(
            f"{MODEL} could not answer a test message. {error}\n"
            "Restart the Ollama app, close other large programs to free memory, and try again."
        )
    configuration = describe_configuration(ollama)
    print(f"Model ready after {load_seconds:.1f} s. Reasoning can take 10-60 s per test case.\n")

    started_at = datetime.now().astimezone().isoformat(timespec="seconds")
    results = []
    interrupted = False
    try:
        for number, case in enumerate(cases, start=1):
            result = evaluate_case(ollama, case, timeout)
            results.append(result)
            mark = "ok   " if result["correct"] else "WRONG"
            print(
                f"[{number:>2}/{len(cases)}] {mark} {case['id']}: expected {case['expected']}, "
                f"got {result['outcome']} ({result['response_seconds']:.1f} s)",
                flush=True,
            )
    except KeyboardInterrupt:
        interrupted = True
        print("\nStopped early. Results below cover only the completed test cases.")

    summary = summarize(results)
    print_summary(summary, results)
    not_run = [case["id"] for case in cases[len(results):]]
    if not_run:
        print(f"\nNot run: {', '.join(not_run)}")
    path = save_json(
        "results",
        {
            "model": MODEL,
            "started_at": started_at,
            "timeout_seconds": timeout,
            "model_load_seconds": round(load_seconds, 3),
            "configuration": configuration,
            "dataset_identical_to_original": same_dataset,
            "prompt": current_prompt(),
            "completed": not interrupted,
            "not_run_ids": not_run,
            "summary": summary,
            "results": results,
        },
    )
    print(f"\nDetailed results saved to: {path}")
    return interrupted, summary


def main():
    # Keep printing even if the terminal cannot display a character.
    sys.stdout.reconfigure(errors="replace")
    sys.stderr.reconfigure(errors="replace")

    parser = argparse.ArgumentParser(description=f"Benchmark {MODEL} for Project Eclipse.")
    parser.add_argument(
        "--timeout", type=base.positive_seconds, default=DEFAULT_TIMEOUT, metavar="SECONDS",
        help=f"longest wait for each answer, including reasoning (default: {DEFAULT_TIMEOUT})",
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="validate the dataset without running the model")
    mode.add_argument("--compare", action="store_true", help="compare saved results without running the model")
    options = parser.parse_args()

    base.check_examples()
    use_reasoning_model()
    if not TEST_CASES_FILE.is_file():
        raise SetupError(
            f"The test dataset was not found: {TEST_CASES_FILE}\n"
            f"Copy it from: {base.TEST_CASES_FILE}"
        )
    cases = base.load_test_cases(TEST_CASES_FILE)
    counts = ", ".join(f"{sum(c['expected'] == l for c in cases)} {l}" for l in LABELS)
    print(f"Loaded {len(cases)} test cases ({counts}).")
    for case in cases:
        for warning in case["warnings"]:
            print(f"Warning: {case['id']}: {warning}")
    same_dataset = dataset_matches_original(cases)
    if same_dataset:
        print("The dataset is identical to the original Phi-4 Mini dataset.")
    elif same_dataset is False:
        print("Warning: the dataset differs from the original, so the models will not be compared.")

    if options.check:
        print("The dataset is valid. The model was not run.")
        return 0
    if options.compare:
        return 0 if compare(cases, same_dataset) else 1

    interrupted, summary = run_benchmark(cases, options.timeout, same_dataset)
    if interrupted:
        return 130
    compare(cases, same_dataset)
    return 1 if summary["execution_errors"] else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except SetupError as problem:
        print(f"\nThe benchmark could not run.\n{problem}", file=sys.stderr)
        sys.exit(2)
    except KeyboardInterrupt:
        print("\nStopped before any test case was run.", file=sys.stderr)
        sys.exit(130)
    except OSError as problem:
        print(f"\nA file could not be written or read: {problem}", file=sys.stderr)
        sys.exit(2)
