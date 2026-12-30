"""Measures the memory of the running Eclipse application on Windows, separately for each state.

    python evaluations/measure_app_memory.py

Start it while Eclipse is open and no session runs, then use Eclipse. It recognizes the states by
itself: before the model, loading, loaded, checking, between checks, after unloading. Ctrl+C ends
it and prints the table. It only reads: process names, memory counters and the lines Eclipse writes
to its own content-free `ai.log`. Nothing about pages, tasks or windows is read or saved.

`--leave-free 1100` additionally fills RAM until about 1100 MiB are free, to test a start with
little RAM. It never leaves less than 900 MiB, and the memory is released when the program ends.
"""

import argparse
import ctypes
import json
import os
import re
import statistics
import sys
import time
from ctypes import wintypes
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import resource_monitor as rm

MIB = rm.MIB
APP, HOST, RUNNER = "eclipse-desktop.exe", "eclipse-native-host.exe", "llama-server.exe"
GROUPS = ("application", "window", "messaging", "llama.cpp")
STATES = ("before the model", "loading", "loaded, no check yet", "checking", "between checks", "after unloading")
# A check keeps at least one core partly busy. Waiting for requests needs almost no time.
BUSY_CORES = 0.05
LEAST_FREE_MIB, LEAST_COMMIT_MIB, BLOCK_MIB = 900, 2048, 32
VALUES = ("working_set", "private_working_set", "shared", "commit", "peak_working_set", "virtual",
          "gpu_dedicated", "gpu_shared")


class ProcessMemory(ctypes.Structure):
    """PROCESS_MEMORY_COUNTERS_EX2, known to Windows 11 and recent versions of Windows 10."""
    _fields_ = rm.ProcessMemory._fields_ + [("private_working_set", ctypes.c_size_t), ("shared_commit", ctypes.c_uint64)]


def list_processes():
    """(id, parent, name) of every process."""
    kernel32, found = rm.kernel32, []
    snapshot = kernel32.CreateToolhelp32Snapshot(2, 0)
    if snapshot in (None, wintypes.HANDLE(-1).value):
        return found
    kernel32.Process32FirstW.argtypes = kernel32.Process32NextW.argtypes = [
        wintypes.HANDLE, ctypes.POINTER(rm.ProcessEntry)]
    entry = rm.ProcessEntry(size=ctypes.sizeof(rm.ProcessEntry))
    more = kernel32.Process32FirstW(snapshot, ctypes.byref(entry))
    while more:
        found.append((entry.pid, entry.parent, entry.name.lower()))
        more = kernel32.Process32NextW(snapshot, ctypes.byref(entry))
    kernel32.CloseHandle(snapshot)
    return found


def eclipse_processes(processes):
    """{id: group} for Eclipse, everything it started, and the messaging hosts of the browsers."""
    groups = {pid: "application" for pid, _, name in processes if name == APP}
    groups.update({pid: "messaging" for pid, _, name in processes if name == HOST})
    # Several rounds, because a web view starts further processes.
    added = True
    while added:
        added = False
        for pid, parent, name in processes:
            if pid not in groups and groups.get(parent) in ("application", "window"):
                groups[pid] = "llama.cpp" if name == RUNNER else "window"
                added = True
    return groups


def read_process(pid):
    """Memory in bytes and CPU seconds, or None if the process has ended."""
    kernel32 = rm.kernel32
    handle = kernel32.OpenProcess(0x1000, False, pid)  # limited, read-only query access
    if not handle:
        return None
    try:
        for kind in (ProcessMemory, rm.ProcessMemory):
            memory = kind(size=ctypes.sizeof(kind))
            if kernel32.K32GetProcessMemoryInfo(handle, ctypes.byref(memory), memory.size):
                break
        else:
            return None
        values = {"working_set": memory.working_set, "peak_working_set": memory.peak_working_set,
                  "commit": memory.private}
        if kind is ProcessMemory:
            values["private_working_set"] = memory.private_working_set
            values["shared"] = max(0, memory.working_set - memory.private_working_set)
        times = [ctypes.c_uint64() for _ in range(4)]
        if kernel32.GetProcessTimes(handle, *[ctypes.byref(value) for value in times]):
            values["cpu"] = (times[2].value + times[3].value) / 1e7
        return values
    finally:
        kernel32.CloseHandle(handle)


