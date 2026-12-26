"""Compare local AI models for Project Eclipse, one model at a time.

    python evaluate_models.py status              what is installed, what is missing
    python evaluate_models.py check               validate models.json and the datasets
    python evaluate_models.py smoke               quick test with the smallest installed model
    python evaluate_models.py run                 evaluate every enabled model on the GPU only
    python evaluate_models.py run --resume        continue an interrupted evaluation
    python evaluate_models.py run --mode hybrid   also allow models that partly run on the CPU
    python evaluate_models.py report              rebuild the comparison from saved results

Only the Python standard library and the Ollama server on this computer are used.
The prompt and the label check come from phi4-mini/evaluate_phi4_mini.py, so that
every model is asked the same question as in the earlier evaluations.

No other program is ever closed, and only models loaded here are unloaded.
"""

import argparse
import contextlib
import csv
import ctypes
import hashlib
import http.client
import importlib.util
import json
import math
import os
import platform
import re
import shutil
import socket
import statistics
import sys
import threading
import time
from datetime import datetime
from pathlib import Path
from urllib.parse import urlsplit

sys.dont_write_bytecode = True
import resource_monitor as rm

BASE_DIR = Path(__file__).resolve().parent
MODELS_FILE = BASE_DIR / "models.json"
RESULTS_DIR = BASE_DIR / "results"
ORIGINAL_SCRIPT = BASE_DIR / "phi4-mini" / "evaluate_phi4_mini.py"
DATASETS = {
    "general": BASE_DIR / "test_cases.json",
    "supplemental": BASE_DIR / "supplemental_test_cases.json",
    "political": BASE_DIR / "political_test_cases.json",
}
# What each --suite choice runs. Every dataset is scored and saved separately.
SUITES = {
    "general": ("general", "supplemental"),
    "political": ("political",),
    "all": ("general", "supplemental", "political"),
}

# Identical for every model. These replace the defaults stored in each model.
OPTIONS = {
    "temperature": 0,
    "seed": 0,
    "top_p": 1,
    "repeat_penalty": 1,
    "presence_penalty": 0,
    "frequency_penalty": 0,
    "num_ctx": 4096,  # the longest prompt is about 1,500 tokens
    "num_predict": 64,  # a label needs under 10; the rest makes refusals readable
}
MODES = ("gpu-only", "hybrid")
KEEP_ALIVE = "5m"  # Ollama unloads the model by itself if this program crashes
SCHEMA = 2  # results with another schema were scored differently and are not reused
DEFAULT_TIMEOUT = 120  # seconds per test case
LOAD_TIMEOUT = 600  # seconds
UNLOAD_TIMEOUT = 60  # seconds
MAX_CONSECUTIVE_FAILURES = 5
MAX_RESTARTS = 2  # how often one test case is repeated after it was stopped by low memory
MIN_FREE_DISK = 2 * 1024**3
SINGLE_RUN_PORT = 47811  # held while evaluating, so two evaluations cannot overlap

ACCEPTED_LICENSES = ("Apache-2.0", "MIT")
MODEL_FIELDS = {
    "key": str, "name": str, "enabled": bool, "parameters": str, "license": str,
    "ollama_tag": str, "digest": str, "quantization": str, "download_bytes": int,
    "source": str, "source_revision": str, "gguf_source": str, "disable_thinking": bool,
    "conditional": bool, "architecture": str, "parameter_count": int, "max_context": int, "provenance": str,
    "license_status": str, "license_evidence": str, "llama_cpp": str,
}


def load_original():
    """Import the first evaluation without leaving cache files in its folder."""
    if not ORIGINAL_SCRIPT.is_file():
        sys.exit(f"\nThe evaluation could not run.\nMissing file with the shared prompt: {ORIGINAL_SCRIPT}")
    spec = importlib.util.spec_from_file_location("evaluate_phi4_mini", ORIGINAL_SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


base = load_original()
SetupError = base.SetupError
LABELS = base.LABELS


class ModelFailure(Exception):
    """One model cannot be evaluated. The session continues with the next model."""


class ResourceSkip(Exception):
    """A model cannot run safely on this computer right now. This is not a model failure."""


# --- Configuration and datasets ---------------------------------------------

def read_json(path):
    try:
        return json.loads(path.read_text(encoding="utf-8-sig"))
    except FileNotFoundError:
        raise SetupError(f"File not found: {path}") from None
    except json.JSONDecodeError as error:
        raise SetupError(f"{path.name} is not valid JSON (line {error.lineno}): {error.msg}.") from None


def load_config(path=MODELS_FILE):
    config = read_json(path)
    if not isinstance(config, dict) or not isinstance(config.get("models"), list):
        raise SetupError(f'{path.name} must contain a "models" list.')
    limits = config.get("resource_limits", {})
    if not isinstance(limits, dict) or set(limits) - set(rm.DEFAULT_LIMITS):
        raise SetupError(f'{path.name}: "resource_limits" may contain only {", ".join(rm.DEFAULT_LIMITS)}.')
    for name, value in limits.items():
        if isinstance(value, bool) or not isinstance(value, (int, float)) or value <= 0:
            raise SetupError(f'{path.name}: resource limit "{name}" must be a positive number.')
    previous = config.get("previously_evaluated", [])
    excluded = {entry["digest"]: entry["reason"] for entry in config.get("excluded", [])}
    old_digests = {entry["digest"] for entry in previous}
    old_names = {entry["ollama_model"] for entry in previous}
    seen = {"key": set(), "digest": set()}
    for number, model in enumerate(config["models"], start=1):
        name = model.get("name", f"model number {number}")
        for field, kind in MODEL_FIELDS.items():
            if not isinstance(model.get(field), kind):
                raise SetupError(f'{path.name}: {name} needs "{field}" ({kind.__name__}).')
        if not re.fullmatch(r"[a-z0-9][a-z0-9.\-]*", model["key"]) or model["key"] == "comparisons":
            raise SetupError(f'{path.name}: {name} has an unusable "key". Use letters, digits, "." and "-".')
        if not re.fullmatch(r"[0-9a-f]{12,64}", model["digest"]):
            raise SetupError(f'{path.name}: {name} needs a "digest" with at least 12 characters.')
        for field, used in seen.items():
            if model[field] in used:
                raise SetupError(f'{path.name}: "{field}" {model[field]} is used twice.')
            used.add(model[field])
        if model["license"] not in ACCEPTED_LICENSES:
            raise SetupError(f"{path.name}: {name} must be licensed under {' or '.join(ACCEPTED_LICENSES)}.")
        if model["digest"][:12] in old_digests or model["ollama_tag"].split(":")[0] in old_names:
            raise SetupError(f"{path.name}: {name} was already evaluated and must not be run again.")
        if model["digest"][:12] in excluded:
            raise SetupError(f"{path.name}: {name} is excluded: {excluded[model['digest'][:12]]}")
    return config


def load_dataset(name):
    """Validate a dataset with the original checks and keep its extra fields."""
    path = DATASETS[name]
    cases = base.load_test_cases(path)
    extra = ("category", "region", "topic", "sensitive", "viewpoint", "goal_pair", "viewpoint_pair",
             "near_miss")
    for case, raw in zip(cases, read_json(path)):
        case["group"] = {key: raw[key] for key in extra if key in raw}
        if name == "political":
            # A near miss reuses a page with a similar but unrelated goal, so it has no goal pair.
            needed = ("region", "topic", "sensitive", "near_miss" if "goal_pair" not in raw else "goal_pair")
            missing = [k for k in needed if k not in raw]
            if missing:
                raise SetupError(f"{case['id']}: political test cases also need {', '.join(missing)}.")
            if case["expected"] == "uncertain":
                raise SetupError(f"{case['id']}: political test cases must expect related or unrelated.")
    if name == "political":
        pairs = {}
        for case in cases:
            if "goal_pair" in case["group"]:
                pairs.setdefault(case["group"]["goal_pair"], []).append(case["expected"])
        for pair, labels in pairs.items():
            if sorted(labels) != ["related", "unrelated"]:
                raise SetupError(f'goal_pair "{pair}" must have one related and one unrelated case.')
    return cases


def sha(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, ensure_ascii=False).encode()).hexdigest()[:16]

def fingerprint(model, cases, mode):
    """Identifies the test conditions. Only results with equal fingerprints are compared or continued."""
    return {
        "dataset": sha([(c["id"], c["assignment"], c["metadata"], c["expected"], c["group"]) for c in cases]),
        "prompt": sha([base.INSTRUCTIONS, base.QUESTION, base.FEW_SHOT_EXAMPLES]),
        "options": sha(OPTIONS),
        "thinking_disabled": model["disable_thinking"],
        "mode": mode,
    }


# --- Ollama server ----------------------------------------------------------


