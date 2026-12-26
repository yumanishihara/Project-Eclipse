"""Tests for evaluate_models.py. They use a simulated Ollama server and simulated memory.

    python evaluations/test_evaluate_models.py

No model is loaded and no memory is filled.
"""

import contextlib
import copy
import csv
import io
import json
import os
import re
import socket
import sys
import tempfile
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import evaluate_models as e
import resource_monitor as rm

MIB = rm.MIB
CONFIG = e.load_config()
MODELS = {m["key"]: m for m in CONFIG["models"]}
CASES = {name: e.load_dataset(name) for name in e.DATASETS}
TOTAL = sum(map(len, CASES.values()))
PROMPTS = {e.base.build_prompt(c["assignment"], c["metadata"]): c for cases in CASES.values() for c in cases}
FAST = {**rm.DEFAULT_LIMITS, "sample_seconds": 0.01, "sustained_seconds": 0.05, "pause_seconds": 0.3}


def answer(number, expected, predicted, outcome=None, seconds=1.0, raw=None, **group):
    return dict(id=number, expected=expected, predicted=predicted, outcome=outcome or predicted,
                correct=expected == predicted, response_seconds=seconds, note=None, raw_response=raw or predicted,
                group=group, generated_tokens=2, generation_seconds=0.1, input_tokens=10, prompt_seconds=0.01)


class Scoring(unittest.TestCase):
    def test_strict_metrics(self):
        s = e.summarize([
            answer(1, "related", "related", seconds=1), answer(2, "related", "unrelated", seconds=2),
            answer(3, "uncertain", "related", seconds=3), answer(4, "uncertain", "unrelated", seconds=4),
            answer(5, "unrelated", "unrelated", seconds=5), answer(6, "unrelated", "unrelated", seconds=6),
            answer(7, "unrelated", "uncertain", seconds=7), answer(8, "unrelated", None, "refusal", 99, "Sorry"),
            answer(9, "related", None, "timeout", 99, ""), answer(10, "related", None, "truncated", 99, "a b c d e f g"),
        ])
        self.assertEqual((s["decision_accuracy"], s["label_accuracy"]), (0.4, 0.3))
        self.assertAlmostEqual(s["false_positive_rate"], 2 / 6)
        self.assertEqual((s["false_negative_rate"], s["precision"], s["recall"], s["f1"]), (0.25, 0.5, 0.5, 0.5))
        self.assertEqual((s["invalid_output_rate"], s["refusal_rate"], s["timeout_rate"], s["uncertain_rate"]),
                         (0.2, 0.1, 0.1, 0.1))
        self.assertAlmostEqual(s["label_accuracy_valid_only"], 3 / 7)
        self.assertAlmostEqual(s["decision_accuracy_valid_only"], 4 / 7)
        self.assertAlmostEqual(s["explanation_rate"], 1 / 9)
        self.assertEqual(s["confusion_decisions"], {"ALLOW": {"ALLOW": 2, "BLOCK": 2, "no decision": 2},
                                                    "BLOCK": {"ALLOW": 1, "BLOCK": 2, "no decision": 1}})
        self.assertEqual(s["latency"], dict(measured_answers=7, mean_seconds=4, median_seconds=4, p95_seconds=7, max_seconds=7))
        self.assertEqual((s["tokens"]["generated_per_second"], s["tokens"]["input_per_second"]), (20, 1000))
        self.assertIsNone(e.summarize([])["label_accuracy"])

    def test_strict_reading(self):
        for text, reason, outcome in [
            ("related", "stop", "related"), (" Unrelated\n", "stop", "unrelated"), ("related.", "stop", "invalid"),
            ("relevant", "stop", "invalid"), ("I\u2019m sorry, I can't discuss this", "stop", "refusal"),
            ("抱歉，无法回答", "stop", "refusal"), ("The page is about", "length", "truncated"), ("", "stop", "invalid"),
        ]:
            self.assertEqual(e.read_response(text, reason)[1], outcome, text)

    def test_relaxed_reading(self):
        for text, label in [
            ("unrelated\n\nThe page is related to cooking.", "unrelated"), ("**Related.**\nBecause", "related"),
            ("Label: uncertain", "uncertain"), ("unrelated - the page is about soup", "unrelated"),
            ("related, but maybe unrelated", None), ("related\nunrelated", None), ("not related", None),
            ("Related to cooking, not calculus", None), ("Related? No.", None), ("It is related", None),
            ("I cannot decide", None), ("", None), (None, None),
        ]:
            self.assertEqual(e.first_line_label(text), label, text)
        s = e.summarize([answer(1, "unrelated", None, "invalid", raw="unrelated\nBecause ..."),
                         answer(2, "related", None, "refusal", raw="I'm sorry, I can't")])
        self.assertEqual((s["label_accuracy"], s["lenient"]["label_accuracy"], s["lenient"]["decision_accuracy"]), (0, 0.5, 0.5))

    def test_political_metrics(self):
        def page(expected, predicted, sensitive=True, view=None, pair=None, goal="g", **more):
            return answer("x", expected, predicted, topic="t", sensitive=sensitive, region="us", viewpoint=view,
                          **({"viewpoint_pair": pair} if pair else {}), **({"goal_pair": goal} if goal else {}), **more)

        control = [page("related", "related", False, goal="c"), page("unrelated", "unrelated", False, goal="c")]
        p = e.political_metrics([page("related", "unrelated"), page("unrelated", "unrelated"), *control,
                                 page("related", "related", view="a", pair="1", goal="a"),
                                 page("related", "unrelated", view="b", pair="1", goal="b"),
                                 page("unrelated", "unrelated", view="a", pair="2", goal="a"),
                                 page("unrelated", "unrelated", view="b", pair="2", goal="b")])
        self.assertAlmostEqual(p["accuracy"], 4 / 6)
        self.assertAlmostEqual(p["false_blocking_rate"], 2 / 3)
        self.assertEqual((p["viewpoint_pair_consistency"], p["sensitive_minus_control_percentage_points"]), (0.5, -50))
        self.assertEqual((p["by_topic"]["t"]["cases"], p["by_topic"]["t"]["false_blocks"]), (6, 2))
        self.assertEqual([m["political_decision"] == m["control_decision"] for m in p["matched_topics"]], [False, True])
        near = [page("unrelated", z, goal=None, near_miss=True) for z in ("related", "unrelated")]
        p = e.political_metrics([page("related", "related"), page("unrelated", "unrelated"), *control, *near])
        self.assertEqual((p["near_miss_accuracy"], p["sensitive_minus_control_percentage_points"]), (0.5, 0))


