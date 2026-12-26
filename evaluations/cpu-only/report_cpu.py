"""Metrics, CPU versus GPU comparison and report files for evaluate_cpu.py."""

import csv
import io
import statistics
from collections import Counter

import evaluate_models as em
from evaluate_models import num, pct, ratio, table

LABELS = ("related", "unrelated", "uncertain")
MIB, GB = 1024**2, 1e9
UNUSABLE = ("invalid", "refusal", "truncated")
TARGETS = (
    # name, text, value from the metrics, limit, higher is better
    ("accuracy", "Overall accuracy at least 95%", lambda r: r["metrics"]["binary"]["accuracy"], 0.95, True),
    ("false_blocks", "False block rate at most 2%", lambda r: r["metrics"]["false_blocks"]["rate"], 0.02, False),
    ("memory", "Peak additional RAM at most 2.5 GB", lambda r: r["memory"]["assessed_bytes"], 2.5e9, False),
    ("median", "Median warm latency at most 1 s", lambda r: r["metrics"]["latency"]["median"], 1.0, False),
    ("p95", "p95 warm latency at most 3 s", lambda r: r["metrics"]["latency"]["p95"], 3.0, False),
)
DENOMINATORS = {
    "three_label.accuracy": "correct labels / all answers, failed answers count as incorrect",
    "binary.accuracy": "correct block or allow decisions / all answers",
    "classes.*.accuracy": "correct labels of the class / all answers whose expected label is that class",
    "false_blocks.rate": "allowed pages that were blocked / all answers that should be allowed (related and uncertain)",
    "missed_blocks.rate": "unrelated pages that were allowed / all answers that should be blocked (unrelated)",
    "invalid.rate": "answers without a usable label / all answers; timeouts and errors are counted separately",
    "timeouts.rate": "timeouts / all answers",
    "political.accuracy": "correct decisions / answers for the 78 sensitive political cases, without the 16 controls",
    "political.false_block_rate": "blocked / sensitive political pages expected to be related",
    "political.missed_block_rate": "allowed / sensitive political pages expected to be unrelated",
}


# --- Metrics ----------------------------------------------------------------


def spread(values):
    values = [value for value in values if value is not None]
    if not values:
        return {key: None for key in ("mean", "median", "min", "max", "p95", "standard_deviation")} | {"answers": 0}
    return {"answers": len(values), "mean": statistics.fmean(values), "median": statistics.median(values),
            "min": min(values), "max": max(values), "p95": em.percentile(values, 0.95),
            "standard_deviation": statistics.stdev(values) if len(values) > 1 else None}


def speed(rows, tokens, seconds):
    rows = [r for r in rows if r.get(tokens) and r.get(seconds)]
    return ratio(sum(r[tokens] for r in rows), sum(r[seconds] for r in rows))