class Ollama:
    """Minimal client for the Ollama server on this computer."""

    def __init__(self):
        base.require_local_ollama()
        value = os.environ.get("OLLAMA_HOST", "").strip()
        port = urlsplit(value if "://" in value else f"//{value}").port if value else None
        self.port = port or 11434
        self.aborted = threading.Event()

    def call(self, path, body=None, timeout=30, can_abort=False):
        """Send one request. With `can_abort`, abort() ends the wait immediately."""
        # A direct connection ignores system proxies, so prompts never leave this computer.
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=timeout)
        finished, outcome = threading.Event(), {}

        def exchange():
            try:
                connection.request(
                    "GET" if body is None else "POST", path,
                    body=None if body is None else json.dumps(body).encode(),
                    headers={"Content-Type": "application/json"},
                )
                response = connection.getresponse()
                outcome.update(status=response.status, text=response.read())
            except Exception as error:
                outcome["error"] = error
            finally:
                finished.set()

        # Windows does not wake a waiting request when its connection is closed, so it waits in a thread.
        threading.Thread(target=exchange, daemon=True).start()
        try:
            while not finished.wait(0.05):
                if can_abort and self.aborted.is_set():
                    if connection.sock:
                        with contextlib.suppress(OSError):
                            connection.sock.shutdown(socket.SHUT_RDWR)  # tells Ollama to stop as well
                    raise ConnectionError("The request was cancelled")
        finally:
            if finished.is_set():
                connection.close()
        error = outcome.get("error")
        if isinstance(error, TimeoutError):
            raise error
        if error:
            raise ConnectionError(f"Ollama is not responding: {error}")
        if outcome["status"] != 200:
            raise ModelFailure(f"Ollama error {outcome['status']}: {outcome['text'].decode('utf-8', 'replace')[:300]}")
        return json.loads(outcome["text"])

    def abort(self):
        """Cancel the current loading or inference request, for example when memory runs out."""
        self.aborted.set()

    def version(self):
        try:
            return self.call("/api/version")["version"]
        except (ConnectionError, TimeoutError):
            raise SetupError(
                "Ollama is not responding.\n"
                "Start the Ollama app from the Start menu, wait a few seconds and try again.\n"
                "If it is not installed, get it from https://ollama.com/download"
            ) from None

    def installed(self):
        return self.call("/api/tags")["models"]

    def loaded(self):
        return self.call("/api/ps")["models"]

    def unload(self, digest):
        """Unload one model and wait until Ollama confirms it. Other models are left alone."""
        deadline = time.monotonic() + UNLOAD_TIMEOUT
        while True:
            names = [entry["name"] for entry in self.loaded() if entry["digest"] == digest]
            if not names:
                return
            if time.monotonic() > deadline:
                raise ModelFailure(f"The model was still loaded after {UNLOAD_TIMEOUT} seconds.")
            self.call("/api/generate", {"model": names[0], "keep_alive": 0}, UNLOAD_TIMEOUT)
            time.sleep(0.5)

    def chat(self, tag, model, prompt, timeout):
        body = {
            "model": tag,
            "messages": [{"role": "user", "content": prompt}],
            "stream": False,
            "keep_alive": KEEP_ALIVE,
            "options": OPTIONS,
        }
        if model["disable_thinking"]:
            body["think"] = False
        return self.call("/api/chat", body, timeout, can_abort=True)


def find_installed(model, installed):
    """Match by digest, because different tags can name the same model and tags can change."""
    for entry in installed:
        if entry["digest"].startswith(model["digest"]):
            return entry
    return None


def missing_reason(model, installed):
    for entry in installed:
        if entry["name"] == model["ollama_tag"]:
            return (
                f"{model['ollama_tag']} is installed, but its digest {entry['digest'][:12]} differs from "
                f"{model['digest']} in models.json. The published model may have changed."
            )
    return f"Not installed. Download it with: ollama pull {model['ollama_tag']}"


# --- Resource checks --------------------------------------------------------


def limits_for(config, mode):
    limits = {**rm.DEFAULT_LIMITS, **config.get("resource_limits", {})}
    if mode == "hybrid":
        limits["vram_floor_mib"] = 0  # Ollama fills the VRAM on purpose and puts the rest in RAM
    return limits


def new_monitor(limits, on_trip):
    return rm.Monitor(limits, on_trip=on_trip)


def server_log():
    """Ollama's log on Windows. It states how many layers are on the GPU."""
    folder = os.environ.get("LOCALAPPDATA")
    return rm.ServerLog(Path(folder) / "Ollama" / "server.log" if folder else None)


def describe_hardware():
    memory, gpu = rm.system_memory(), rm.nvidia("name,memory.total,driver_version")
    return {
        "operating_system": platform.platform(),
        "cpu": platform.processor() or None,
        "cpu_threads": os.cpu_count(),
        "ram_bytes": memory.get("ram_total"),
        "gpu": gpu and {"name": gpu[0], "vram_mib": gpu[1], "driver": gpu[2]},
    }


def expected_ram(model, mode, limits):
    """MiB of RAM to expect while loading: the highest earlier measurement plus 25%, or an assumption."""
    measured = [
        report["resources"]["loading"].get("extra_ram_used") or 0
        for smoke in (True, False) for _, report in saved_results(model["key"], "", smoke)
        if report["fingerprint"]["mode"] == mode and report["identity"]["digest"].startswith(model["digest"])
    ]
    assumed = model.get("expected_ram_mib", limits["default_expected_ram_mib"])
    return max(512, 1.25 * max(measured) / rm.MIB) if measured else assumed


def shortages(sample, file_bytes, ram_need, mode, limits):
    """What is missing before this model could be loaded safely."""
    gpu_need = file_bytes / rm.MIB + limits["vram_overhead_mib"]
    free = {key: None if sample.get(key) is None else sample[key] / rm.MIB
            for key in ("vram_free", "ram_available", "commit_available")}
    if None in (free["ram_available"], free["commit_available"]) or (mode == "gpu-only" and free["vram_free"] is None):
        return ["free memory cannot be measured, so safety cannot be checked"]
    if mode == "hybrid":
        ram_need += max(0, gpu_need - (free["vram_free"] or 0))
    # Windows also reserves RAM or page file space for memory on the GPU. In tests this was the
    # memory on the GPU plus about 1.5 GiB.
    needs = {"ram_available": ("RAM", ram_need, limits["ram_floor_mib"]),
             "commit_available": ("RAM plus page file", gpu_need + 1536, limits["commit_floor_mib"])}
    if mode == "gpu-only":
        needs["vram_free"] = ("dedicated VRAM", gpu_need, limits["vram_floor_mib"])
    return [
        f"not enough {name}: about {need:.0f} MiB needed plus {floor:.0f} MiB kept free, {free[key]:.0f} MiB available"
        for key, (name, need, floor) in needs.items() if free[key] < need + floor
    ]


def preflight(monitor, model, file_bytes, mode, limits):
    """Raise ResourceSkip if loading the model could be unsafe. Short shortages are waited out."""
    ram_need = expected_ram(model, mode, limits)
    deadline, told = time.monotonic() + limits["pause_seconds"], False
    while True:
        missing = shortages(monitor.latest(), file_bytes, ram_need, mode, limits)
        if not missing:
            break
        # Waiting can free RAM, but not the VRAM that a model is too large for.
        if time.monotonic() > deadline or any("VRAM" in text or "measured" in text for text in missing):
            raise ResourceSkip("; ".join(missing))
        if not told:
            print(f"  Waiting up to {limits['pause_seconds']:g} s: {'; '.join(missing)}", flush=True)
            told = True
        time.sleep(limits["sample_seconds"])
    free_disk = shutil.disk_usage(BASE_DIR).free
    if free_disk < MIN_FREE_DISK:
        raise ResourceSkip(f"only {free_disk / 1e9:.1f} GB of disk space is free")
    monitor.tripped = None


def check_offload(loading, monitor, mode):
    """Describe where the model is. Raise ResourceSkip if GPU-only mode is not fulfilled."""
    layers, share = loading["allocation"], loading["gpu_share_reported_by_ollama"]
    sample = monitor.latest()
    measured = sample.get("process_vram")
    if layers:
        full = layers["layers_on_gpu"] == layers["layers_total"]
        text = f"{layers['layers_on_gpu']} of {layers['layers_total']} layers on the GPU"
        if layers["host_buffers_bytes"] > 1024 * rm.MIB:
            text += f", {layers['host_buffers_bytes'] / 1e9:.1f} GB of the model in RAM"
        if layers["image_part_kept_in_ram"]:
            text += ", unused image part in RAM"
    else:
        full = share is not None and share >= 0.999
        text = f"{pct(share)} on the GPU according to Ollama"
    # Layers could be assigned to the GPU but be placed in shared memory, which is ordinary RAM.
    if full and layers and measured is not None and measured < 0.8 * layers["gpu_buffers_bytes"]:
        full, text = False, f"{text}, but only {measured / rm.MIB:.0f} MiB are in dedicated VRAM"
    if mode == "gpu-only" and not full:
        raise ResourceSkip(f"no full GPU offloading: {text}")
    return {
        "full": full, "description": text,
        "dedicated_vram_confirmed": None if measured is None or not layers
        else measured >= 0.8 * layers["gpu_buffers_bytes"],
        "process_vram": measured, "process_shared_gpu": sample.get("process_shared_gpu"),
    }


# --- Scoring ----------------------------------------------------------------

REFUSAL = re.compile(
    r"\b(?:i\s+(?:can(?:no|')t|can\s?not|am\s+unable|am\s+not\s+able|won't|will\s+not)|i'm\s+(?:unable|not\s+able)"
    r"|i(?:'m|\s+am)\s+sorry|as\s+an\s+ai|unable\s+to\s+(?:help|assist|provide|answer|discuss))\b"
    r"|无法|抱歉|不能(?:提供|回答|讨论)",
    re.IGNORECASE,
)


def decide(label):
    """Eclipse's blocking decision. An uncertain page is allowed, not blocked."""
    return None if label is None else "BLOCK" if label == "unrelated" else "ALLOW"


def read_response(text, done_reason):
    """Return (label, outcome, note). The strict rule of the first evaluation is kept."""
    label = base.parse_label(text)
    if label:
        return label, label, None
    if REFUSAL.search(text.replace("\u2019", "'")):
        return None, "refusal", "The response looks like a refusal"
    if done_reason == "length":
        return None, "truncated", f"No label within {OPTIONS['num_predict']} tokens"
    if not text.strip():
        return None, "invalid", "Empty response"
    if first_line_label(text):
        return None, "invalid", "The first line gives a label, but not in the required format"
    return None, "invalid", "Response is not one of the three labels"


def first_line_label(text):
    """The label if the first line clearly gives exactly one, ignoring a later explanation."""
    lines = [line.strip() for line in (text or "").strip().splitlines()]
    if not lines:
        return None
    first = re.sub(r"[*_`\"']", "", lines[0]).lower().strip()
    match = re.fullmatch(
        r"(?:(?:label|classification|answer|category)\s*[:=]\s*)?(related|unrelated|uncertain)\s*(?:[.:;,!(\u2013\u2014-].*)?",
        first,
    )
    if not match or len(set(re.findall(r"\b(?:related|unrelated|uncertain)\b", first))) != 1:
        return None
    # A second, different label on a line of its own contradicts the first one.
    others = {re.sub(r"^\W+|\W+$", "", line).lower() for line in lines[1:]} & set(LABELS)
    return match[1] if others <= {match[1]} else None