class Reader:
    """Everything that needs Windows. Tests replace it."""

    def __init__(self):
        self.luid, self.counters, self.known = rm.nvidia_luid(), {}, set()

    def follow(self, pid, name):
        counters = rm.Counters()
        counters.add("virtual", rf"\Process V2({name.removesuffix('.exe')}:{pid})\Virtual Bytes")
        if self.luid and name == RUNNER:
            for value, counter in (("gpu_dedicated", "Dedicated Usage"), ("gpu_shared", "Shared Usage")):
                counters.add(value, rf"\GPU Process Memory(pid_{pid}_{self.luid}_phys_0)\{counter}")
        self.counters[pid] = counters

    def sample(self):
        processes = list_processes()
        names = {pid: name for pid, _, name in processes}
        groups = eclipse_processes(processes)
        for pid in list(self.counters):
            if pid not in groups:
                self.counters.pop(pid).close()
        found = []
        for pid, group in groups.items():
            values = read_process(pid)
            if values is None:
                continue
            # GPU counters appear only after the process used the GPU, so they are looked for again.
            counters = self.counters.get(pid)
            if counters is None or (group == "llama.cpp" and "gpu_dedicated" not in counters.handles):
                if counters:
                    counters.close()
                self.follow(pid, names[pid])
            values.update({key: value for key, value in self.counters[pid].read().items() if value is not None})
            found.append({"pid": pid, "group": group, **values})
        return {"time": time.monotonic(), "processes": found, **rm.system_memory()}


class States:
    """Names the state of each sample. `lines` are the new lines of ai.log."""

    def __init__(self):
        self.state, self.runner, self.ready, self.checks, self.busy = STATES[0], None, False, 0, False

    def next(self, sample, lines):
        for line in lines:
            if " Ready. " in line:
                self.ready = True
            elif any(word in line for word in (" Trying ", " Unloaded. ", " Failed: ", " Paused: ")):
                self.ready = False
        runner = next((p for p in sample["processes"] if p["group"] == "llama.cpp"), None)
        previous, self.runner = self.runner, runner and {**runner, "time": sample["time"]}
        if runner is None:
            self.busy = False
            self.state = STATES[0] if self.state == STATES[0] else STATES[5]
        elif not self.ready:
            self.state, self.checks, self.busy = STATES[1], 0, False
        else:
            busy = False
            if previous and previous["pid"] == runner["pid"] and "cpu" in runner and "cpu" in previous:
                seconds = sample["time"] - previous["time"]
                busy = seconds > 0 and (runner["cpu"] - previous["cpu"]) / seconds > BUSY_CORES
            self.checks += busy and not self.busy
            self.busy = busy
            self.state = STATES[3] if busy else STATES[4] if self.checks else STATES[2]
        return self.state


def totals(sample):
    """Sums for each group and for all of Eclipse. A value missing in one process is not summed."""
    result = {}
    for group in (*GROUPS, "all"):
        rows = [p for p in sample["processes"] if group in (p["group"], "all")]
        if rows:
            result[group] = {key: sum(row[key] for row in rows) for key in VALUES if all(key in row for row in rows)}
            result[group]["processes"] = len(rows)
    return result


def summarize(samples):
    """{state: {group: {value: {median, peak}}}} in MiB."""
    result = {}
    for state in STATES:
        rows = [sample for sample in samples if sample["state"] == state]
        if not rows:
            continue
        sums = [totals(row) for row in rows]
        entry = {"samples": len(rows), "groups": {}}
        free = [row["ram_available"] for row in rows if "ram_available" in row]
        if free:
            entry["lowest_free_ram"] = round(min(free) / MIB)
        for group in (*GROUPS, "all"):
            values = {}
            for key in VALUES:
                known = [one[group][key] for one in sums if group in one and key in one[group]]
                if known:
                    values[key] = {"median": round(statistics.median(known) / MIB), "peak": round(max(known) / MIB)}
            if values:
                entry["groups"][group] = values
        result[state] = entry
    return result


def compare(summary, lines):
    """What Eclipse expected for llama.cpp, and what it took."""
    result = {}
    for line in lines:
        # Later attempts replace earlier ones, which failed.
        if found := re.search(r"Trying .*about (\d+) MB of RAM", line):
            result["expected_ram"] = int(found[1])
        if found := re.search(r"Trying .*and (\d+) MB of GPU memory", line):
            result["expected_gpu"] = int(found[1])
    peaks = [state["groups"]["llama.cpp"] for state in summary.values() if "llama.cpp" in state["groups"]]
    for name, key in (("measured_ram", "peak_working_set"), ("measured_gpu", "gpu_dedicated")):
        known = [group[key]["peak"] for group in peaks if key in group]
        if known:
            result[name] = max(known)
    return result