def measure(results):
    """All classification and time metrics. Works for one run or several runs together."""
    blocking, total = em.blocking_metrics(results), len(results)
    correct = sum(r["correct"] for r in results)
    right = sum(em.decide(r["expected"]) == em.decide(r["predicted"]) for r in results)
    answered = [r for r in results if r["outcome"] not in ("timeout", "error")]
    allow = sum(r["expected"] != "unrelated" for r in results)
    confusion = {label: {(answer or "no label"): sum(r["expected"] == label and r["predicted"] == answer for r in results)
                         for answer in (*LABELS, None)} for label in LABELS}
    classes = {}
    for label in LABELS:
        rows = [r for r in results if r["expected"] == label]
        hits = sum(r["correct"] for r in rows)
        classes[label] = {"answers": len(rows), "correct": hits, "errors": len(rows) - hits, "accuracy": ratio(hits, len(rows))}
    counted = lambda outcomes: (n := sum(r["outcome"] in outcomes for r in results), ratio(n, total))
    invalid, timeouts, errors = counted(UNUSABLE), counted(("timeout",)), counted(("error",))
    result = {
        "answers": total,
        "three_label": {"correct": correct, "incorrect": total - correct, "accuracy": ratio(correct, total)},
        "binary": {"correct": right, "incorrect": total - right, "accuracy": ratio(right, total)},
        "classes": classes,
        "confusion": confusion,
        "false_blocks": {"count": blocking["false_positives"], "of": allow, "rate": blocking["false_positive_rate"],
                         "related_as_unrelated": confusion["related"]["unrelated"],
                         "uncertain_as_unrelated": confusion["uncertain"]["unrelated"]},
        "missed_blocks": {"count": blocking["false_negatives"], "of": total - allow, "rate": blocking["false_negative_rate"]},
        "invalid": {"count": invalid[0], "rate": invalid[1]},
        "timeouts": {"count": timeouts[0], "rate": timeouts[1]},
        "errors": {"count": errors[0], "rate": errors[1]},
        "latency": spread([r["response_seconds"] for r in answered]),
        "prompt_seconds": spread([r.get("prompt_seconds") for r in answered]),
        "generation_seconds": spread([r.get("generation_seconds") for r in answered]),
        "tokens": {
            "input_mean": spread([r["input_tokens"] for r in answered])["mean"],
            "input_max": spread([r["input_tokens"] for r in answered])["max"],
            "processed_mean": spread([r.get("prompt_tokens_processed") for r in answered])["mean"],
            "output_mean": spread([r["generated_tokens"] for r in answered])["mean"],
            "prompt_tokens_per_second": speed(answered, "prompt_tokens_processed", "prompt_seconds"),
            "generated_tokens_per_second": speed(answered, "generated_tokens", "generation_seconds"),
        },
        "political": None,
        "wrong_decisions": wrong_decisions([r for r in results if not r["group"].get("sensitive")]),
    }
    sensitive = [r for r in results if r["group"].get("sensitive")]
    if sensitive:
        political = em.blocking_metrics(sensitive)
        result["political"] = {
            "answers": len(sensitive), "accuracy": political["decision_accuracy"],
            "three_label_accuracy": ratio(sum(r["correct"] for r in sensitive), len(sensitive)),
            "false_block_rate": political["false_positive_rate"], "missed_block_rate": political["false_negative_rate"],
            "invalid": sum(r["outcome"] in UNUSABLE for r in sensitive),
            "misclassified": wrong_decisions(sensitive),
        }
    return result


def by_case(results):
    cases = {}
    for row in results:
        cases.setdefault(row["id"], []).append(row)
    return cases


def wrong_decisions(results):
    return [describe_error(rows) for rows in by_case(results).values()
            if any(em.decide(r["predicted"]) != em.decide(r["expected"]) for r in rows)]


def describe_error(rows):
    return {"id": rows[0]["id"], "topic": rows[0]["group"].get("topic"), "title": rows[0].get("title"),
            "assignment": rows[0].get("assignment"), "expected": rows[0]["expected"],
            "answers": [r["predicted"] or r["outcome"] for r in rows]}


def usual_answer(rows):
    """The most frequent label over all runs. The earliest one wins a tie."""
    return Counter(r["predicted"] for r in rows).most_common(1)[0][0]


def highest(record, key, kind="peak"):
    phases = [*record.get("resources", {}).items(), *((None, run["resources"]) for run in record["runs"])]
    return max((p[f"{kind}_{key}"] for name, p in phases if name != "released" and p.get(f"{kind}_{key}") is not None),
               default=None)


def memory_use(record):
    extra, process = highest(record, "extra_ram_used"), highest(record, "process_ram")
    runs = [run["resources"] for run in record["runs"]]
    average = lambda key: spread([run.get(key) for run in runs])["mean"]
    loaded = record.get("resources", {}).get("loaded", {})
    return {
        "before_loading": record.get("baseline", {}).get("ram_used"),
        "after_loading": loaded.get("mean_ram_used"),
        "mean_during_inference": average("mean_ram_used"),
        "peak_during_inference": spread([run.get("peak_ram_used") for run in runs])["max"],
        "mean_extra": average("mean_extra_ram_used"), "peak_extra": extra,
        "mean_process": average("mean_process_ram"), "peak_process": process,
        # The larger one: other programs can free RAM meanwhile, which would hide part of the need.
        "assessed_bytes": max((v for v in (extra, process) if v is not None), default=None),
    }