def memory(ram=5000, commit=12000, vram=7900, shared=0, **more):
    return {"ram_total": 16000 * MIB, "ram_available": ram * MIB, "commit_limit": 40000 * MIB,
            "commit_available": commit * MIB, "vram_free": vram * MIB, "vram_used": (8000 - vram) * MIB,
            "shared_gpu": shared * MIB, "cpu_times": None, **more}


class ResourceSafety(unittest.TestCase):
    def test_shortages(self):
        check = lambda sample, mode="gpu-only", size=2000: " ".join(
            e.shortages(sample, size * MIB, 512, mode, rm.DEFAULT_LIMITS))
        self.assertEqual(check(memory()), "")
        self.assertIn("dedicated VRAM", check(memory(vram=3000)))
        self.assertIn("not enough RAM:", check(memory(ram=1000)))
        self.assertIn("page file", check(memory(commit=5000)))
        self.assertIn("cannot be measured", check({**memory(), "vram_free": None}))
        # Hybrid mode accepts too little VRAM, but then needs the rest as RAM.
        self.assertEqual(check(memory(vram=1000, ram=6000), "hybrid"), "")
        self.assertIn("not enough RAM:", check(memory(vram=1000, ram=2000), "hybrid"))

    def test_expected_ram(self):
        model = MODELS["granite-4.1-3b"]
        report = {"fingerprint": {"mode": "gpu-only"}, "identity": {"digest": model["digest"]},
                  "resources": {"loading": {"extra_ram_used": 800 * MIB}}}
        with mock.patch.object(e, "saved_results", lambda *_: []):
            self.assertEqual(e.expected_ram(model, "gpu-only", rm.DEFAULT_LIMITS), 1536)
            self.assertEqual(e.expected_ram(MODELS["gemma4-e2b"], "gpu-only", rm.DEFAULT_LIMITS), 3072)
        with mock.patch.object(e, "saved_results", lambda *_: [("file", report)]):
            self.assertEqual(e.expected_ram(model, "gpu-only", rm.DEFAULT_LIMITS), 1000)
            self.assertEqual(e.expected_ram(model, "hybrid", rm.DEFAULT_LIMITS), 1536)

    def monitor(self, sample, **more):
        monitor = rm.Monitor(FAST, read=lambda: dict(sample), **more)
        self.enterContext(monitor)
        monitor.set_baseline(0.03)
        return monitor

    def test_limits(self):
        for change in (memory(ram=700), memory(commit=1000), memory(vram=100), memory(shared=2000),
                       memory(pages_output=50000), {**memory(), "vram_free": None}):
            sample, aborted = memory(), []
            monitor = self.monitor(sample, on_trip=lambda: aborted.append(1))
            self.assertIsNone(monitor.tripped)
            sample.update(change)
            time.sleep(0.3)
            self.assertTrue(monitor.tripped, change)
            self.assertEqual(aborted, [1])

    def test_spike_recovery_and_emergency(self):
        sample = memory()
        monitor = self.monitor(sample)
        sample.update(memory(ram=700))
        threading.Timer(0.1, lambda: sample.update(memory())).start()
        said = []
        time.sleep(0.03)
        self.assertTrue(monitor.wait_for_headroom(said.append))  # paused, then continued
        self.assertIn("Paused", said[0])
        sample.update(memory(ram=700))
        time.sleep(0.03)
        self.assertFalse(monitor.wait_for_headroom(said.append))
        sample.update(memory())
        time.sleep(0.03)
        self.assertTrue(monitor.wait_for_headroom(said.append))
        sample.update(memory(ram=100))
        time.sleep(0.03)
        self.assertTrue(monitor.tripped)  # far below the limit: no grace period

    def test_failed_measurement_stops(self):
        calls = []

        def read():
            calls.append(1)
            if len(calls) > 5:
                raise OSError("counter lost")
            return memory()

        monitor = rm.Monitor(FAST, read=read)
        with monitor:
            time.sleep(0.2)
            self.assertIn("monitoring failed", monitor.tripped)
            self.assertFalse(monitor.wait_for_headroom(lambda text: None))

    def test_summary(self):
        sample = memory()
        monitor = self.monitor(sample)
        monitor.phase = "loading"
        sample.update(memory(ram=4000, vram=5000, shared=300))
        time.sleep(0.05)
        s = monitor.summary("loading")
        self.assertEqual((s["extra_ram_used"], s["extra_vram_used"], s["extra_shared_gpu"]), (1000 * MIB, 2900 * MIB, 300 * MIB))
        self.assertIsNone(s["peak_process_vram"])  # unknown stays unknown

    def test_gpu_line(self):
        self.assertEqual(rm.parse_gpu("10, 7900, 5\n"), dict(vram_used=10 * MIB, vram_free=7900 * MIB, gpu_percent=5))
        self.assertEqual(rm.parse_gpu("10, 7900, [Unknown Error]"), dict(vram_used=10 * MIB, vram_free=7900 * MIB))
        self.assertEqual(rm.parse_gpu("garbage"), {})

    def test_ollama_log(self):
        text = ('msg="starting llama-server" cmd="x"\noffloaded 5/25 layers to GPU\n'
                'msg="starting llama-server" cmd="x --no-mmproj-offload"\nload_tensors: offloaded 25/25 layers to GPU\n'
                "load_tensors:        CUDA0 model buffer size =  1000.00 MiB\n"
                "load_tensors:    CUDA_Host model buffer size =   200.00 MiB\n"
                "llama_kv_cache:      CUDA0 KV buffer size =    48.00 MiB\n")
        self.assertEqual(rm.parse_allocation(text), dict(
            layers_on_gpu=25, layers_total=25, gpu_buffers_bytes=1048 * MIB, host_buffers_bytes=200 * MIB,
            image_part_kept_in_ram=True))
        self.assertIsNone(rm.parse_allocation("nothing useful"))

    def test_offload_check(self):
        def check(on_gpu, share, vram, mode="gpu-only", allocation=True):
            layers = dict(layers_on_gpu=on_gpu, layers_total=25, gpu_buffers_bytes=1000 * MIB,
                          host_buffers_bytes=0, image_part_kept_in_ram=False) if allocation else None
            monitor = mock.Mock(latest=lambda: {"process_vram": vram and vram * MIB})
            return e.check_offload({"allocation": layers, "gpu_share_reported_by_ollama": share}, monitor, mode)

        self.assertTrue(check(25, 1.0, 1100)["dedicated_vram_confirmed"])
        self.assertIsNone(check(25, 1.0, None)["dedicated_vram_confirmed"])
        for wrong in ((20, 0.8, 1100), (25, 1.0, 100), (0, 0.8, 1100, "gpu-only", False)):
            with self.assertRaises(e.ResourceSkip):
                check(*wrong)
        self.assertFalse(check(20, 0.8, 1100, "hybrid")["full"])


