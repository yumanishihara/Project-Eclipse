"""Tests for measure_app_memory.py with simulated processes. Nothing is measured or filled.

    python evaluations/test_measure_app_memory.py
"""

import sys
import tempfile
import unittest
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure_app_memory as m

MIB = m.MIB


def sample(second, *processes, free=4000):
    return {"time": second, "ram_available": free * MIB,
            "processes": [{"pid": pid, "group": group, "working_set": size * MIB, "peak_working_set": size * MIB,
                           "commit": size * MIB, "cpu": cpu} for pid, group, size, cpu in processes]}


class Memory(unittest.TestCase):
    def test_only_processes_of_eclipse_count(self):
        processes = [(1, 0, "explorer.exe"), (10, 1, m.APP), (11, 10, "msedgewebview2.exe"),
                     (13, 11, "msedgewebview2.exe"), (12, 10, m.RUNNER), (20, 1, "chrome.exe"), (21, 20, m.HOST),
                     (30, 1, "ollama.exe"), (31, 30, m.RUNNER), (40, 1, "msedgewebview2.exe")]
        self.assertEqual(m.eclipse_processes(processes), {
            10: "application", 11: "window", 13: "window", 12: "llama.cpp", 21: "messaging"})

    def test_states_follow_the_log_and_the_load(self):
        states, app = m.States(), (10, "application", 30, 0)
        runner = lambda cpu, size=500, pid=12: (pid, "llama.cpp", size, cpu)
        steps = [
            (sample(0, app), [], "before the model"),
            (sample(1, app, runner(0)), ["x Trying CUDA: about 640 MB of RAM"], "loading"),
            (sample(2, app, runner(1)), [], "loading"),
            (sample(3, app, runner(2)), ["x Ready. GPU."], "checking"),
            (sample(4, app, runner(2)), [], "between checks"),
            (sample(5, app, runner(2.5)), [], "checking"),
            (sample(6, app, runner(2.5)), [], "between checks"),
            (sample(7, app), ["x Unloaded. Free RAM"], "after unloading"),
            (sample(8, app, runner(0, pid=15)), ["x Trying CUDA"], "loading"),
            (sample(9, app, runner(0, pid=15)), ["x Ready. GPU."], "loaded, no check yet"),
        ]
        for step, lines, expected in steps:
            self.assertEqual(states.next(step, lines), expected, step["time"])

    def test_the_summary_has_medians_peaks_and_the_comparison(self):
        rows = [sample(0, (10, "application", 30, 0), (11, "window", 200, 0)),
                sample(1, (10, "application", 40, 0), (12, "llama.cpp", 300, 0), free=900),
                sample(2, (10, "application", 40, 0), (12, "llama.cpp", 520, 0), free=700)]
        for row, state in zip(rows, ("before the model", "loading", "loading")):
            row["state"] = state
        summary = m.summarize(rows)
        self.assertEqual(summary["before the model"]["groups"]["all"]["working_set"], {"median": 230, "peak": 230})
        loading = summary["loading"]
        self.assertEqual((loading["samples"], loading["lowest_free_ram"]), (2, 700))
        self.assertEqual(loading["groups"]["llama.cpp"]["working_set"], {"median": 410, "peak": 520})
        self.assertNotIn("private_working_set", loading["groups"]["all"], "a missing value is not zero")
        lines = ["x Trying NVIDIA (CUDA), whole model: about 640 MB of RAM and 3446 MB of GPU memory (estimated)."]
        self.assertEqual(m.compare(summary, lines), {"expected_ram": 640, "expected_gpu": 3446, "measured_ram": 520})
        self.assertIn("410 / 520", m.table(summary))

    def test_filling_memory_respects_the_limits(self):
        self.assertEqual(m.blocks_to_hold(2000 * MIB, 1100, 9000 * MIB), 28)
        self.assertEqual(m.blocks_to_hold(2000 * MIB, 100, 9000 * MIB), 34, "900 MiB always stay free")
        self.assertEqual(m.blocks_to_hold(2000 * MIB, 1100, 2100 * MIB), 1, "the page file is not filled")
        self.assertEqual(m.blocks_to_hold(1000 * MIB, 1100, 9000 * MIB), 0)
        self.assertEqual(m.hold_memory(1100, read=lambda: {}), [], "nothing without a measurement")

    def test_the_log_is_read_from_its_end_and_only_in_whole_lines(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "ai.log"
            path.write_text("old\n")
            tail = m.LogTail(path)
            with path.open("a") as file:
                file.write("new\nhalf")
            self.assertEqual(tail.lines(), ["new"])
            with path.open("a") as file:
                file.write(" done\n")
            self.assertEqual(tail.lines(), ["half done"])
            self.assertEqual(m.LogTail(Path(folder) / "none").lines(), [])


if __name__ == "__main__":
    unittest.main()