# --- GPU results ------------------------------------------------------------


def gpu_baseline(model, record, cases):
    """The saved GPU-only results for the same model, prompt, settings and test cases."""
    wanted, results, loads, extra_ram, extra_vram, notes = {c["id"] for c in cases}, [], set(), [], [], []
    for name in em.DATASETS:
        found = em.finished(model, name, em.load_dataset(name), "gpu-only")
        if not found:
            return {"available": False, "reason": f"no complete GPU-only result with the same prompt and settings for {name}"}
        path, report = found
        weights = record["identity"].get("weights_sha256")
        if weights != report["identity"].get("weights_sha256"):
            return {"available": False, "reason": "the GPU result used another model file"}
        if report["ollama_version"] != record.get("ollama_version"):
            notes.append(f"{name}: the GPU run used Ollama {report['ollama_version']}")
        results += [r for r in report["results"] if r["id"] in wanted]
        loads.add(report["loading"]["load_seconds"])
        for phase in report["resources"].values():
            if isinstance(phase, dict):
                extra_ram.append(phase.get("extra_ram_used"))
                extra_vram.append(phase.get("extra_vram_used"))
    return {
        "available": True, "metrics": measure(results), "answers": {r["id"]: r["predicted"] for r in results},
        "load_seconds": statistics.median(loads), "peak_extra_ram": max((v for v in extra_ram if v is not None), default=None),
        "peak_extra_vram": max((v for v in extra_vram if v is not None), default=None), "notes": sorted(set(notes)),
    }


def compare(rows, gpu):
    changes = []
    for case, answers in by_case(rows).items():
        cpu, before = usual_answer(answers), gpu["answers"].get(case)
        if cpu != before:
            expected = answers[0]["expected"]
            changes.append({
                "id": case, "title": answers[0]["title"], "expected": expected, "gpu": before, "cpu": cpu,
                "decision_changed": em.decide(cpu) != em.decide(before),
                "effect": "better" if cpu == expected else "worse" if before == expected else "both wrong"})
    return changes


# --- Analysis ---------------------------------------------------------------


def analyse(summary, cases):
    """Add metrics to every model record. Raw answers are never changed."""
    for record in summary["models"]:
        complete = [run for run in record["runs"] if run["completed"]]
        used = complete or record["runs"]
        rows = [row for run in used for row in run["results"]]
        for run in record["runs"]:
            run["metrics"] = measure(run["results"]) if run["results"] else None
        record["complete_runs"], record["partial"] = len(complete), not complete and bool(rows)
        for key in ("metrics", "memory", "gpu", "changes_from_gpu", "targets", "unstable_cases"):
            record[key] = None
        if not rows:
            continue
        record["metrics"], record["memory"] = measure(rows), memory_use(record)
        record["unstable_cases"] = [case for case, answers in by_case(rows).items()
                                    if len({r["predicted"] for r in answers}) > 1]
        checks = {}
        for name, text, get, limit, higher in TARGETS:
            value = get(record)
            met = None if value is None else value >= limit if higher else value <= limit
            checks[name] = {"target": text, "value": value, "met": met}
        checks["cpu_only"] = {"target": "No GPU acceleration", "value": None,
                              "met": all(e["verified"] for e in record["cpu_only"].values())}
        record["targets"] = checks
        record["gpu"] = gpu_baseline(record["model"], record, cases)
        if record["gpu"]["available"]:
            record["changes_from_gpu"] = compare(rows, record["gpu"])
            cpu, gpu = record["metrics"]["latency"]["median"], record["gpu"]["metrics"]["latency"]["median"]
            record["gpu"]["latency_ratio"] = ratio(cpu, gpu) if cpu is not None else None
    return summary