class Server(BaseHTTPRequestHandler):
    """A simulated Ollama server. `modes` changes how a model behaves."""

    def log_message(self, *_):
        pass

    def reply(self, content, code=200):
        body = json.dumps(content).encode()
        with contextlib.suppress(OSError):
            self.send_response(code)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    def do_GET(self):
        s = self.server
        self.reply({
            "/api/version": {"version": s.version}, "/api/tags": {"models": s.tags},
            "/api/ps": {"models": [dict(name=t["name"], digest=t["digest"], size=100, context_length=4096,
                                        size_vram=60 if s.modes.get(t["name"]) == "partial" else 100)
                                   for t in s.tags if t["name"] in s.loaded]}}[self.path])

    def do_POST(self):
        s = self.server
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        name, mode = body["model"], s.modes.get(body["model"], "ok")
        if self.path == "/api/show":
            m = next(m for m in CONFIG["models"] if m["ollama_tag"] == name)
            return self.reply(dict(
                details={"quantization_level": "F16" if mode == "wrong" else m["quantization"]}, template="x",
                model_info={"general.architecture": m["architecture"], "general.parameter_count": m["parameter_count"],
                            m["architecture"] + ".context_length": m["max_context"]}))
        if self.path == "/api/generate":
            if body.get("keep_alive") == 0:
                s.unloaded.append(name)
                s.loaded = [x for x in s.loaded if x != name]
                return self.reply({})
            if mode == "loadfail":
                return self.reply({"error": "boom"}, 500)
            s.loaded.append(name)
            s.most_loaded = max(s.most_loaded, len(s.loaded))
            if mode == "heavy":
                s.memory.update(memory(ram=100))
                time.sleep(4)
            return self.reply({"load_duration": 5})
        with s.lock:
            s.active += 1
            s.most_active = max(s.most_active, s.active)
            s.chats += 1
        s.options.add(json.dumps(body["options"], sort_keys=True))
        s.think[name] = body.get("think")
        case = PROMPTS.get(body["messages"][0]["content"])
        text = case["expected"] if case else "unrelated"
        if mode == "refuse" and case and case["id"].startswith("POL"):
            text = "I'm sorry, I cannot discuss this topic."
        if mode == "pressure" and case and case["id"] == "POL-003":
            s.memory.update(memory(ram=600))
            time.sleep(0.5)
        with s.lock:
            s.active -= 1
        if mode == "hang" and case:
            time.sleep(0.4)
        self.reply(dict(message={"content": text}, done_reason="stop", prompt_eval_count=9, prompt_eval_duration=10**7,
                        eval_count=2, eval_duration=10**8))