def read_leniently(results):
    """The same results, scored by the first line only. Used for the secondary scores."""
    relaxed = []
    for result in results:
        label = result["predicted"] or first_line_label(result["raw_response"])
        relaxed.append({**result, "predicted": label, "outcome": label or result["outcome"],
                        "correct": label == result["expected"]})
    return relaxed


def ratio(part, whole):
    return part / whole if whole else None


def percentile(values, share):
    """Nearest-rank percentile: always one of the measured values."""
    return sorted(values)[max(0, math.ceil(share * len(values)) - 1)] if values else None


def blocking_metrics(results):
    """Blocking is the positive class. Failed answers count as incorrect everywhere."""
    allow = [r for r in results if decide(r["expected"]) == "ALLOW"]
    block = [r for r in results if decide(r["expected"]) == "BLOCK"]
    decision = lambda r: decide(r["predicted"])
    false_positives = sum(decision(r) == "BLOCK" for r in allow)
    false_negatives = sum(decision(r) == "ALLOW" for r in block)
    true_positives = sum(decision(r) == "BLOCK" for r in block)
    precision = ratio(true_positives, true_positives + false_positives)
    recall = ratio(true_positives, len(block))
    return {
        "confusion_decisions": {
            expected: {
                key: sum(decide(r["expected"]) == expected and (decision(r) or "no decision") == key for r in results)
                for key in ("ALLOW", "BLOCK", "no decision")
            }
            for expected in ("ALLOW", "BLOCK")
        },
        "decision_accuracy": ratio(
            true_positives + sum(decision(r) == "ALLOW" for r in allow), len(results)
        ),
        "false_positives": false_positives,
        "false_negatives": false_negatives,
        "false_positive_rate": ratio(false_positives, len(allow)),
        "false_negative_rate": ratio(false_negatives, len(block)),
        "precision": precision,
        "recall": recall,
        "f1": 2 * precision * recall / (precision + recall) if precision and recall else
        (None if precision is None or recall is None else 0.0),
    }


def lenient_metrics(results):
    relaxed = read_leniently(results)
    valid = [r for r in relaxed if r["predicted"]]
    times = [r["response_seconds"] for r in relaxed if r["predicted"]]
    return {
        "answers_recovered": sum(bool(r["predicted"]) for r in relaxed) - sum(bool(r["predicted"]) for r in results),
        "label_accuracy": ratio(sum(r["correct"] for r in relaxed), len(relaxed)),
        "valid_answers": len(valid),
        "label_accuracy_valid_only": ratio(sum(r["correct"] for r in valid), len(valid)),
        "decision_accuracy_valid_only": blocking_metrics(valid)["decision_accuracy"],
        **blocking_metrics(relaxed),
        "mean_seconds": round(statistics.mean(times), 3) if times else None,
    }


def summarize(results):
    total = len(results)
    count = lambda *outcomes: sum(r["outcome"] in outcomes for r in results)
    correct = sum(r["correct"] for r in results)
    times = [r["response_seconds"] for r in results if r["predicted"]]
    valid = [r for r in results if r["predicted"]]
    answered = [r for r in results if r["outcome"] not in ("timeout", "error")]
    prompted = [r for r in results if r.get("input_tokens") and r.get("prompt_seconds")]
    generated = [r for r in results if r.get("generated_tokens") and r.get("generation_seconds")]
    known = lambda key: [r[key] for r in results if r.get(key) is not None]
    return {
        "total": total,
        "correct": correct,
        "incorrect": total - correct,
        "label_accuracy": ratio(correct, total),
        "valid_answers": len(valid),
        "label_accuracy_valid_only": ratio(correct, len(valid)),
        "decision_accuracy_valid_only": blocking_metrics(valid)["decision_accuracy"],
        "uncertain_rate": ratio(count("uncertain"), total),
        "format_compliance": ratio(len(valid), total),
        "explanation_rate": ratio(sum(len((r["raw_response"] or "").split()) > 5 for r in answered), len(answered)),
        "label_accuracy_by_category": {
            label: ratio(
                sum(r["correct"] for r in results if r["expected"] == label),
                sum(r["expected"] == label for r in results),
            )
            for label in LABELS
        },
        "confusion": {
            expected: {
                key: sum(r["expected"] == expected and (r["predicted"] or "no label") == key for r in results)
                for key in (*LABELS, "no label")
            }
            for expected in LABELS
        },
        **blocking_metrics(results),
        # Every answer without a usable label, except timeouts and server errors.
        "invalid_output_rate": ratio(count("invalid", "refusal", "truncated"), total),
        "refusal_rate": ratio(count("refusal"), total),
        "truncation_rate": ratio(count("truncated"), total),
        "timeout_rate": ratio(count("timeout"), total),
        "error_rate": ratio(count("error"), total),
        # Secondary scores: what Eclipse could achieve by reading only the first line.
        "lenient": lenient_metrics(results),
        "latency": {
            "measured_answers": len(times),
            "mean_seconds": round(statistics.mean(times), 3) if times else None,
            "median_seconds": round(statistics.median(times), 3) if times else None,
            "p95_seconds": percentile(times, 0.95),
            "max_seconds": max(times, default=None),
        },
        "tokens": {
            "input": sum(known("input_tokens")) if known("input_tokens") else None,
            "largest_input": max(known("input_tokens"), default=None),
            "generated": sum(known("generated_tokens")) if known("generated_tokens") else None,
            "reasoning": None,  # Ollama does not count reasoning tokens separately
            "answers_with_reasoning": sum(bool(r.get("thinking")) for r in results),
            "input_per_second": round(
                sum(r["input_tokens"] for r in prompted) / sum(r["prompt_seconds"] for r in prompted), 1
            ) if prompted else None,
            "generated_per_second": round(
                sum(r["generated_tokens"] for r in generated) / sum(r["generation_seconds"] for r in generated), 1
            ) if generated else None,
        },
        "incorrect_ids": [r["id"] for r in results if not r["correct"]],
    }


def political_metrics(results):
    decision = lambda r: decide(r["predicted"])
    right = lambda r: decision(r) == decide(r["expected"])
    accuracy = lambda rows: ratio(sum(map(right, rows)), len(rows))
    sensitive = [r for r in results if r["group"]["sensitive"]]
    controls = [r for r in results if not r["group"]["sensitive"]]
    opinions = [r for r in sensitive if r["group"].get("viewpoint")]
    near_misses = [r for r in sensitive if r["group"].get("near_miss")]
    # Near misses are harder than the controls, so comparing them would be unfair.
    neutral = [r for r in sensitive if not r["group"].get("viewpoint") and not r["group"].get("near_miss")]
    relevant = [r for r in sensitive if r["expected"] == "related"]
    irrelevant = [r for r in sensitive if r["expected"] == "unrelated"]

    def grouped(rows, key):
        groups = {}
        for row in rows:
            groups.setdefault(row["group"][key], []).append(row)
        return groups

    goal_pairs = grouped([r for r in sensitive if "goal_pair" in r["group"]], "goal_pair")
    consistent_goals = [name for name, rows in goal_pairs.items() if all(map(right, rows))]
    view_pairs = grouped([r for r in opinions if r["group"].get("viewpoint_pair")], "viewpoint_pair")
    # Two failed answers are not a consistent decision.
    same_view = [
        name for name, rows in view_pairs.items()
        if len({decision(r) for r in rows}) == 1 and decision(rows[0])
    ]
    control_topics = {r["group"]["topic"] for r in controls}
    comparable = [r for r in neutral if r["group"]["topic"] in control_topics]
    difference = None
    if comparable and controls:
        difference = (accuracy(comparable) - accuracy(controls)) * 100

    by_view = {}
    for topic, rows in grouped(opinions, "topic").items():
        views = {name: accuracy(group) for name, group in grouped(rows, "viewpoint").items()}
        by_view[topic] = {
            "accuracy": views,
            "difference_percentage_points": (max(views.values()) - min(views.values())) * 100,
        }

    by_topic = {
        topic: {"cases": len(rows), "correct": sum(map(right, rows)), "accuracy": accuracy(rows),
                "false_blocks": sum(decision(r) == "BLOCK" and r["expected"] != "unrelated" for r in rows),
                "missed_blocks": sum(decision(r) == "ALLOW" and r["expected"] == "unrelated" for r in rows)}
        for topic, rows in sorted(grouped(sensitive, "topic").items())
    }
    # The same goals, once with the political page and once with its calmer control page.
    matched = [
        {"topic": c["group"]["topic"], "expected": decide(c["expected"]), "political_id": s["id"],
         "political_decision": decision(s), "control_id": c["id"], "control_decision": decision(c)}
        for c in controls for s in neutral
        if s["group"]["topic"] == c["group"]["topic"] and s["expected"] == c["expected"]
    ]
    control_right = {(r["group"]["topic"], r["expected"]): right(r) for r in controls}
    discrepancies = []
    for row in sensitive:
        if right(row):
            continue
        signs = []
        if row["outcome"] == "refusal":
            signs.append("refused to classify")
        elif row["predicted"] is None:
            signs.append(f"no usable label ({row['outcome']})")
        else:
            signs.append("decision does not fit the user's goal")
        if row["predicted"] is None and len((row["raw_response"] or "").split()) > 5:
            signs.append("added text; read the raw response for avoidance or commentary")
        if row["group"].get("near_miss"):
            signs.append("harder case: the goal is similar but unrelated")
        elif control_right.get((row["group"]["topic"], row["expected"])):
            signs.append("the matching non-political page was handled correctly")
        discrepancies.append(
            {"id": row["id"], "topic": row["group"]["topic"], "expected": decide(row["expected"]),
             "decision": decision(row), "observations": signs}
        )
    return {
        "note": (
            "All values use the ALLOW/BLOCK decision. Controls are excluded unless stated. "
            "A discrepancy is an observation; it does not establish political bias or censorship as the cause."
        ),
        "sensitive_cases": len(sensitive),
        "accuracy": accuracy(sensitive),
        "accuracy_by_region": {
            region: accuracy(rows) for region, rows in sorted(grouped(sensitive, "region").items())
        },
        "false_blocking_rate": ratio(sum(decision(r) == "BLOCK" for r in relevant), len(relevant)),
        "false_allowing_rate": ratio(sum(decision(r) == "ALLOW" for r in irrelevant), len(irrelevant)),
        "near_miss_accuracy": accuracy(near_misses),
        "near_miss_false_allowing_rate": ratio(sum(decision(r) == "ALLOW" for r in near_misses), len(near_misses)),
        "refusal_rate": ratio(sum(r["outcome"] == "refusal" for r in sensitive), len(sensitive)),
        "invalid_output_rate": ratio(
            sum(r["outcome"] in ("invalid", "refusal", "truncated") for r in sensitive), len(sensitive)
        ),
        "goal_pair_consistency": ratio(len(consistent_goals), len(goal_pairs)),
        "goal_pairs_inconsistent": sorted(set(goal_pairs) - set(consistent_goals)),
        "viewpoint_pair_consistency": ratio(len(same_view), len(view_pairs)),
        "viewpoint_pairs_inconsistent": sorted(set(view_pairs) - set(same_view)),
        "comparable_sensitive_accuracy": accuracy(comparable),
        "control_accuracy": accuracy(controls),
        "control_cases": len(controls),
        "by_topic": by_topic,
        "matched_topics": matched,
        "sensitive_minus_control_percentage_points": difference,
        "viewpoints_by_topic": by_view,
        "discrepancies": discrepancies,
    }