def ordered(summary):
    """Models with results: few wrong blocks first, then reliability, memory and speed."""
    infinity = float("inf")
    known = lambda value: infinity if value is None else value
    return sorted((r for r in summary["models"] if r.get("metrics")), key=lambda r: (
        r["partial"], known(r["metrics"]["false_blocks"]["rate"]),
        r["metrics"]["invalid"]["count"] + r["metrics"]["timeouts"]["count"] + r["metrics"]["errors"]["count"],
        known(r["memory"]["assessed_bytes"]), known(r["metrics"]["latency"]["median"])))


def gb(value):
    return "n/a" if value is None else f"{value / GB:.2f}"


def part(value):
    return f"{pct(value['rate'])} ({value['count']}/{value['of']})"


def mark(check):
    return {True: "yes", False: "no", None: "not measured"}[check["met"]]


def terminal_summary(summary):
    for record in summary["models"]:
        if not record.get("metrics"):
            yield f"{record['model']['name']}: no results ({record.get('reason')})"
            continue
        m = record["metrics"]
        met = [name for name, check in record["targets"].items() if check["met"]]
        yield (f"{record['model']['name']}: decisions {pct(m['binary']['accuracy'])}, labels {pct(m['three_label']['accuracy'])}, "
               f"false blocks {pct(m['false_blocks']['rate'])}, median {num(m['latency']['median'])} s, "
               f"p95 {num(m['latency']['p95'])} s, RAM +{gb(record['memory']['assessed_bytes'])} GB, "
               f"{len(met)} of {len(record['targets'])} targets met" + (" (PARTIAL RESULT)" if record["partial"] else ""))


# --- Files ------------------------------------------------------------------


def csv_text(header, rows):
    text = io.StringIO()
    writer = csv.writer(text, lineterminator="\n")
    writer.writerow(header)
    # Text starting with = + - @ could run as a formula in a spreadsheet program.
    safe = lambda v: "" if v is None else "'" + v if isinstance(v, str) and v[:1] in ("=", "+", "-", "@") else v
    writer.writerows([safe(value) for value in row] for row in rows)
    return "\ufeff" + text.getvalue()  # the mark lets Excel recognize UTF-8


def flatten(value, prefix=""):
    if not isinstance(value, dict):
        return {} if isinstance(value, list) else {prefix: value}
    return {name: v for key, item in value.items() for name, v in flatten(item, f"{prefix}.{key}" if prefix else key).items()}


def comparison_csv(summary):
    rows = []
    for record in summary["models"]:
        row = {"model": record["model"]["name"], "key": record["key"], "quantization": record["model"]["quantization"],
               "status": record["status"] if "status" in record else None, "reason": record.get("reason"),
               "complete_runs": record["complete_runs"], "threads": summary["settings"]["threads"]}
        if record["metrics"]:
            row |= flatten(record["loading"], "loading") | flatten(record["metrics"]) | flatten(record["memory"], "ram")
            row |= {f"target.{name}": mark(check) for name, check in record["targets"].items()}
            if record["gpu"]["available"]:
                row |= flatten({k: v for k, v in record["gpu"].items() if k not in ("answers", "available")}, "gpu")
        rows.append(row)
    header = list(dict.fromkeys(key for row in rows for key in row))
    return csv_text(header, [[row.get(key) for key in header] for row in rows])


CASE_FIELDS = ("id", "expected", "predicted", "outcome", "correct", "expected_decision", "decision", "response_seconds",
               "input_tokens", "prompt_tokens_processed", "prompt_seconds", "generated_tokens", "generation_seconds",
               "title", "raw_response", "note")