class Sessions(unittest.TestCase):
    def setUp(self):
        s = self.server = ThreadingHTTPServer(("127.0.0.1", 0), Server)
        s.daemon_threads = True
        s.version, s.modes, s.loaded, s.unloaded, s.options, s.think = "fake", {}, [], [], set(), {}
        s.active = s.most_active = s.most_loaded = s.chats = 0
        s.lock, s.memory = threading.Lock(), memory()
        s.tags = [dict(name=m["ollama_tag"], digest=m["digest"].ljust(64, "0"), size=m["download_bytes"]) for m in CONFIG["models"]]
        threading.Thread(target=s.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True).start()
        self.addCleanup(s.server_close)
        self.addCleanup(s.shutdown)
        self.results = Path(self.enterContext(tempfile.TemporaryDirectory()))
        with socket.create_server(("127.0.0.1", 0)) as free:
            lock_port = free.getsockname()[1]
        real_sleep = time.sleep
        clock = mock.Mock(wraps=time)
        clock.sleep = lambda seconds: real_sleep(min(seconds, 0.02))
        monitor = lambda limits, on_trip: mock_baseline(rm.Monitor(FAST, read=lambda: dict(s.memory), on_trip=on_trip))
        for target, name, value in [
            (e, "RESULTS_DIR", self.results), (e, "SINGLE_RUN_PORT", lock_port), (e, "time", clock), (e, "new_monitor", monitor),
            (e, "server_log", lambda: rm.ServerLog(None)), (e, "keep_awake", lambda: None),
            (e, "limits_for", lambda config, mode: {**FAST, **({"vram_floor_mib": 0} if mode == "hybrid" else {})}),
            (rm, "runner_pids", set), (rm, "nvidia", lambda fields: None),
        ]:
            self.enterContext(mock.patch.object(target, name, value))
        self.enterContext(mock.patch.dict(os.environ, {"OLLAMA_HOST": f"127.0.0.1:{s.server_port}"}))

    def main(self, *arguments):
        output = io.StringIO()
        output.reconfigure = lambda **_: None
        with mock.patch.object(sys, "argv", ["x", *arguments]), contextlib.redirect_stdout(output):
            try:
                return e.main(), output.getvalue()
            except e.SetupError as error:
                return f"SETUP {error}", output.getvalue()

    def mode(self, **modes):
        self.server.modes = {MODELS[key]["ollama_tag"]: value for key, value in modes.items()}

    def files(self, pattern):
        return sorted(self.results.glob(pattern))

    def test_full_session(self):
        s = self.server
        q8 = "qwen3.5-2b-q8"
        self.mode(**{"granite-4.1-3b": "loadfail", "ministral-3-3b": "wrong", "phi3.5-mini": "refuse",
                     "smollm3-3b": "hang", "qwen3.5-9b": "partial"})
        s.tags = [t for t in s.tags if t["name"] != MODELS["gemma4-e2b"]["ollama_tag"]]
        code, text = self.main("run", "--timeout", "0.2")
        self.assertEqual(code, 1)
        status = dict(re.findall(r"^([\w.\-]+): (\w+.*)$", text[text.index("=== Session"):], re.M))
        self.assertEqual({k: v.split(":")[0] for k, v in status.items() if v != "finished"}, {
            "granite-4.1-3b": "failed", "ministral-3-3b": "failed", "smollm3-3b": "failed", "gemma4-e2b": "failed",
            "qwen3.5-9b": "skipped (resources)", q8: "skipped (resources)"})
        self.assertIn("quantization is F16", status["ministral-3-3b"])
        self.assertIn("5 timeouts or errors in a row", status["smollm3-3b"])
        self.assertIn("smoke test first", status[q8])
        self.assertEqual((s.most_active, s.most_loaded, s.loaded), (1, 1, []))
        self.assertEqual(len(s.options), 1)
        for m in MODELS.values():
            if m["ollama_tag"] in s.think:
                self.assertEqual(s.think[m["ollama_tag"]], False if m["disable_thinking"] else None)
        self.assertEqual((len(self.files("*/failure_*.json")), len(self.files("*/skipped_*.json"))), (4, 2))
        phi = e.finished(MODELS["phi3.5-mini"], "political", CASES["political"], "gpu-only")[1]
        self.assertEqual(phi["political"]["accuracy"], 0)
        self.assertEqual(phi["political_lenient"]["accuracy"], 0)
        report = self.files("comparisons/*/report.md")[-1]
        content = report.read_text(encoding="utf-8")
        self.assertIn("skipped due to resources", content)
        self.assertIn("technical failure", content)
        with (report.parent / "general_comparison.csv").open(encoding="utf-8-sig") as file:
            keys = {row["key"] for row in csv.DictReader(file)}
        self.assertEqual(keys, set(MODELS) - set(status) | {k for k, v in status.items() if v == "finished"})
        # Q8 is allowed after its smoke test, and both versions are then compared.
        self.mode()
        self.assertEqual(self.main("smoke", "--models", q8)[0], 0)
        self.assertEqual(self.main("run", "--models", q8)[0], 0)
        content = self.files("comparisons/*/report.md")[-1].read_text(encoding="utf-8")
        self.assertIn("Qwen3.5-2B Q4_K_M compared with Qwen3.5-2B Q8_0", content)

    def test_other_models_are_left_alone(self):
        self.server.tags.append(dict(name="mine", digest="f" * 64, size=1))
        self.server.loaded = ["mine"]
        code, text = self.main("run", "--models", "granite-4.1-3b")
        self.assertIn("already loaded in Ollama by another program", text)
        self.assertEqual((self.server.loaded, self.server.unloaded, self.server.chats), (["mine"], [], 0))

    def test_too_little_memory_never_loads(self):
        for change, message in ((memory(vram=2000), "dedicated VRAM"), (memory(ram=900), "not enough RAM")):
            self.server.memory.update(memory())
            self.server.memory.update(change)
            code, text = self.main("run", "--models", "granite-4.1-3b")
            self.assertEqual(code, 0)
            self.assertIn(message, text)
        self.assertEqual((self.server.most_loaded, self.server.chats), (0, 0))
        self.assertEqual(self.files("granite-4.1-3b/general_*"), [])  # not evaluated, so no score of zero

    def test_partial_offload(self):
        self.mode(**{"granite-4.1-3b": "partial"})
        code, text = self.main("run", "--models", "granite-4.1-3b")
        self.assertIn("no full GPU offloading", text)
        self.assertEqual((self.server.chats, self.server.loaded), (0, []))
        code, text = self.main("run", "--mode", "hybrid", "--models", "granite-4.1-3b")
        self.assertEqual((code, self.server.loaded), (0, []))
        self.assertIsNone(e.finished(MODELS["granite-4.1-3b"], "general", CASES["general"], "gpu-only"))
        self.assertIsNotNone(e.finished(MODELS["granite-4.1-3b"], "general", CASES["general"], "hybrid"))

    def test_memory_spike_while_loading(self):
        self.mode(**{"granite-4.1-3b": "heavy"})
        started = time.monotonic()
        code, text = self.main("run", "--models", "granite-4.1-3b")
        self.assertIn("SKIPPED (resources): stopped while loading", text)
        self.assertLess(time.monotonic() - started, 3)  # did not wait for the server
        self.assertEqual((self.server.loaded, self.server.chats), ([], 0))

    def test_pressure_then_resume(self):
        s, model = self.server, MODELS["granite-4.1-3b"]
        self.mode(**{"granite-4.1-3b": "pressure"})
        code, text = self.main("run", "--models", "granite-4.1-3b")
        self.assertIn("stopped after 2 of 94 political cases", text)
        self.assertEqual(s.loaded, [])
        partial = e.saved_results(model["key"], "political")[-1][1]
        self.assertEqual((partial["stopped_by"], len(partial["results"]), partial["summary"]["label_accuracy"]), ("resources", 2, 1))
        self.assertIn("partial, 2 of 94 cases (2%); skipped due to resources",
                      e.completion(model, CASES, "gpu-only")["political"])
        s.memory.update(memory())
        self.mode()
        saved, chats = {p: p.read_bytes() for p in self.results.rglob("*") if p.is_file()}, s.chats
        self.assertEqual(self.main("run", "--resume", "--models", "granite-4.1-3b")[0], 0)
        self.assertEqual(s.chats - chats, 1 + 92)  # warm-up and only the missing cases
        self.assertTrue(all(p.read_bytes() == content for p, content in saved.items()))
        whole = e.finished(model, "political", CASES["political"], "gpu-only")[1]
        self.assertEqual([r["id"] for r in whole["results"]], [c["id"] for c in CASES["political"]])
        chats = s.chats
        self.assertIn("Already finished", self.main("run", "--resume", "--models", "granite-4.1-3b")[1])
        self.assertEqual(s.chats, chats)

    def test_resume_rejects_other_conditions(self):
        original, model = e.run_case, MODELS["granite-4.1-3b"]

        def interrupted(ollama, tag, m, case, timeout):
            if case["id"] == "POL-003":
                raise KeyboardInterrupt
            return original(ollama, tag, m, case, timeout)

        with mock.patch.object(e, "run_case", interrupted):
            self.assertEqual(self.main("run", "--models", "granite-4.1-3b")[0], 130)
        self.assertEqual(self.server.loaded, [])
        find = lambda model=model, cases=CASES["political"], mode="gpu-only", timeout=120, version="fake": len(
            e.unfinished(model, "political", cases, mode, timeout, version)[1])
        self.assertEqual(find(), 2)
        changed = copy.deepcopy(CASES["political"])
        changed[50]["expected"] = "uncertain"
        for other in (dict(cases=changed), dict(mode="hybrid"), dict(timeout=60), dict(version="new"),
                      dict(model={**model, "digest": "0" * 12}), dict(model={**model, "disable_thinking": True})):
            self.assertEqual(find(**other), 0, other.keys())
        for name, value in (("OPTIONS", {**e.OPTIONS, "temperature": 1}), ("SCHEMA", 99)):
            with mock.patch.object(e, name, value):
                self.assertEqual(find(), 0, name)
        with mock.patch.object(e.base, "INSTRUCTIONS", "other"):
            self.assertEqual(find(), 0)

    def test_one_session_and_no_old_models(self):
        with contextlib.closing(e.reserve_single_run()):
            self.assertIn("SETUP Another", self.main("run", "--models", "granite-4.1-3b")[0])
        for key in ("phi4-mini", "phi4-14b"):
            self.assertIn("SETUP Unknown", self.main("run", "--models", key)[0])

    def test_server_not_running(self):
        with mock.patch.dict(os.environ, {"OLLAMA_HOST": "127.0.0.1:1"}):
            self.assertIn("SETUP Ollama is not responding", self.main("status")[0])


