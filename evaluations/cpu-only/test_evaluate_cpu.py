"""Tests for the CPU benchmark. They use a simulated engine and simulated memory.

    python evaluations/cpu-only/test_evaluate_cpu.py

No model is loaded and no memory is filled.
"""

import contextlib
import csv
import io
import json
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import evaluate_cpu as c
import monitor_resources as mr
import report_cpu as rc

em, MIB = c.em, mr.MIB
MODELS = {m["key"]: m for m in em.load_config()["models"]}
REAL_MONITOR = mr.CpuMonitor
PROMPTS = {em.base.build_prompt(x["assignment"], x["metadata"]): x for x in c.load_cases(False)}
HARDWARE = {"cpu": "Test CPU", "physical_cores": 8, "logical_threads": 16, "ram_bytes": 16 * 1024**3}
GOOD_LOG = """msg="inference compute" id=cpu library=cpu compute=""
msg="starting llama-server" cmd="C:\\\\Users\\\\Somebody\\\\llama-server.exe --model C:\\\\Users\\\\Somebody\\\\x -c 4096"
system_info: n_threads = 4 (n_threads_batch = 4) / 16 | CPU : AVX2 = 1
load_tensors:   CPU_Mapped model buffer size =  2000.50 MiB
llama_kv_cache:        CPU KV buffer size =   100.00 MiB
"""
TIMING = ("prompt eval time =     500.00 ms /   100 tokens (x)\n       eval time =      50.00 ms /     2 tokens (x)\n"
          "total time = 550.00 ms\n")


def memory(ram=9000, commit=20000, **more):
    return {"ram_total": 16000 * MIB, "ram_available": ram * MIB, "commit_limit": 40000 * MIB,
            "commit_available": commit * MIB, "cpu_times": None, "vram_used": 0, "gpu_percent": 0, **more}


class Engine:
    """Stands in for CpuServer."""

    log, wrong, fail_at, interrupt_at, after_chat = GOOD_LOG, (), None, None, None
    gpu_bytes, chats, instances, running = 0, 0, 0, False

    def __init__(self, threads):
        self.options = {**em.OPTIONS, "num_gpu": 0, "num_thread": threads}
        self.aborted, self.process = threading.Event(), None
        self.number, self.start_seconds, self.text, self.model = "0.0-test", 0.5, self.log, None
        type(self).instances += 1

    def __enter__(self):
        self.process = SimpleNamespace(pid=1, poll=lambda: 0)
        type(self).running = True
        return self

    def __exit__(self, *_):
        self.model, type(self).running = None, False

    def abort(self):
        self.aborted.set()

    def installed(self):
        return [{"name": m["ollama_tag"], "digest": m["digest"] + "0" * 52, "size": 1} for m in MODELS.values()]

    def load(self, tag):
        self.model = next(e for e in self.installed() if e["name"] == tag)

    def loaded(self):
        return [{**self.model, "size_vram": self.gpu_bytes}]

    def read_log(self, start=0):
        return self.text[start:], len(self.text)

    def chat(self, tag, model, prompt, timeout):
        type(self).chats += 1
        case = PROMPTS.get(prompt)
        if case and type(self).chats == self.interrupt_at:
            raise KeyboardInterrupt
        if case and self.fail_at and type(self).chats >= self.fail_at:
            raise TimeoutError
        if self.after_chat:
            self.after_chat()
        self.text += TIMING
        label = "unrelated" if not case or case["id"] in self.wrong else case["expected"]
        return {"message": {"content": label}, "done_reason": "stop", "prompt_eval_count": 1400, "eval_count": 2,
                "prompt_eval_duration": 1, "eval_duration": 1}