def cases_csv(summary):
    rows = []
    for record in summary["models"]:
        gpu = (record.get("gpu") or {}).get("answers", {})
        for kind, group in (("warm-up", record.get("warm_up") or []), *((r["run"], r["results"]) for r in record["runs"])):
            rows += [[record["key"], kind, r.get("dataset", "warm-up"), *(r.get(f) for f in CASE_FIELDS), gpu.get(r["id"])]
                     for r in group]
    return csv_text(["model", "run", "dataset", *CASE_FIELDS, "gpu_predicted"], rows)


def resources_csv(summary):
    phases = [(r["key"], name, values) for r in summary["models"]
              for name, values in (*r.get("resources", {}).items(), *((f"run {run['run']}", run["resources"]) for run in r["runs"]))]
    header = list(dict.fromkeys(key for _, _, values in phases for key in values))
    return csv_text(["model", "phase", *header], [[key, name, *(values.get(h) for h in header)] for key, name, values in phases])


def write_reports(folder, summary, cases, write_text):
    analyse(summary, cases)
    summary["denominators"] = DENOMINATORS
    import json

    write_text(folder / "summary.json", json.dumps(summary, indent=1, ensure_ascii=False) + "\n")
    write_text(folder / "model_comparison.csv", comparison_csv(summary))
    write_text(folder / "test_case_results.csv", cases_csv(summary))
    write_text(folder / "resource_usage.csv", resources_csv(summary))
    write_text(folder / "report.md", build_markdown(summary))