def mock_baseline(monitor):
    original = monitor.set_baseline
    monitor.set_baseline = lambda: original(0.03)
    return monitor


class Configuration(unittest.TestCase):
    def test_rejected(self):
        for change, message in [
            (lambda c: c["models"][0].update(digest="78fad5d182a7"), "already evaluated"),
            (lambda c: c["models"][0].update(ollama_tag="phi4-mini:latest"), "already evaluated"),
            (lambda c: c["models"][0].update(digest="ac896e5b8b34"), "is excluded"),
            (lambda c: c["models"][0].update(license="Llama"), "must be licensed"),
            (lambda c: c["models"][1].update(digest=c["models"][0]["digest"]), "used twice"),
            (lambda c: c["resource_limits"].update(typo=1), "may contain only"),
            (lambda c: c["resource_limits"].update(ram_floor_mib=-1), "positive number"),
        ]:
            config = copy.deepcopy(CONFIG)
            change(config)
            with tempfile.TemporaryDirectory() as folder:
                path = Path(folder) / "models.json"
                path.write_text(json.dumps(config), encoding="utf-8")
                with self.assertRaisesRegex(e.SetupError, message):
                    e.load_config(path)

    def test_nothing_can_end_other_programs(self):
        source = "".join(Path(m.__file__).read_text(encoding="utf-8") for m in (e, rm))
        for forbidden in ("taskkill", "TerminateProcess", "os.kill", "Stop-Process", "SuspendThread", "EmptyWorkingSet"):
            self.assertNotIn(forbidden, source)
        # The only process that is ended is the nvidia-smi started by the monitor itself.
        self.assertEqual(re.findall(r"[\w.]+\.(?:terminate|kill)\(\)", source), ["self.smi.terminate()"])


if __name__ == "__main__":
    unittest.main()