class Base(unittest.TestCase):
    def setUp(self):
        self.engine = type("TestEngine", (Engine,), {})
        self.sample = memory()
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        real = mr.CpuMonitor
        limits = {**mr.DEFAULT_LIMITS, "sample_seconds": 0.01, "sustained_seconds": 0.03, "pause_seconds": 0.1}
        baseline = real.set_baseline
        for target, name, value in (
            (c, "CpuServer", self.engine), (c, "RESULTS_DIR", self.folder), (c, "settle", lambda *_: None),
            (c, "other_models_loaded", lambda: []), (c, "print_plan", lambda *_: None),
            (mr, "DEFAULT_LIMITS", limits), (mr, "describe_hardware", lambda: HARDWARE), (mr, "physical_cores", lambda: 8),
            (mr, "process_tree", lambda pid: {2} if self.engine.running else set()), (mr, "loaded_libraries", lambda pid: {"ggml-cpu-zen4.dll"}),
            (mr, "CpuMonitor", lambda limits, on_trip=None: real(limits, read=lambda: dict(self.sample), on_trip=on_trip)),
            (real, "set_baseline", lambda monitor, seconds: baseline(monitor, 0.1)),
            (em, "identify", lambda _, model, entry: {"weights_sha256": em.saved_results(model["key"], "general")[-1][1]["identity"]["weights_sha256"]}), (em, "keep_awake", lambda: None),
            (em, "reserve_single_run", lambda: io.BytesIO()),
        ):
            patch = mock.patch.object(target, name, value)
            patch.start()
            self.addCleanup(patch.stop)

    def run_main(self, *arguments):
        with contextlib.redirect_stdout(io.TextIOWrapper(io.BytesIO(), encoding="utf-8")) as output:
            code = c.main(["--interval", "0.01", "--pause", "0.1", *arguments])
            output.flush()
            self.output = output.buffer.getvalue().decode("utf-8")
        folder = sorted(self.folder.iterdir())[-1]
        return code, folder, json.loads((folder / "summary.json").read_text(encoding="utf-8"))


class Benchmark(Base):
    def test_complete_benchmark(self):
        blocked = next(x["id"] for x in PROMPTS.values() if x["expected"] == "related")
        self.engine.wrong = (blocked,)
        code, folder, summary = self.run_main("--models", "granite-4.1-3b", "--runs", "2")
        record = summary["models"][0]
        m = record["metrics"]
        self.assertEqual((code, record["status"], record["complete_runs"], m["answers"]), (0, "completed", 2, 332))
        self.assertEqual((m["false_blocks"]["count"], m["false_blocks"]["of"], m["missed_blocks"]["of"]), (2, 178, 154))
        self.assertEqual((m["false_blocks"]["related_as_unrelated"], m["invalid"]["count"], m["political"]["answers"]), (2, 0, 156))
        self.assertEqual(len(record["warm_up"]), 3)  # reported separately
        self.assertNotIn("WARM-1", {r["id"] for run in record["runs"] for r in run["results"]})
        self.assertAlmostEqual(m["tokens"]["prompt_tokens_per_second"], 200)  # only tokens that were processed
        self.assertEqual({e["verified"] for e in record["cpu_only"].values()}, {True})
        self.assertEqual(len(record["cpu_only"]), 3)
        self.assertEqual({p.name for p in folder.iterdir()}, {
            "summary.json", "model_comparison.csv", "test_case_results.csv", "resource_usage.csv", "report.md", "progress.jsonl"})
        with (folder / "test_case_results.csv").open(encoding="utf-8-sig", newline="") as file:
            self.assertEqual(len(list(csv.DictReader(file))), 335)
        report = (folder / "report.md").read_text(encoding="utf-8")
        for heading in ("CPU compared with GPU", "Preliminary targets", "Political pages", "Limitations"):
            self.assertIn(heading, report)
        self.assertIn(blocked, report)

    def test_all_models_smoke(self):
        code, folder, summary = self.run_main("--smoke")
        self.assertEqual([r["key"] for r in summary["models"]], list(c.MODEL_KEYS))
        self.assertEqual((code, self.engine.instances, {r["metrics"]["answers"] for r in summary["models"]}), (0, 4, {6}))
        self.assertTrue(folder.name.startswith("smoke_"))
        self.assertIn("None, because this was only a smoke test", (folder / "report.md").read_text(encoding="utf-8"))

    def test_interrupt_and_resume(self):
        self.engine.interrupt_at = 3 + 166 + 10
        code, folder, summary = self.run_main("--models", "granite-4.1-3b", "--runs", "2")
        self.assertEqual((code, summary["models"][0]["status"]), (130, "interrupted"))
        self.assertEqual([r["cases_finished"] for r in summary["models"][0]["runs"]], [166, 9])
        self.assertEqual(summary["models"][0]["metrics"]["answers"], 166)  # only complete runs count
        self.assertEqual(len((folder / "progress.jsonl").read_text(encoding="utf-8").splitlines()), 175)
        self.engine.interrupt_at = None
        first = summary["models"][0]["runs"][0]["started_at"]
        code, again, summary = self.run_main("--resume", str(folder))
        runs = summary["models"][0]["runs"]
        self.assertEqual((code, again, [r["completed"] for r in runs], runs[0]["started_at"]), (0, folder, [True, True], first))
        summary["conditions"] = "other"
        (folder / "summary.json").write_text(json.dumps(summary), encoding="utf-8")
        with self.assertRaises(em.SetupError):
            self.run_main("--resume", str(folder))

    def test_repeated_timeouts_stop_the_model(self):
        self.engine.fail_at = 14
        code, _, summary = self.run_main("--models", "granite-4.1-3b", "--runs", "1")
        record = summary["models"][0]
        self.assertEqual((code, record["status"], record["partial"], record["metrics"]["timeouts"]["count"]), (1, "failed", True, 5))
        self.assertEqual(record["metrics"]["latency"]["answers"], 10)