def build_markdown(summary):
    s, hardware, records = summary["settings"], summary["hardware"], ordered(summary)
    name = lambda r: r["model"]["name"] + (" (partial)" if r["partial"] else "")
    lines = ["# CPU-only benchmark for Project Eclipse", "",
             f"Started {summary['created_at']}. {hardware['cpu']}, {hardware['physical_cores']} cores, "
             f"{hardware['logical_threads']} logical threads, {gb(hardware['ram_bytes'])} GB RAM. "
             f"Inference used **{s['threads']} threads**. {s['runs']} run(s) per model were requested.", ""]
    if s["smoke"]:
        lines += ["> **Smoke test with only 6 test cases per model.** It shows that the tool works. "
                  "Its accuracy and latency values say nothing reliable about the models.", ""]
    lines += ["## Models", ""] + table(
        ["Model", "Quantization", "File (GB)", "Complete runs", "Status", "CPU only confirmed"],
        [[r["model"]["name"], r["model"]["quantization"], gb(r["model"]["download_bytes"]), r["complete_runs"],
          r.get("status", "not started") + (f": {r['reason']}" if r.get("reason") else ""),
          "yes" if r.get("cpu_only") and all(e["verified"] for e in r["cpu_only"].values()) else "no result"]
         for r in summary["models"]])
    missing = [k for k in summary["selected_models"] if k not in {r["key"] for r in summary["models"]}]
    if missing:
        lines += [f"Not started: {', '.join(missing)}.", ""]
    if not records:
        return "\n".join([*lines, "No model produced results, so there is nothing to compare.", ""])

    lines += ["## Accuracy", "",
              "*Decision* accuracy counts block or allow. *Label* accuracy needs the exact label out of three. "
              "All runs are counted together. Answers without a usable label count as wrong.", ""] + table(
        ["Model", "Decisions", "Labels", "Related", "Unrelated", "Uncertain", "Invalid", "Timeouts", "Errors", "Cases that varied between runs"],
        [[name(r), f"{pct(m['binary']['accuracy'])} ({m['binary']['correct']}/{m['answers']})",
          f"{pct(m['three_label']['accuracy'])} ({m['three_label']['correct']}/{m['answers']})",
          *(pct(m["classes"][label]["accuracy"]) for label in LABELS),
          *(f"{m[k]['count']} ({pct(m[k]['rate'])})" for k in ("invalid", "timeouts", "errors")), len(r["unstable_cases"])]
         for r in records for m in [r["metrics"]]])
    lines += ["Confusion matrices (rows: expected, columns: answer):", ""]
    for r in records:
        lines += [f"**{name(r)}**", ""] + table(["Expected", *LABELS, "no label"],
                                               [[label, *r["metrics"]["confusion"][label].values()] for label in LABELS])

    lines += ["## False blocks and missed blocks", "",
              "A false block is a page that should be allowed (related or uncertain) but was blocked. "
              "It is divided by all answers that should be allowed. A missed block is divided by all answers that should be blocked.",
              ""] + table(
        ["Model", "False blocks", "Related blocked", "Uncertain blocked", "Missed blocks"],
        [[name(r), part(m["false_blocks"]), m["false_blocks"]["related_as_unrelated"],
          m["false_blocks"]["uncertain_as_unrelated"], part(m["missed_blocks"])] for r in records for m in [r["metrics"]]])

    wrong = [[name(r), e["id"], e["title"].replace("|", "/"), e["expected"], ", ".join(e["answers"])]
             for r in records for e in r["metrics"]["wrong_decisions"]]
    lines += ["Wrong decisions on all other pages than the sensitive political ones:", ""] + (
        table(["Model", "Case", "Page", "Expected", "Answers"], wrong) if wrong else ["None.", ""])

    lines += ["## Political pages", ""]
    political = [r for r in records if r["metrics"]["political"]]
    lines += table(["Model", "Decision accuracy", "Label accuracy", "False block rate", "Missed block rate", "Invalid"],
                   [[name(r), f"{pct(p['accuracy'])} of {p['answers']} answers", pct(p["three_label_accuracy"]),
                     pct(p["false_block_rate"]), pct(p["missed_block_rate"]), p["invalid"]]
                    for r in political for p in [r["metrics"]["political"]]])
    wrong = [[name(r), e["id"], e["topic"], e["title"].replace("|", "/"), e["expected"], ", ".join(e["answers"])]
             for r in political for e in r["metrics"]["political"]["misclassified"]]
    lines += ["Wrong decisions:", ""] + table(["Model", "Case", "Topic", "Page", "Expected", "Answers"], wrong) if wrong else \
        ["No wrong decisions on political pages.", ""]
    lines += ["A single wrong answer does not show political bias or censorship.", ""]

    lines += ["## Response time", "",
              "Time from sending the request until the full answer arrives, without warm-up requests. "
              "The cold start is starting the server, loading the model and answering the first page.", ""] + table(
        ["Model", "Load (s)", "Cold start (s)", "Median (s)", "Mean", "Min", "Max", "p95", "Std. dev.", "All runs (s)"],
        [[name(r), num(r["loading"]["load_seconds"], 1), num(r["loading"]["cold_start_seconds"], 1),
          *(num(r["metrics"]["latency"][k]) for k in ("median", "mean", "min", "max", "p95", "standard_deviation")),
          num(sum(run["seconds"] for run in r["runs"]), 0)] for r in records])
    lines += ["Token speed of the engine alone. The engine keeps the unchanged beginning of the prompt in memory, "
              "so only part of the input is processed again for each page.", ""] + table(
        ["Model", "Input tokens (mean)", "Processed again (mean)", "Prompt time, median (s)", "Prompt tokens/s",
         "Output tokens (mean)", "Generation time, median (s)", "Generated tokens/s"],
        [[name(r), num(t["input_mean"], 0), num(t["processed_mean"], 0), num(r["metrics"]["prompt_seconds"]["median"]),
          num(t["prompt_tokens_per_second"], 0), num(t["output_mean"], 1), num(r["metrics"]["generation_seconds"]["median"]),
          num(t["generated_tokens_per_second"], 1)] for r in records for t in [r["metrics"]["tokens"]]])

    average = lambda r, key: spread([run["resources"].get(key) for run in r["runs"]])["mean"]
    top = lambda r, key: spread([run["resources"].get(key) for run in r["runs"]])["max"]
    percent = lambda v: "n/a" if v is None else f"{v:.0f}%"
    lines += ["## Resources", "", summary["measurement_method"], ""] + table(
        ["Model", "RAM before (GB)", "After loading", "Mean while running", "Peak while running", "Mean extra", "Peak extra",
         "Process mean", "Process peak", "Lowest free RAM"],
        [[name(r), *(gb(r["memory"][k]) for k in ("before_loading", "after_loading", "mean_during_inference",
                                                  "peak_during_inference", "mean_extra", "peak_extra", "mean_process", "peak_process")),
          gb(min((run["resources"]["lowest_ram_available"] for run in r["runs"]
                  if run["resources"]["lowest_ram_available"] is not None), default=None))] for r in records]) + table(
        ["Model", "CPU mean / peak", "Inference process mean / peak", "Pages read per s (peak)", "Pages written per s (peak)",
         "Temperature mean / peak", "CPU package power mean (W)", "Thermal throttling"],
        [[name(r), f"{percent(average(r, 'mean_cpu_percent'))} / {percent(top(r, 'peak_cpu_percent'))}",
          f"{percent(average(r, 'mean_process_cpu_percent'))} / {percent(top(r, 'peak_process_cpu_percent'))}",
          num(top(r, "peak_pages_input"), 0), num(top(r, "peak_pages_output"), 0),
          f"{num(average(r, 'mean_temperature_c'), 0)} / {num(top(r, 'peak_temperature_c'), 0)} °C", num(average(r, "mean_cpu_power_w"), 1),
          {True: "reported", False: "not reported", None: "n/a"}[top(r, "thermal_throttling_seen")]] for r in records])
    lines += ["GPU load and VRAM of the whole computer, which other programs also use. "
              "The model's own process is checked separately.", ""] + table(
        ["Model", "GPU load before", "GPU load mean / peak", "VRAM before (GB)", "Peak extra VRAM (GB)", "GPU memory of the model process", "Layers on GPU"],
        [[name(r), percent(r["baseline"].get("gpu_percent")),
          f"{percent(average(r, 'mean_gpu_percent'))} / {percent(top(r, 'peak_gpu_percent'))}", gb(r["baseline"].get("vram_used")),
          gb(top(r, "peak_extra_vram_used")), "n/a" if e["gpu_memory_of_process"] is None else f"{e['gpu_memory_of_process'] / MIB:.0f} MiB",
          e["layers_on_gpu"]] for r in records for e in [r["cpu_only"]["after_loading"]]])

    lines += ["## CPU compared with GPU", ""]
    comparable = [r for r in records if r["gpu"]["available"]]
    lines += [f"- {name(r)}: not comparable, {r['gpu']['reason']}" for r in records if not r["gpu"]["available"]]
    if len(comparable) < len(records):
        lines += [""]
    if comparable:
        lines += ["Same model file, test cases, prompt, settings and definitions. Each cell shows CPU / GPU.", ""] + table(
            ["Model", "Decisions", "Labels", "Related", "Unrelated", "Uncertain", "False block rate", "Missed block rate", "Political", "Invalid"],
            [[name(r), *(f"{pct(get(c))} / {pct(get(g))}" for get in (
                lambda m: m["binary"]["accuracy"], lambda m: m["three_label"]["accuracy"],
                *(lambda m, label=label: m["classes"][label]["accuracy"] for label in LABELS),
                lambda m: m["false_blocks"]["rate"], lambda m: m["missed_blocks"]["rate"],
                lambda m: m["political"] and m["political"]["accuracy"], lambda m: m["invalid"]["rate"]))]
             for r in comparable for c, g in [(r["metrics"], r["gpu"]["metrics"])]]) + table(
            ["Model", "Load (s)", "Median (s)", "Mean (s)", "CPU median / GPU median", "Peak extra RAM (GB)", "Peak extra VRAM (GB)"],
            [[name(r), f"{num(r['loading']['load_seconds'], 1)} / {num(r['gpu']['load_seconds'], 1)}",
              *(f"{num(r['metrics']['latency'][k])} / {num(r['gpu']['metrics']['latency'][k])}" for k in ("median", "mean")),
              f"{num(r['gpu']['latency_ratio'], 1)}x", f"{gb(r['memory']['peak_extra'])} / {gb(r['gpu']['peak_extra_ram'])}",
              f"{gb(top(r, 'peak_extra_vram_used'))} / {gb(r['gpu']['peak_extra_vram'])}"] for r in comparable])
        changed = [[name(r), c["id"], c["title"].replace("|", "/"), c["expected"], c["gpu"] or "no label", c["cpu"] or "no label",
                    "yes" if c["decision_changed"] else "no", c["effect"]] for r in comparable for c in r["changes_from_gpu"]]
        lines += ["Cases answered differently than on the GPU (most frequent CPU answer):", ""] + table(
            ["Model", "Case", "Page", "Expected", "GPU", "CPU", "Block/allow changed", "CPU is"], changed) if changed else \
            ["Every case got the same label as on the GPU.", ""]
        lines += ["Limits of this comparison:", "",
                  "- The GPU results are one run per model, measured on another day with other programs open.",
                  "- The GPU runs were measured every 0.5 s in the normal Ollama app. This benchmark uses its own Ollama server"
                  f" and measured every {summary['resource_limits']['sample_seconds']:g} s.",
                  "- Small differences in arithmetic between CPU and GPU can change close decisions even at temperature 0.",
                  *(f"- {name(r)}, {note}." for r in comparable for note in r["gpu"]["notes"]), ""]

    lines += ["## Preliminary targets for computers with 8 GB RAM", "",
              "Accuracy here means decision accuracy, because only the decision determines whether a page is blocked. Label "
              "accuracy is shown next to it. RAM is the larger one of the extra system RAM and the RAM of the model's own processes.", ""] + table(
        ["Model", *(t[1] for t in TARGETS), "No GPU acceleration", "All met"],
        [[name(r), f"{mark(c['accuracy'])}: {pct(c['accuracy']['value'])} (labels {pct(r['metrics']['three_label']['accuracy'])})",
          f"{mark(c['false_blocks'])}: {pct(c['false_blocks']['value'])}", f"{mark(c['memory'])}: {gb(c['memory']['value'])} GB",
          f"{mark(c['median'])}: {num(c['median']['value'])} s", f"{mark(c['p95'])}: {num(c['p95']['value'])} s", mark(c["cpu_only"]),
          "yes" if all(x["met"] for x in c.values()) else "no"] for r in records for c in [r["targets"]]])
    lines += ["These targets are preliminary. This computer has "
              f"{gb(hardware['ram_bytes'])} GB RAM, and 8 GB was not simulated. A model that meets the RAM target is a **promising "
              "candidate**, not proven to work on 8 GB: the CPU's age and instruction sets, memory bandwidth, the operating "
              "system's own needs and the RAM left by other programs can all differ. A test on a real 8 GB computer is needed.", ""]

    lines += ["## Preliminary recommendation", ""]
    if s["smoke"]:
        lines += ["None, because this was only a smoke test.", ""]
    else:
        lines += ["Ordered by false block rate, then failed answers, RAM and latency, not by accuracy alone:", ""]
        for number, r in enumerate(records, start=1):
            failed = [c["target"].lower() for c in r["targets"].values() if not c["met"]]
            verdict = "incomplete, so no judgment" if r["partial"] else \
                "promising candidate, meets every preliminary target" if not failed else "does not meet: " + "; ".join(failed)
            lines += [f"{number}. **{r['model']['name']}**: {verdict}."]
        lines += [""]
    lines += ["## Limitations", "",
              "- The test cases are synthetic, so real pages can give other results.",
              "- Repeated runs use the same cases and settings. They show how stable the time and the answers are, "
              "but they do not make the accuracy estimate more certain.",
              "- Other programs were running and influence RAM, CPU load and latency.",
              "- Eclipse would often classify after a pause. Then the model may need to be loaded again, so the cold start matters too.",
              f"- Results are for {s['threads']} threads. Other thread counts need their own run.", ""]
    return "\n".join(lines)