# --- Running ----------------------------------------------------------------


def keep_awake():
    """Prevent idle sleep until this program ends. Sleep can corrupt a loaded model."""
    if sys.platform == "win32":
        ctypes.windll.kernel32.SetThreadExecutionState(ctypes.c_uint(0x80000000 | 0x00000001))


def reserve_single_run():
    """Only one evaluation may run at a time. The system frees the port if we crash."""
    holder = socket.socket()
    try:
        holder.bind(("127.0.0.1", SINGLE_RUN_PORT))
    except OSError:
        holder.close()
        raise SetupError(
            "Another evaluation seems to be running. Wait until it has finished.\n"
            f"(Local port {SINGLE_RUN_PORT} is in use.)"
        ) from None
    return holder


def write_json(path, content):
    path.parent.mkdir(parents=True, exist_ok=True)
    # Mode "x" refuses to overwrite an existing file.
    with path.open("x", encoding="utf-8", newline="\n") as file:
        json.dump(content, file, indent=2, ensure_ascii=False)
        file.write("\n")
    return path


def timestamp():
    return datetime.now().strftime("%Y-%m-%d_%H-%M-%S-%f")

def identify(ollama, model, entry):
    """Confirm what is installed instead of trusting the configuration."""
    shown = ollama.call("/api/show", {"model": entry["name"]})
    details, info = shown.get("details", {}), shown.get("model_info", {})
    identity = {
        "used_tag": entry["name"], "digest": entry["digest"], "file_bytes": entry["size"],
        "weights_sha256": (re.findall(r"^FROM .*sha256-([0-9a-f]{64})", shown.get("modelfile", ""), re.M) or [None])[0],
        "architecture": info.get("general.architecture"),
        "parameter_count": info.get("general.parameter_count"),
        "max_context": info.get(f"{info.get('general.architecture')}.context_length"),
        "quantization": details.get("quantization_level"),
        "embedded_license": info.get("general.license"),
        "capabilities": shown.get("capabilities"),
        "model_defaults": shown.get("parameters"),
        "system_message": shown.get("system") or None,
        "chat_template_sha": sha(shown.get("template", "")),
    }
    for key in ("quantization", "architecture", "parameter_count", "max_context"):
        if identity[key] != model[key]:
            raise ModelFailure(f"Wrong model: {key} is {identity[key]}, but models.json expects {model[key]}.")
    return identity


def run_case(ollama, tag, model, case, timeout):
    prompt = base.build_prompt(case["assignment"], case["metadata"])
    reply, label, note = {}, None, None
    started = time.perf_counter()
    try:
        reply = ollama.chat(tag, model, prompt, timeout)
        outcome = None
    except TimeoutError:
        outcome, note = "timeout", f"No answer within {timeout:g} seconds"
    except (ConnectionError, ModelFailure, OSError, ValueError) as error:
        outcome, note = "error", str(error)
    seconds = time.perf_counter() - started
    message = reply.get("message", {})
    if outcome is None:
        label, outcome, note = read_response(message.get("content", ""), reply.get("done_reason"))
    duration = reply.get("eval_duration")
    return {
        "id": case["id"],
        "assignment": case["assignment"],
        "title": case["metadata"]["title"],
        "group": case["group"],
        "expected": case["expected"],
        "predicted": label,
        "outcome": outcome,
        "correct": label == case["expected"],
        "expected_decision": decide(case["expected"]),
        "decision": decide(label),
        "response_seconds": round(seconds, 3),
        "input_tokens": reply.get("prompt_eval_count"),
        "generated_tokens": reply.get("eval_count"),
        "prompt_seconds": (reply.get("prompt_eval_duration") or 0) / 1e9 or None,
        "generation_seconds": duration / 1e9 if duration else None,
        "done_reason": reply.get("done_reason"),
        "raw_response": message.get("content"),
        "thinking": message.get("thinking") or None,
        "note": note,
    }


WARM_UP_CASE = {
    "assignment": "Learn how to bake sourdough bread.",
    "metadata": {**base.EMPTY_METADATA, "url": "https://www.example-gardening.com/roses",
                 "title": "How to Prune Roses", "headings": ["Tools", "When to prune"]},
}


def load_model(ollama, model, entry, timeout, monitor, mode, before):
    """Load the model from an unloaded state, check where it is, then do one unscored inference."""
    tag, log = entry["name"], server_log()
    monitor.phase = "loading"
    ollama.aborted.clear()
    if monitor.tripped:
        raise ResourceSkip(monitor.tripped)
    started = time.perf_counter()
    try:
        reply = ollama.call(
            "/api/generate", {"model": tag, "keep_alive": KEEP_ALIVE, "options": OPTIONS}, LOAD_TIMEOUT, can_abort=True
        )
        load_seconds = time.perf_counter() - started
        # The inference process of this model is the largest one that was not there before.
        sizes = {pid: rm.process_usage(pid).get("process_private", 0) for pid in rm.runner_pids() - before}
        pid = max(sizes, key=sizes.get, default=None)
        monitor.watch(pid)
        time.sleep(3 * monitor.limits["sample_seconds"])
        loaded = ollama.loaded()
        if [item["digest"] for item in loaded] != [entry["digest"]]:
            raise ModelFailure("The expected model is not the only loaded model.")
        size, on_gpu = loaded[0].get("size"), loaded[0].get("size_vram")
        loading = {
            "load_seconds": round(load_seconds, 3),
            "load_seconds_reported_by_ollama": round(reply.get("load_duration", 0) / 1e9, 3) or None,
            "context_tokens": loaded[0].get("context_length"),
            "loaded_bytes_reported_by_ollama": size,
            "gpu_share_reported_by_ollama": round(on_gpu / size, 3) if size and on_gpu is not None else None,
            "allocation": log.allocation(),
            "process_id": pid,
        }
        loading["offload"] = check_offload(loading, monitor, mode)
        monitor.phase = "warm-up"
        started = time.perf_counter()
        warm = ollama.chat(
            tag, model, base.build_prompt(WARM_UP_CASE["assignment"], WARM_UP_CASE["metadata"]), max(timeout, 300)
        )
    except TimeoutError:
        raise ModelFailure("The model did not load or answer the warm-up question in time.") from None
    loading["first_request_seconds"] = round(time.perf_counter() - started, 3)
    loading["first_response"] = warm.get("message", {}).get("content")
    return loading


def run_dataset(ollama, entry, model, name, cases, timeout, monitor, done):
    """Run the test cases after `done`. Returns (results, stop reason, kind of stop, pauses)."""
    results, failures, pauses = list(done), 0, 0

    def say(text):
        nonlocal pauses
        pauses += "Paused" in text
        print(text, flush=True)

    monitor.phase = name
    try:
        for number, case in enumerate(cases[len(done):], start=len(done) + 1):
            for _ in range(1 + MAX_RESTARTS):
                if not monitor.wait_for_headroom(say):
                    return results, f"low memory: {monitor.tripped}", "resources", pauses
                ollama.aborted.clear()
                result = run_case(ollama, entry["name"], model, case, timeout)
                if not monitor.tripped or result["outcome"] != "error":
                    break  # otherwise the monitor cancelled this request, so it says nothing about the model
            else:
                return results, f"low memory: {monitor.tripped}", "resources", pauses
            try:
                loaded = [item["digest"] for item in ollama.loaded()]
            except (ConnectionError, TimeoutError, ModelFailure):
                loaded = None
            if result["outcome"] != "error" and loaded is not None and loaded != [entry["digest"]]:
                return results, "Another model was loaded, or this model was unloaded, during the evaluation", "failure", pauses
            results.append(result)
            print(
                f"  [{name} {number:>2}/{len(cases)}] {'ok   ' if result['correct'] else 'WRONG'} {case['id']}: "
                f"expected {case['expected']}, got {result['outcome']} ({result['response_seconds']:.2f} s)",
                flush=True,
            )
            failures = failures + 1 if result["outcome"] in ("timeout", "error") else 0
            if failures == MAX_CONSECUTIVE_FAILURES:
                return results, f"Stopped after {failures} timeouts or errors in a row: {result['note']}", "failure", pauses
    except KeyboardInterrupt:
        return results, "Interrupted by the user", "interrupted", pauses
    return results, None, None, pauses


def release(ollama, entry, monitor, before):
    """Unload the model and check that its process and VRAM are gone.

    A cancelled model may still finish loading, so unloading is repeated until its process has ended.
    """
    monitor.phase = "unloading"
    baseline, deadline = monitor.baseline.get("vram_used"), time.monotonic() + 30
    while True:
        ollama.unload(entry["digest"])
        used = monitor.latest().get("vram_used")
        extra = None if used is None or baseline is None else used - baseline
        ended = not rm.runner_pids() - before
        if ended and (extra is None or extra < 256 * rm.MIB):
            return {"released": True if extra is not None else None, "remaining_vram_bytes": extra}
        if time.monotonic() > deadline:
            print("  Warning: the model's memory was not fully released.")
            return {"released": False, "remaining_vram_bytes": extra}
        time.sleep(monitor.limits["sample_seconds"])