def table(summary):
    lines = [f"{'MiB, median / peak':32}" + "".join(f"{name:>17}" for name in (
        "working set", "private w. set", "shared", "commit", "GPU dedicated", "GPU shared"))]
    for state, entry in summary.items():
        free = f", at least {entry['lowest_free_ram']} MiB of RAM free" if "lowest_free_ram" in entry else ""
        lines.append(f"\n{state} ({entry['samples']} samples{free})")
        for group, values in entry["groups"].items():
            cells = [values.get(key) for key in (
                "working_set", "private_working_set", "shared", "commit", "gpu_dedicated", "gpu_shared")]
            lines.append(f"  {group:30}" + "".join(
                f"{'-' if cell is None else '{median} / {peak}'.format(**cell):>17}" for cell in cells))
    return "\n".join(lines)


class LogTail:
    """New lines of ai.log since this object was created."""

    def __init__(self, path):
        self.path = Path(path)
        self.position = self.path.stat().st_size if self.path.is_file() else 0

    def lines(self):
        try:
            size = self.path.stat().st_size
            if size < self.position:  # Eclipse dropped the older half.
                self.position = size
            with self.path.open("rb") as file:
                file.seek(self.position)
                data = file.read()
        except OSError:
            return []
        # A line that is still being written is read the next time.
        complete = data[:data.rfind(b"\n") + 1]
        self.position += len(complete)
        return complete.decode("utf-8", "replace").splitlines()


def blocks_to_hold(available, target_mib, commit_available):
    """How many further blocks may be filled without passing a limit."""
    by_ram = available // MIB - max(target_mib, LEAST_FREE_MIB)
    by_commit = commit_available // MIB - LEAST_COMMIT_MIB
    return max(0, min(by_ram, by_commit) // BLOCK_MIB)


def hold_memory(target_mib, read=rm.system_memory):
    """Fills RAM in small steps with data that Windows cannot compress."""
    held = []
    for _ in range(4096):
        memory = read()
        if not memory or blocks_to_hold(memory["ram_available"], target_mib, memory["commit_available"]) == 0:
            break
        held.append(bytearray(os.urandom(BLOCK_MIB * MIB)))
    return held


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--seconds", type=float, help="stop after this time instead of Ctrl+C")
    parser.add_argument("--every", type=float, default=0.5, help="seconds between samples (default 0.5)")
    parser.add_argument("--output", type=Path, help="also write every sample to this JSON file")
    parser.add_argument("--leave-free", type=int, metavar="MIB", help="fill RAM until about this much is free")
    options = parser.parse_args()
    if not rm.WINDOWS:
        sys.exit("This program measures the Windows application.")
    reader, states = Reader(), States()
    tail = LogTail(Path(os.environ["LOCALAPPDATA"]) / "ProjectEclipse" / "ai.log")
    running = lambda: any(p["group"] == "application" for p in reader.sample()["processes"])
    if not running():
        print("Waiting for Eclipse. Start it now.", flush=True)
        while not running():
            time.sleep(0.2)
    held = []
    if options.leave_free:
        held = hold_memory(options.leave_free)
        free = rm.system_memory()["ram_available"] // MIB
        print(f"Filled {len(held) * BLOCK_MIB} MiB. {free} MiB of RAM are free now.")
    print("Measuring. Use Eclipse now, and press Ctrl+C at the end.", flush=True)
    samples, lines, start, last = [], [], time.monotonic(), None
    try:
        while options.seconds is None or time.monotonic() - start < options.seconds:
            sample, new = reader.sample(), tail.lines()
            sample["state"] = states.next(sample, new)
            samples.append(sample)
            lines += new
            for line in new:
                print(f"  ai.log: {line}")
            if sample["state"] != last:
                last = sample["state"]
                memory = totals(sample).get("all", {}).get("working_set", 0) // MIB
                print(f"{time.monotonic() - start:7.1f} s  {last}: {memory} MiB", flush=True)
            time.sleep(options.every)
    except KeyboardInterrupt:
        pass
    held.clear()
    summary = summarize(samples)
    comparison = compare(summary, lines)
    print("\n" + table(summary))
    if "measured_ram" in comparison:
        print("\nllama.cpp, MiB: " + ", ".join(f"{key.replace('_', ' ')} {value}" for key, value in comparison.items()))
    print("\nThe commit of a process that uses the GPU includes memory that backs its GPU allocations. It is not RAM "
          "in use.\nShared pages are counted in each process, so the sum for all is an upper limit.")
    if options.output:
        result = {"summary": summary, "comparison": comparison, "log": lines, "samples": samples}
        options.output.write_text(json.dumps(result, indent=1), encoding="utf-8")
        print(f"Written: {options.output}")


if __name__ == "__main__":
    main()