class CpuOnly(Base):
    def check(self, log=GOOD_LOG, vram=0, process_memory=0, libraries=frozenset()):
        engine = self.engine(4)
        engine.text, engine.model = log, {"digest": "x"}
        type(engine).gpu_bytes = vram
        with mock.patch.object(mr, "loaded_libraries", lambda pid: libraries):
            return c.check_cpu_only(engine, SimpleNamespace(gpu_memory_of=lambda pids: process_memory), {2})

    def test_evidence(self):
        evidence = self.check()
        self.assertEqual((evidence["threads"], evidence["layers_on_gpu"], evidence["cpu_buffers_mib"]), (4, 0, 2100.5))
        self.assertNotIn("Somebody", evidence["engine_options"])
        for sign in (
            dict(vram=1), dict(process_memory=MIB), dict(libraries={"ggml-cuda.dll"}), dict(log=""),
            dict(log=GOOD_LOG.replace("library=cpu", "library=CUDA")), dict(log=GOOD_LOG.replace("n_threads = 4", "n_threads = 8")),
            dict(log=GOOD_LOG + "offloaded 5/33 layers to GPU"),
            dict(log=GOOD_LOG + "sched_reserve:  CUDA0 compute buffer size = 56.10 MiB"),
            dict(log=GOOD_LOG + "sched_reserve:  Vulkan0 compute buffer size = 56.10 MiB"),
        ):
            with self.assertRaises(c.GpuUsed, msg=sign):
                self.check(**sign)

    def test_gpu_use_stops_the_model(self):
        self.engine.log = GOOD_LOG + "offloaded 5/33 layers to GPU\n"
        code, _, summary = self.run_main("--models", "granite-4.1-3b")
        self.assertEqual((code, summary["models"][0]["status"], self.engine.chats), (1, "failed", 0))
        self.assertIn("not confirmed", summary["models"][0]["reason"])


class Safety(Base):
    def test_too_little_ram_loads_nothing(self):
        self.sample = memory(ram=1300)
        code, folder, summary = self.run_main()
        self.assertEqual({r["status"] for r in summary["models"]}, {"stopped by resource limits"})
        self.assertEqual((self.engine.chats, len(summary["models"])), (0, 4))
        self.assertTrue((folder / "report.md").is_file())
        self.sample = memory()  # later, when enough RAM is free
        _, again, summary = self.run_main("--resume", str(folder))
        self.assertEqual((again, {(r["status"], r["complete_runs"]) for r in summary["models"]}), (folder, {("completed", 3)}))
        self.assertIn("| yes |", (folder / "report.md").read_text(encoding="utf-8"))

    def test_low_memory_during_a_run_unloads_and_keeps_results(self):
        for low in (memory(ram=500), memory(ram=200), memory(commit=500)):
            self.sample, self.engine.chats = memory(), 0

            def drop(low=low):
                if self.engine.chats == 20:
                    self.sample = low

            self.engine.after_chat = staticmethod(drop)
            _, _, summary = self.run_main("--models", "granite-4.1-3b")
            record = summary["models"][0]
            self.assertEqual(record["status"], "stopped by resource limits")
            self.assertTrue(record["partial"] and record["released"])
            self.assertGreaterEqual(record["metrics"]["answers"], 16)

    def test_loaded_user_model_is_left_alone(self):
        with mock.patch.object(c, "other_models_loaded", lambda: ["mine"]):
            _, _, summary = self.run_main("--models", "granite-4.1-3b")
        self.assertIn("mine is loaded", summary["models"][0]["reason"])
        self.assertEqual(self.engine.instances, 0)

    def test_limits(self):
        monitor = REAL_MONITOR.__new__(REAL_MONITOR)
        monitor.limits = {**mr.DEFAULT_LIMITS, "cpu_sustained_seconds": 0}
        monitor.baseline, monitor.cpu_high_since = {}, None
        self.assertEqual(monitor.violations(memory(vram_free=0)), {})  # the GPU does not matter here
        self.assertFalse(monitor.violations(memory(commit=1200))["commit"][1])
        self.assertTrue(monitor.violations(memory(commit=700))["commit"][1])
        self.assertIn("cpu", monitor.violations(memory(cpu_percent=99)))
        self.assertEqual(monitor.violations(memory(cpu_percent=50)), {})
        self.assertIn("cannot be measured", c.shortages({}, 1000, mr.DEFAULT_LIMITS)[0])