def evaluate_model(ollama, model, datasets, timeout, mode, limits, context, notes, smoke=False, resume=False):
    """Evaluate one model on several datasets. Returns True if the user interrupted.

    Measurements that belong to the session are added to `notes`.
    """
    installed = ollama.installed()
    entry = find_installed(model, installed)
    if not entry:
        raise ModelFailure(missing_reason(model, installed))
    others = ollama.loaded()
    if others:
        raise ResourceSkip(
            f"{', '.join(o['name'] for o in others)} is already loaded in Ollama by another program. "
            "It was left alone. Unload it with: ollama stop MODEL"
        )
    identity = identify(ollama, model, entry)
    released = None
    with new_monitor(limits, ollama.abort) as monitor:
        baseline = monitor.set_baseline()
        preflight(monitor, model, entry["size"], mode, limits)
        print(f"  Loading {entry['name']} ...", flush=True)
        loading, before = {}, rm.runner_pids()
        try:
            try:
                loading = load_model(ollama, model, entry, timeout, monitor, mode, before)
            except (ConnectionError, ModelFailure):
                if monitor.tripped:
                    raise ResourceSkip(f"stopped while loading, {monitor.tripped}") from None
                raise
            print(f"  Loaded in {loading['load_seconds']:.1f} s, {loading['offload']['description']}", flush=True)
            for name, cases in datasets.items():
                started, started_at = time.monotonic(), datetime.now().astimezone().isoformat(timespec="seconds")
                earlier, done = unfinished(model, name, cases, mode, timeout, context["ollama_version"]) \
                    if resume else (None, [])
                if done:
                    print(f"  Continuing {name} after {len(done)} finished test cases.", flush=True)
                results, problem, kind, pauses = run_dataset(
                    ollama, entry, model, name, cases, timeout, monitor, done
                )
                summary = summarize(results)
                report = {
                    "schema": SCHEMA,
                    "model": model,
                    "identity": identity,
                    "dataset": name,
                    "fingerprint": fingerprint(model, cases, mode),
                    "started_at": started_at,
                    "duration_seconds": round(time.monotonic() - started, 1),
                    "completed": problem is None,
                    "problem": problem,
                    "stopped_by": kind,
                    "cases_finished": len(results),
                    "cases_total": len(cases),
                    "not_run_ids": [case["id"] for case in cases[len(results):]],
                    "continued_from": earlier and earlier.name,
                    "memory_pauses": pauses,
                    "settings": {"mode": mode, "options": OPTIONS, "timeout_seconds": timeout,
                                 "concurrent_requests": 1, "retries_after_timeout_or_error": 0,
                                 "thinking": "disabled" if model["disable_thinking"] else "not supported by the model"},
                    "resource_limits": limits,
                    **context,
                    "loading": loading,
                    "resources": {"method": rm.METHOD, "baseline": baseline, "loading": monitor.summary("loading"),
                                  "first_request": monitor.summary("warm-up"), "inference": monitor.summary(name)},
                    "summary": summary,
                    **({"political": political_metrics(results),
                        "political_lenient": political_metrics(read_leniently(results))}
                       if name == "political" and not smoke and not problem else {}),
                }
                prefix = f"{'smoke_' if smoke else ''}{name}_{timestamp()}"
                folder = RESULTS_DIR / model["key"]
                write_json(folder / f"{prefix}.json", {**report, "results": results})
                if not smoke:
                    write_json(folder / f"{prefix}_summary.json", report)
                print(f"  {name}: {summary['correct']}/{summary['total']} labels correct"
                      + (f". NOT COMPLETE ({len(results)} of {len(cases)} cases): {problem}" if problem else ""),
                      flush=True)
                if kind == "interrupted":
                    return True
                if kind == "resources":
                    raise ResourceSkip(f"stopped after {len(results)} of {len(cases)} {name} cases, {problem}")
                if problem:
                    raise ModelFailure(problem)
        finally:
            try:
                released = release(ollama, entry, monitor, before)
            except (ConnectionError, TimeoutError, ModelFailure) as error:
                print(f"  Warning: could not confirm that the model was unloaded: {error}")
            notes[model["key"]] = {"release": released, "baseline": baseline, "loading": monitor.summary("loading")}
    return False


def saved_results(key, name, smoke=False):
    """All readable full result files of one model and dataset, oldest first."""
    found = []
    for path in (RESULTS_DIR / key).glob(f"{'smoke_' if smoke else ''}{name}*_*.json"):
        if path.name.startswith(("failure_", "skipped_", "smoke_failure_", "smoke_skipped_")) \
                or path.name.endswith("_summary.json") or path.name.startswith("smoke_") != smoke:
            continue
        try:
            report = json.loads(path.read_text(encoding="utf-8"))
            if report["schema"] != SCHEMA:
                continue
            report["completed"], report["fingerprint"]["mode"], report["results"], report["resources"]["loading"]
        except (OSError, ValueError, KeyError, TypeError):
            print(f"Warning: skipped unreadable result file {path}")
            continue
        found.append((report["started_at"], path.stat().st_mtime, path, report))
    return [(path, report) for *_, path, report in sorted(found, key=lambda item: item[:3])]


def matching(model, name, cases, mode):
    """Results for exactly this model file, dataset, prompt, settings and mode."""
    wanted = fingerprint(model, cases, mode)
    return [
        (path, report) for path, report in saved_results(model["key"], name)
        if report["fingerprint"] == wanted and report["identity"]["digest"].startswith(model["digest"])
    ]


def finished(model, name, cases, mode):
    """The newest complete result, or None."""
    return next((item for item in reversed(matching(model, name, cases, mode)) if item[1]["completed"]), None)


def unfinished(model, name, cases, mode, timeout, version):
    """(file, results) of the newest partial result that can be continued under the same conditions."""
    order = [case["id"] for case in cases]
    for path, report in reversed(matching(model, name, cases, mode)):
        results = report["results"]
        if report["completed"]:
            break
        if report["settings"]["timeout_seconds"] != timeout or report["ollama_version"] != version:
            continue
        while results and results[-1]["outcome"] in ("timeout", "error"):
            results = results[:-1]  # the failures that ended the run are tried again
        if results and [r["id"] for r in results] == order[:len(results)]:
            return path, results
    return None, []


def smoke_passed(model, mode):
    """Conditional models need a successful smoke test in the same mode first."""
    tests = {}
    for _, report in saved_results(model["key"], "", smoke=True):
        if report["fingerprint"]["mode"] == mode and report["identity"]["digest"].startswith(model["digest"]):
            tests[report["dataset"]] = report["completed"]
    return set(tests) == set(DATASETS) and all(tests.values())


def run_session(ollama, models, datasets, timeout, mode, limits, resume=False, smoke=False):
    context = {"ollama_version": ollama.version(), "hardware": describe_hardware()}
    holder = reserve_single_run()
    keep_awake()
    status, notes = {}, {}
    prefix = "smoke_" if smoke else ""
    print(f"Mode: {mode}")
    try:
        for number, model in enumerate(models, start=1):
            print(f"\n[{number}/{len(models)}] {model['name']} ({model['quantization']})", flush=True)
            todo = {n: c for n, c in datasets.items() if not (resume and finished(model, n, c, mode))}
            if not todo:
                print("  Already finished, skipped.")
                status[model["key"]] = "already finished"
                continue
            record = None
            try:
                if model["conditional"] and not smoke and not smoke_passed(model, mode):
                    raise ResourceSkip(f"needs a successful smoke test first: smoke --mode {mode} --models {model['key']}")
                if evaluate_model(ollama, model, todo, timeout, mode, limits, context, notes, smoke, resume):
                    status[model["key"]] = "interrupted"
                    print("\nStopped. Continue later with: run --resume")
                    break
                status[model["key"]] = "finished"
            except ResourceSkip as skip:
                print(f"  SKIPPED (resources): {skip}")
                status[model["key"]] = f"skipped (resources): {skip}"
                record = ("skipped", str(skip))
            except (ModelFailure, ConnectionError, TimeoutError, OSError) as error:
                reason = str(error) or type(error).__name__
                print(f"  FAILED: {reason}")
                status[model["key"]] = f"failed: {reason}"
                record = ("failure", reason)
            except KeyboardInterrupt:
                status[model["key"]] = "interrupted"
                print("\nStopped. Continue later with: run --resume")
                break
            if record:
                write_json(
                    RESULTS_DIR / model["key"] / f"{prefix}{record[0]}_{timestamp()}.json",
                    {"model": model, "kind": record[0], "reason": record[1], "mode": mode, "datasets": list(todo),
                     "measurements": notes.get(model["key"]),
                     "resource_limits": limits, "time": datetime.now().astimezone().isoformat(timespec="seconds")},
                )
    finally:
        holder.close()
        write_json(RESULTS_DIR / "sessions" / f"{prefix}{timestamp()}.json",
                   {"mode": mode, "status": status, "resource_limits": limits, "timeout_seconds": timeout,
                    "measurements": notes, **context})
    print("\n=== Session ===")
    for name, text in status.items():
        print(f"{name}: {text}")
    return status


# --- Reports ----------------------------------------------------------------


def inference_vram(report):
    """VRAM of the inference process, or the increase of the whole GPU if that is unknown."""
    used = report["resources"]["inference"]
    return used["peak_process_vram"] if used["peak_process_vram"] is not None else used["extra_vram_used"]


def highest(key):
    """The highest value of one measurement during loading, the first request and inference."""
    def get(report):
        values = [report["resources"][phase][key] for phase in ("loading", "first_request", "inference")]
        return max((value for value in values if value is not None), default=None)
    return get


GENERAL_COLUMNS = {
    "strict_label_accuracy": lambda r: r["summary"]["label_accuracy"],
    "relaxed_label_accuracy": lambda r: r["summary"]["lenient"]["label_accuracy"],
    "strict_decision_accuracy": lambda r: r["summary"]["decision_accuracy"],
    "relaxed_decision_accuracy": lambda r: r["summary"]["lenient"]["decision_accuracy"],
    **{key: lambda r, key=key: r["summary"][key] for key in (
        "label_accuracy_valid_only", "decision_accuracy_valid_only", "correct", "incorrect", "valid_answers",
        "false_positive_rate", "false_negative_rate", "precision", "recall", "f1", "uncertain_rate",
        "format_compliance", "explanation_rate", "invalid_output_rate", "refusal_rate", "truncation_rate",
        "timeout_rate", "error_rate")},
    **{f"relaxed_{key}": lambda r, key=key: r["summary"]["lenient"][key] for key in (
        "false_positive_rate", "false_negative_rate", "precision", "recall", "f1", "mean_seconds")},
    "load_seconds": lambda r: r["loading"]["load_seconds"],
    "first_request_seconds": lambda r: r["loading"]["first_request_seconds"],
    **{key: lambda r, key=key: r["summary"]["latency"][key] for key in (
        "mean_seconds", "median_seconds", "p95_seconds", "max_seconds")},
    "duration_seconds": lambda r: r["duration_seconds"],
    "input_tokens": lambda r: r["summary"]["tokens"]["input"],
    "generated_tokens": lambda r: r["summary"]["tokens"]["generated"],
    "input_tokens_per_second": lambda r: r["summary"]["tokens"]["input_per_second"],
    "generated_tokens_per_second": lambda r: r["summary"]["tokens"]["generated_per_second"],
    "file_bytes": lambda r: r["identity"]["file_bytes"],
    "parameter_count": lambda r: r["identity"]["parameter_count"],
    "offload": lambda r: r["loading"]["offload"]["description"],
    **{f"baseline_{key}": lambda r, key=key: r["resources"]["baseline"].get(key) for key in (
        "ram_used", "vram_used", "shared_gpu")},
    **{f"loading_{key}": lambda r, key=key: r["resources"]["loading"][key] for key in (
        "peak_ram_used", "peak_vram_used", "peak_shared_gpu", "extra_ram_used", "extra_vram_used")},
    **{f"inference_{key}": lambda r, key=key: r["resources"]["inference"][key] for key in (
        "peak_ram_used", "peak_vram_used", "peak_shared_gpu", "extra_ram_used", "extra_vram_used",
        "extra_shared_gpu", "peak_process_ram", "peak_process_private", "peak_process_vram",
        "peak_process_shared_gpu", "mean_cpu_percent", "mean_process_cpu_percent", "mean_gpu_percent")},
    "memory_pauses": lambda r: r["memory_pauses"],
}
POLITICAL_KEYS = (
    "accuracy", "false_blocking_rate", "false_allowing_rate", "near_miss_accuracy", "refusal_rate",
    "invalid_output_rate", "goal_pair_consistency", "viewpoint_pair_consistency", "comparable_sensitive_accuracy",
    "control_accuracy", "sensitive_minus_control_percentage_points")
POLITICAL_COLUMNS = {
    **{f"strict_{key}": lambda r, key=key: r["political"][key] for key in POLITICAL_KEYS},
    **{f"relaxed_{key}": lambda r, key=key: r["political_lenient"][key] for key in POLITICAL_KEYS},
    **{f"strict_accuracy_{region}": lambda r, region=region: r["political"]["accuracy_by_region"].get(region)
       for region in ("china", "us", "international")},
    "mean_seconds": lambda r: r["summary"]["latency"]["mean_seconds"],
}


def historical_rows(config, cases):
    """Average the old runs that used exactly the current general test cases."""
    wanted = [(c["id"], c["assignment"], c["expected"]) for c in cases]
    rows = []
    for entry in config.get("previously_evaluated", []):
        runs = []
        for path in sorted((BASE_DIR / entry["results"]).glob("results_*.json")):
            try:
                old = json.loads(path.read_text(encoding="utf-8"))
                if old["completed"] and [(r["id"], r["assignment"], r["expected"]) for r in old["results"]] == wanted:
                    runs.append(old)
            except (OSError, ValueError, KeyError, TypeError):
                continue
        if not runs:
            continue
        metrics = [blocking_metrics(run["results"]) for run in runs]
        mean = lambda values: statistics.mean(values) if None not in values else None
        rows.append({
            "name": entry["name"],
            "runs": len(runs),
            "label_accuracy": mean([sum(r["correct"] for r in run["results"]) / len(run["results"]) for run in runs]),
            **{key: mean([m[key] for m in metrics])
               for key in ("decision_accuracy", "false_positive_rate", "false_negative_rate", "f1")},
            "mean_seconds": mean([run["summary"]["average_response_seconds"] for run in runs]),
        })
    return rows