class Measuring(unittest.TestCase):
    def test_cpu_load(self):
        monitor = mr.CpuMonitor(mr.DEFAULT_LIMITS, read=dict)
        monitor._add_loads({"cpu_times": (0, 0), "process_cpu_seconds": 1.0})
        sample = monitor._add_loads({"cpu_times": (120e7, 160e7), "process_cpu_seconds": 41.0 - 10})
        self.assertAlmostEqual(sample["cpu_percent"], 25)
        self.assertAlmostEqual(sample["process_cpu_percent"], 100 * 30 / 160)

    def test_missing_values_are_not_zero(self):
        monitor = mr.CpuMonitor(mr.DEFAULT_LIMITS, read=dict)
        monitor.samples = [{"time": 1.0, "phase": "x", "ram_used": 5}]
        stats = monitor.stats("x")
        self.assertEqual((stats["mean_ram_used"], stats["peak_temperature_c"], stats["peak_extra_ram_used"]), (5, None, None))
        self.assertIsNone(rc.memory_use({"runs": []})["assessed_bytes"])

    def test_engine_timing(self):
        self.assertEqual(c.engine_timing(TIMING), {"prompt_seconds": 0.5, "prompt_tokens_processed": 100, "generation_seconds": 0.05})
        self.assertIsNone(c.engine_timing("")["prompt_seconds"])

    def test_metrics(self):
        def row(number, expected, predicted, outcome=None, seconds=1.0):
            return {"id": number, "expected": expected, "predicted": predicted, "outcome": outcome or predicted, "group": {},
                    "correct": expected == predicted, "response_seconds": seconds, "input_tokens": 10, "generated_tokens": 2}

        m = rc.measure([row(1, "related", "related", seconds=1), row(2, "uncertain", "related", seconds=3),
                        row(3, "uncertain", "unrelated", seconds=2), row(4, "unrelated", "uncertain", seconds=2),
                        row(5, "unrelated", None, "invalid", 2), row(6, "related", None, "timeout", 120)])
        self.assertEqual((m["three_label"]["correct"], m["binary"]["correct"], m["binary"]["incorrect"]), (1, 2, 4))
        self.assertEqual((m["false_blocks"]["rate"], m["missed_blocks"]["rate"]), (1 / 4, 1 / 2))
        self.assertEqual((m["invalid"]["count"], m["timeouts"]["count"]), (1, 1))
        self.assertEqual((m["latency"]["max"], m["latency"]["median"], m["latency"]["answers"]), (3, 2, 5))
        self.assertEqual(m["confusion"]["related"], {"related": 1, "unrelated": 0, "uncertain": 0, "no label": 1})
        self.assertIsNone(rc.measure([])["binary"]["accuracy"])

    def test_gpu_comparison(self):
        rows = [{"id": "A", "title": "t", "expected": "related", "predicted": p} for p in ("related", "unrelated", "unrelated")]
        change = rc.compare(rows, {"answers": {"A": "related"}})[0]
        self.assertEqual((change["cpu"], change["decision_changed"], change["effect"]), ("unrelated", True, "worse"))
        # The figures of the saved GPU evaluation must come out unchanged.
        cases = c.load_cases(False)
        for key, decisions in (("qwen3.5-4b", 1.0), ("qwen3-4b-instruct", 163 / 166), ("granite-4.1-3b", 158 / 166),
                               ("ministral-3-3b", 153 / 166)):
            weights = em.saved_results(key, "general")[-1][1]["identity"]["weights_sha256"]
            gpu = rc.gpu_baseline(MODELS[key], {"identity": {"weights_sha256": weights}, "ollama_version": "0.40.26"}, cases)
            self.assertTrue(gpu["available"], gpu)
            self.assertAlmostEqual(gpu["metrics"]["binary"]["accuracy"], decisions)
        self.assertFalse(rc.gpu_baseline(MODELS[key], {"identity": {"weights_sha256": "other"}}, cases)["available"])

    def test_same_test_as_on_the_gpu(self):
        self.assertEqual(len(c.load_cases(False)), 166)
        self.assertEqual(len(c.load_cases(True)), 6)
        self.assertEqual({k: v for k, v in c.CpuServer(4).options.items() if k not in ("num_gpu", "num_thread")}, em.OPTIONS)

    def test_csv_is_safe_for_spreadsheets(self):
        self.assertIn("'=1+1", rc.csv_text(["a"], [["=1+1"]]))


if __name__ == "__main__":
    unittest.main()