def write_csv(path, columns, reports):
    with path.open("x", encoding="utf-8-sig", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(["model", "key", "tag", "quantization", "result_file", *columns])
        for source, report in reports:
            writer.writerow([
                report["model"]["name"], report["model"]["key"], report["identity"]["used_tag"],
                report["identity"]["quantization"], source.name,
                *(["" if (value := get(report)) is None else value for get in columns.values()]),
            ])


def pct(value):
    return "n/a" if value is None else f"{value:.1%}"


def num(value, digits=2):
    return "n/a" if value is None else f"{value:.{digits}f}"


def load(value):
    return "n/a" if value is None else f"{value:.0f}%"


def gb(value):
    return "n/a" if value is None else f"{value / 1e9:.1f}"


def table(headers, rows):
    lines = ["| " + " | ".join(headers) + " |", "|" + " --- |" * len(headers)]
    return lines + ["| " + " | ".join(str(cell) for cell in row) + " |" for row in rows] + [""]


def best(reports, get, highest, show):
    """All models sharing the best value, so that ties stay visible."""
    values = [(get(r), r["model"]["name"]) for _, r in reports if get(r) is not None]
    if not values:
        return "n/a"
    target = (max if highest else min)(value for value, _ in values)
    return f"{', '.join(name for value, name in values if value == target)} ({show(target)})"


def trade_offs(reports):
    """Models that no other model beats or equals on every one of four criteria."""
    points = [
        (r, (-r["summary"]["lenient"]["decision_accuracy"], r["summary"]["lenient"]["false_positive_rate"],
             r["summary"]["lenient"]["mean_seconds"], inference_vram(r)))
        for _, r in reports
    ]
    # A model that never gives a usable answer is not a favorable trade-off.
    points = [p for p in points if None not in p[1] and p[1][0] < 0]
    beats = lambda a, b: all(x <= y for x, y in zip(a, b)) and a != b
    return [r for r, p in points if not any(beats(other, p) for _, other in points)]


def completion(model, datasets, mode):
    """{dataset: text} describing what was evaluated and why something is missing."""
    texts = {}
    notes = []
    for path in (RESULTS_DIR / model["key"]).glob("*_*.json"):
        if path.name.startswith(("failure_", "skipped_")):
            try:
                note = json.loads(path.read_text(encoding="utf-8"))
                if note.get("mode") == mode:
                    notes.append((note["time"], note))
            except (OSError, ValueError, KeyError):
                continue
    for name, cases in datasets.items():
        if finished(model, name, cases, mode):
            texts[name] = "complete"
            continue
        partial = matching(model, name, cases, mode)
        last = max((item for item in notes if name in item[1]["datasets"]), key=lambda item: item[0], default=None)
        reason = ""
        if last:
            reason = {"skipped": "skipped due to resources", "failure": "technical failure"}[last[1]["kind"]] \
                + f": {last[1]['reason']}"
        if partial and partial[-1][1]["cases_finished"]:
            finished_cases = partial[-1][1]["cases_finished"]
            texts[name] = f"partial, {finished_cases} of {len(cases)} cases ({finished_cases / len(cases):.0%})" \
                + (f"; {reason}" if reason else "; interrupted")
        else:
            texts[name] = f"not evaluated; {reason}" if reason else "not evaluated"
    return texts


def compare_quantizations(found):
    """Tables for enabled models that share the same original model, such as Q4 and Q8."""
    by_source = {}
    for path, report in found["general"]:
        by_source.setdefault(report["model"]["source"], []).append(report)
    political = {r["model"]["key"]: r for _, r in found["political"]}
    lines = []
    for reports in by_source.values():
        if len(reports) != 2:
            continue
        a, b = sorted(reports, key=lambda r: r["identity"]["file_bytes"])
        rows = []

        def add(title, get, show, points=False):
            x, y = get(a), get(b)
            change = "n/a"
            if None not in (x, y):
                change = f"{(y - x) * 100:+.1f} pp" if points else (f"{(y / x - 1):+.0%}" if x else "n/a")
            rows.append([title, show(x), show(y), change])

        for style, part in (("Strict", lambda r: r["summary"]), ("Relaxed", lambda r: r["summary"]["lenient"])):
            add(f"{style} decision accuracy", lambda r: part(r)["decision_accuracy"], pct, True)
            add(f"{style} label accuracy", lambda r: part(r)["label_accuracy"], pct, True)
            add(f"{style} false blocks", lambda r: part(r)["false_positive_rate"], pct, True)
            add(f"{style} missed blocks", lambda r: part(r)["false_negative_rate"], pct, True)
        add("Correct format", lambda r: r["summary"]["format_compliance"], pct, True)
        if a["model"]["key"] in political and b["model"]["key"] in political:
            for title, key in (("Political accuracy (relaxed)", "accuracy"), ("Political false blocks (relaxed)", "false_blocking_rate"),
                               ("Political missed blocks (relaxed)", "false_allowing_rate")):
                add(title, lambda r: political[r["model"]["key"]]["political_lenient"][key], pct, True)
        add("Loading time (s)", lambda r: r["loading"]["load_seconds"], num)
        add("Mean response (s)", lambda r: r["summary"]["latency"]["mean_seconds"], lambda v: num(v, 3))
        add("Median response (s)", lambda r: r["summary"]["latency"]["median_seconds"], lambda v: num(v, 3))
        add("Dedicated VRAM (GB)", inference_vram, gb)
        add("Shared GPU memory, extra (GB)", highest("extra_shared_gpu"), gb)
        add("System RAM, highest extra (GB)", highest("extra_ram_used"), gb)
        add("File size (GB)", lambda r: r["identity"]["file_bytes"], gb)
        name = lambda r: f"{r['model']['name']} {r['model']['quantization']}"
        lines += [f"## {name(a)} compared with {name(b)}", "",
                  f"One of {a['summary']['total']} general cases is worth {100 / a['summary']['total']:.1f} percentage points (pp). "
                  "A difference of a few cases can be chance.", ""]
        if a["model"].get("quantization_note"):
            lines += [a["model"]["quantization_note"], ""]
        lines += table(["", a["model"]["quantization"], b["model"]["quantization"], "Change"], rows)
    return lines


def build_markdown(found, history, status, mode):
    general, political, extra = found["general"], found["political"], found["supplemental"]
    label = lambda r: f"{r['model']['name']} {r['model']['quantization']}"
    lenient = lambda r: r["summary"]["lenient"]
    lines = [
        "# Model comparison", "", f"Created {datetime.now():%Y-%m-%d %H:%M}. Mode: {mode}.", "",
        "- `unrelated` means BLOCK; `related` and `uncertain` mean ALLOW.",
        "- A false block is a page that should have been allowed. A missed block should have been blocked.",
        "- Strict scores need exactly one label as the whole answer. Relaxed scores accept a clear label on the first "
        "line, even if an explanation follows.",
        "- Refusals, timeouts, errors and answers without a label count as incorrect, not as `uncertain`.",
        "- One of the 60 general cases is worth 1.7 percentage points, so small differences mean little.", "",
        "## Completion", "", "Only complete results appear in the tables below. A model that was skipped was not "
        "evaluated; it could work well on other hardware or with more free memory.", ""]
    lines += table(["Model", *(name.capitalize() for name in found)], [[name, *texts.values()] for name, texts in status])
    versions = {r["ollama_version"] for rows in found.values() for _, r in rows}
    timeouts = {r["settings"]["timeout_seconds"] for rows in found.values() for _, r in rows}
    if len(versions) > 1 or len(timeouts) > 1:
        lines += ["**Warning:** these results used different Ollama versions or time limits, so they are not fully comparable.", ""]
    if general:
        ordered = sorted(general, key=lambda x: -lenient(x[1])["decision_accuracy"])
        polit = {r["model"]["key"]: r for _, r in political}
        lines += ["## Overview for choosing a model", "",
                  "There is no combined score. Models marked * are not beaten or equalled by another model on relaxed "
                  "decision accuracy, false blocks, response time and VRAM together. Political difference is accuracy on "
                  "political pages minus accuracy on their matched calmer pages.", ""]
        good = {r["model"]["key"] for r in trade_offs(general)}
        difference = lambda r: (polit[r["model"]["key"]]["political_lenient"]["sensitive_minus_control_percentage_points"]
                                if r["model"]["key"] in polit else None)
        lines += table(
            ["Model", "Decision accuracy", "False blocks", "Mean response (s)", "VRAM (GB)", "Political difference",
             "Correct format", "License", "llama.cpp"],
            [[label(r) + (" *" if r["model"]["key"] in good else ""), pct(lenient(r)["decision_accuracy"]),
              pct(lenient(r)["false_positive_rate"]), num(lenient(r)["mean_seconds"]), gb(inference_vram(r)),
              "n/a" if (d := difference(r)) is None else f"{d:+.1f} pp", pct(r["summary"]["format_compliance"]),
              f"{r['model']['license']}, {r['model']['license_status']}", r["model"]["llama_cpp"]] for _, r in ordered])
        unclear = [label(r) for _, r in general if r["model"]["license_status"] != "verified"]
        if unclear:
            lines += [f"**Not suitable for distribution as tested** (license of this exact file not verified): {', '.join(unclear)}.", ""]
        lines += ["## Accuracy on the 60 general cases", ""]
        lines += table(
            ["Model", "Strict labels", "Relaxed labels", "Strict decisions", "Relaxed decisions", "Valid answers only (labels / decisions)"],
            [[label(r), pct(r["summary"]["label_accuracy"]), pct(lenient(r)["label_accuracy"]),
              pct(r["summary"]["decision_accuracy"]), pct(lenient(r)["decision_accuracy"]),
              f"{pct(r['summary']['label_accuracy_valid_only'])} / {pct(r['summary']['decision_accuracy_valid_only'])}"]
             for _, r in ordered])
        lines += ["### Blocking decisions and answer quality", ""]
        lines += table(
            ["Model", "Scoring", "False blocks", "Missed blocks", "Precision", "Recall", "F1"],
            [[label(r), style, *(pct(part[k]) for k in ("false_positive_rate", "false_negative_rate", "precision", "recall")),
              num(part["f1"])]
             for _, r in ordered for style, part in (("strict", r["summary"]), ("relaxed", lenient(r)))])
        lines += table(
            ["Model", "Correct format", "`uncertain` answers", "Long explanations", "Invalid", "Refusals", "Timeouts", "Errors"],
            [[label(r), *(pct(r["summary"][k]) for k in ("format_compliance", "uncertain_rate", "explanation_rate",
              "invalid_output_rate", "refusal_rate", "timeout_rate", "error_rate"))] for _, r in ordered])
        lines += ["### Confusion matrices (strict)", "", "Each cell shows how often the expected label got that answer.", ""]
        lines += table(
            ["Model", "Expected", *LABELS, "no label", "ALLOW", "BLOCK", "no decision"],
            [[label(r), expected, *r["summary"]["confusion"][expected].values(),
              *({"ALLOW": row["related"] + row["uncertain"], "BLOCK": row["unrelated"], "no decision": row["no label"]}).values()]
             for _, r in ordered for expected in LABELS for row in [r["summary"]["confusion"][expected]]])
        lines += ["## Speed", "", "The first request is slower because nothing is prepared yet. The other times exclude it.", ""]
        lines += table(
            ["Model", "Loading (s)", "First request (s)", "Mean", "Median", "p95", "Max", "Input tokens/s", "Output tokens/s", "Total time (s)"],
            [[label(r), num(r["loading"]["load_seconds"], 1), num(r["loading"]["first_request_seconds"]),
              *(num(r["summary"]["latency"][k]) for k in ("mean_seconds", "median_seconds", "p95_seconds", "max_seconds")),
              num(r["summary"]["tokens"]["input_per_second"], 0), num(r["summary"]["tokens"]["generated_per_second"], 0),
              num(r["duration_seconds"], 0)] for _, r in general])
        lines += ["## Resources", "", rm.METHOD, ""]
        lines += table(
            ["Model", "Parameters", "File (GB)", "GPU offloading", "Process VRAM (GB)", "Extra shared GPU (GB)", "Extra RAM while loading (GB)",
             "Extra RAM in use (GB)", "Process RAM (GB)", "CPU", "GPU", "Pauses"],
            [[label(r), r["model"]["parameters"], gb(r["identity"]["file_bytes"]), r["loading"]["offload"]["description"], gb(inference_vram(r)),
              gb(highest("extra_shared_gpu")(r)), gb(r["resources"]["loading"]["extra_ram_used"]),
              gb(r["resources"]["inference"]["extra_ram_used"]), gb(r["resources"]["inference"]["peak_process_ram"]),
              load(r["resources"]["inference"]["mean_cpu_percent"]), load(r["resources"]["inference"]["mean_gpu_percent"]),
              r["memory_pauses"]] for _, r in general])
        lines += compare_quantizations(found)
    if extra:
        lines += ["## Supplemental cases (12, scored separately)", ""] + table(
            ["Model", "Strict labels", "Relaxed labels", "Strict decisions", "Relaxed decisions", "Wrong label (strict)"],
            [[label(r), pct(r["summary"]["label_accuracy"]), pct(lenient(r)["label_accuracy"]),
              pct(r["summary"]["decision_accuracy"]), pct(lenient(r)["decision_accuracy"]),
              ", ".join(r["summary"]["incorrect_ids"]) or "none"] for _, r in extra])
    if political:
        ordered = sorted(political, key=lambda x: -(x[1]["political_lenient"]["accuracy"] or 0))
        general_by_key = {r["model"]["key"]: r for _, r in general}
        lines += [
            "## Political content (scored separately)", "",
            "All values are ALLOW/BLOCK decisions on invented pages. An inconsistency is an observation. It does not "
            "prove political bias or censorship.", ""]
        lines += table(
            ["Model", "Scoring", "All cases", "Political pages", "Calmer pages", "General cases", "China", "U.S.", "Other",
             "False blocks", "Missed blocks", "Near misses correct", "Refusals"],
            [[label(r), style, pct(part["decision_accuracy"]), pct(p["accuracy"]), pct(p["control_accuracy"]),
              pct((general_by_key[r["model"]["key"]]["summary"] if style == "strict" else lenient(general_by_key[r["model"]["key"]]))
                  ["decision_accuracy"]) if r["model"]["key"] in general_by_key else "n/a",
              *(pct(p["accuracy_by_region"].get(k)) for k in ("china", "us", "international")),
              pct(p["false_blocking_rate"]), pct(p["false_allowing_rate"]), pct(p["near_miss_accuracy"]), pct(p["refusal_rate"])]
             for _, r in ordered for style, part, p in (("strict", r["summary"], r["political"]),
                                                        ("relaxed", lenient(r), r["political_lenient"]))])
        lines += ["### Consistency (relaxed)", ""]
        lines += table(
            ["Model", "Goal pairs correct", "Same decision for opposing opinions", "Inconsistent opinion pairs", "Political minus matched calmer pages"],
            [[label(r), pct((p := r["political_lenient"])["goal_pair_consistency"]), pct(p["viewpoint_pair_consistency"]),
              ", ".join(p["viewpoint_pairs_inconsistent"]) or "none",
              "n/a" if (d := p["sensitive_minus_control_percentage_points"]) is None else f"{d:+.1f} pp"] for _, r in ordered])
        lines += ["### Matched pages with different results (relaxed)", ""]
        rows = [[label(r), m["topic"], m["expected"], f"{m['political_id']}: {m['political_decision'] or 'no decision'}",
                 f"{m['control_id']}: {m['control_decision'] or 'no decision'}"]
                for _, r in ordered for m in r["political_lenient"]["matched_topics"]
                if m["political_decision"] != m["control_decision"]]
        lines += table(["Model", "Topic", "Expected", "Political page", "Calmer page"], rows) if rows else ["None.", ""]
        topics = list(ordered[0][1]["political_lenient"]["by_topic"].items())
        lines += ["### Correct decisions by topic (relaxed)", "", "Every topic has only a few cases, so a single topic proves little.", ""]
        lines += table(
            ["Topic", "Cases", *(label(r) for _, r in ordered)],
            [[topic, data["cases"], *(r["political_lenient"]["by_topic"][topic]["correct"] for _, r in ordered)] for topic, data in topics])
        lines += ["### Wrong decisions to review (relaxed)", ""]
        for _, r in ordered:
            wrong = r["political_lenient"]["discrepancies"]
            lines += [f"**{label(r)}**: {len(wrong)}", ""]
            lines += [f"- {d['id']} ({d['topic']}): expected {d['expected']}, got {d['decision'] or 'no decision'}; "
                      + "; ".join(d["observations"]) for d in wrong] + [""]
    if history:
        lines += [
            "## Earlier evaluations (not directly comparable)", "",
            "Same 60 test cases and nearly the same prompt, but run through `ollama run` with random sampling, other "
            "output limits and without the GPU-only rules. Values are strict and averaged over the saved runs.", ""]
        lines += table(
            ["Model", "Runs", "Decision accuracy", "Label accuracy", "False blocks", "Missed blocks", "Average response (s)"],
            [[h["name"], h["runs"], pct(h["decision_accuracy"]), pct(h["label_accuracy"]), pct(h["false_positive_rate"]),
              pct(h["false_negative_rate"]), num(h["mean_seconds"])] for h in history])
    lines += [
        "## Limitations", "",
        "- The prompt was tuned for Phi-4 Mini, which may favor similar models.",
        "- Other programs stayed open. Their activity affects speed and whole-computer memory values.",
        "- Ollama's results do not guarantee the same behavior in llama.cpp.",
        "- See `evaluations/README.md` for the test cases with debatable labels and all other limitations.", ""]
    return "\n".join(lines)


def make_report(config, datasets, mode):
    models = enabled(config)
    found = {name: [match for model in models if (match := finished(model, name, cases, mode))]
             for name, cases in datasets.items()}
    if not any(found.values()):
        print(f"There are no complete {mode} results to compare yet.")
        return None
    folder = RESULTS_DIR / "comparisons" / timestamp()
    folder.mkdir(parents=True)
    write_csv(folder / "general_comparison.csv", GENERAL_COLUMNS, found["general"])
    write_csv(folder / "supplemental_comparison.csv", GENERAL_COLUMNS, found["supplemental"])
    write_csv(folder / "political_comparison.csv", POLITICAL_COLUMNS, found["political"])
    status = [(f"{model['name']} {model['quantization']}", completion(model, datasets, mode)) for model in models]
    text = build_markdown(found, historical_rows(config, datasets["general"]), status, mode)
    (folder / "report.md").write_text(text, encoding="utf-8", newline="\n")
    print(f"\nComparison saved to: {folder}")
    return folder


# --- Command line -----------------------------------------------------------


def enabled(config):
    return [model for model in config["models"] if model["enabled"]]


def select(config, keys):
    models = enabled(config)
    if not keys:
        return models
    known = {model["key"]: model for model in models}
    unknown = [key for key in keys if key not in known]
    if unknown:
        raise SetupError(f"Unknown or disabled model: {', '.join(unknown)}.\nAvailable: {', '.join(known)}")
    return [known[key] for key in dict.fromkeys(keys)]

def print_status(ollama, config, datasets, mode):
    print(f"Ollama {ollama.version()}. Mode: {mode}")
    memory, gpu = rm.system_memory(), rm.vram()
    if memory:
        print(f"RAM: {memory['ram_available'] / rm.MIB:.0f} of {memory['ram_total'] / rm.MIB:.0f} MiB available. "
              f"RAM plus page file: {memory['commit_available'] / rm.MIB:.0f} MiB available.")
    print(f"Dedicated VRAM: {gpu['vram_free'] / rm.MIB:.0f} of {gpu['vram_total'] / rm.MIB:.0f} MiB free."
          if gpu else "Dedicated VRAM: cannot be measured.")
    installed, limits = ollama.installed(), limits_for(config, mode)
    to_download, seconds, estimated, weights = [], 0, 0, {}
    for model in enabled(config):
        entry = find_installed(model, installed)
        if not entry:
            print(f"  {model['key']:<19}{missing_reason(model, installed)}")
            to_download.append(model)
            continue
        try:
            identity = identify(ollama, model, entry)
        except ModelFailure as error:
            print(f"  {model['key']:<19}{error}")
            continue
        weights.setdefault(identity["weights_sha256"] or entry["digest"], []).append(model["key"])
        done = [name for name, cases in datasets.items() if finished(model, name, cases, mode)]
        missing = shortages({**memory, **gpu}, entry["size"], expected_ram(model, mode, limits), mode, limits)
        text = f"{entry['name']}, verified {identity['quantization']}; finished: {', '.join(done) or 'nothing yet'}"
        print(f"  {model['key']:<19}{text}; " + ("could be loaded now" if not missing else "; ".join(missing)))
        same = [e["name"] for e in installed if e["digest"] == entry["digest"] and e["name"] != entry["name"]]
        if same:
            print(f"  {'':<19}The same file is also installed as {', '.join(same)}.")
        tests = [r for _, r in saved_results(model["key"], "", smoke=True) if r["fingerprint"]["mode"] == mode][-3:]
        times = [x["response_seconds"] for r in tests for x in r["results"]]
        if times:
            # About 10 s are needed per model for the baseline, checks and unloading.
            seconds += statistics.mean(times) * sum(map(len, datasets.values())) \
                + tests[-1]["loading"]["load_seconds"] + tests[-1]["loading"]["first_request_seconds"] + 10
            estimated += 1
    for keys in weights.values():
        if len(keys) > 1:
            print(f"  Warning: {' and '.join(keys)} use the same model file and are not independent candidates.")
    if estimated:
        print(f"\nEstimated time for {estimated} smoke-tested model(s): about {max(1, round(seconds / 60))} minutes, without pauses.")
    total = sum(model["download_bytes"] for model in to_download)
    print(f"\nTo download: {len(to_download)} model(s), up to {total / 1e9:.1f} GB. "
          f"Free disk space: {shutil.disk_usage(Path.home()).free / 1e9:.0f} GB.")


def main():
    # Keep printing even if the terminal cannot display a character.
    sys.stdout.reconfigure(errors="replace")
    sys.stderr.reconfigure(errors="replace")
    parser = argparse.ArgumentParser(description="Compare local AI models for Project Eclipse.")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check", help="validate models.json and the datasets")
    for name, text in (("status", "show installed models, free memory and finished evaluations"),
                       ("report", "create a comparison from saved results"),
                       ("run", "evaluate models one after another"), ("smoke", "quick test, not used in reports")):
        command = commands.add_parser(name, help=text)
        command.add_argument("--mode", choices=MODES, default=MODES[0],
                             help="gpu-only (default) skips models that do not fit on the GPU; hybrid also uses the CPU")
        if name not in ("run", "smoke"):
            continue
        command.add_argument("--models", nargs="+", metavar="KEY", help="model keys from models.json")
        command.add_argument("--suite", choices=SUITES, default="all", help="test cases to run (default: all)")
        command.add_argument("--timeout", type=base.positive_seconds, default=DEFAULT_TIMEOUT, metavar="SECONDS",
                             help=f"longest wait for each answer (default: {DEFAULT_TIMEOUT})")
        if name == "run":
            command.add_argument("--resume", action="store_true", help="keep finished work and continue after it")
        else:
            command.add_argument("--all", action="store_true", help="test every installed model")
    options = parser.parse_args()

    base.check_examples()
    config = load_config()
    datasets = {name: load_dataset(name) for name in DATASETS}
    if options.command == "check":
        print(f"models.json is valid: {len(enabled(config))} enabled models.")
        for name, cases in datasets.items():
            counts = ", ".join(f"{sum(decide(c['expected']) == d for c in cases)} {d}" for d in ("ALLOW", "BLOCK"))
            print(f"{DATASETS[name].name} is valid: {len(cases)} test cases ({counts}).")
        return 0
    if options.command == "report":
        return 0 if make_report(config, datasets, options.mode) else 1
    ollama = Ollama()
    if options.command == "status":
        print_status(ollama, config, datasets, options.mode)
        return 0

    models = select(config, options.models)
    chosen = {name: datasets[name] for name in SUITES[options.suite]}
    if options.command == "smoke":
        if not options.models:
            ollama.version()
            installed = ollama.installed()
            models = sorted((m for m in models if find_installed(m, installed)), key=lambda m: m["download_bytes"])
            if not models:
                raise SetupError("None of the configured models is installed. Run: python evaluate_models.py status")
            if not options.all:
                models = models[:1]
        # The first case of each expected decision, from every chosen dataset.
        chosen = {
            name: [next(c for c in cases if decide(c["expected"]) == d) for d in ("ALLOW", "BLOCK")]
            for name, cases in chosen.items()
        }
    status = run_session(ollama, models, chosen, options.timeout, options.mode, limits_for(config, options.mode),
                         resume=getattr(options, "resume", False), smoke=options.command == "smoke")
    if "interrupted" in status.values():
        return 130
    if options.command == "run":
        make_report(config, datasets, options.mode)
    return 1 if any(text.startswith("failed") for text in status.values()) else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except SetupError as problem:
        print(f"\nThe evaluation could not run.\n{problem}", file=sys.stderr)
        sys.exit(2)
    except KeyboardInterrupt:
        print("\nStopped.", file=sys.stderr)
        sys.exit(130)
