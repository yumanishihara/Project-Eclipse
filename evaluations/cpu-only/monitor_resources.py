"""Resource measurements and safety limits for evaluate_cpu.py.

Extends evaluations/resource_monitor.py with the values that matter for CPU inference:
averages, the whole process tree of the benchmark's own Ollama server, CPU load,
temperature and power, and signs of GPU use. Everything is read-only, and a value that
cannot be read is None, never zero.

On Windows only the standard library is used. On macOS and Linux, psutil is needed.
"""

import ctypes
import os
import platform
import statistics
import subprocess
import sys
import time
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import resource_monitor as rm

if not rm.WINDOWS:
    try:
        import psutil
    except ImportError:
        psutil = None

MIB = rm.MIB
DEFAULT_LIMITS = {
    **rm.DEFAULT_LIMITS,
    "sample_seconds": 1.0,
    "commit_emergency_mib": 768,  # unload at once: other programs could crash without page file space
    "max_cpu_percent": 95,  # load of the whole computer
    "cpu_sustained_seconds": 60,  # how long the CPU limit may be exceeded
}
GPU_LIBRARIES = ("ggml-cuda", "ggml-vulkan", "ggml-hip", "ggml-rocm", "ggml-metal", "nvcuda", "vulkan-1")


# --- Processes --------------------------------------------------------------


def process_tree(root):
    """IDs of a process and everything it started."""
    if not root:
        return set()
    if not rm.WINDOWS:
        try:
            return {root} | {p.pid for p in psutil.Process(root).children(recursive=True)} if psutil else set()
        except psutil.Error:
            return set()
    snapshot = rm.kernel32.CreateToolhelp32Snapshot(2, 0)
    entry, parents = rm.ProcessEntry(size=ctypes.sizeof(rm.ProcessEntry)), {}
    rm.kernel32.Process32FirstW.argtypes = rm.kernel32.Process32NextW.argtypes = [
        rm.wintypes.HANDLE, ctypes.POINTER(rm.ProcessEntry)]
    more = rm.kernel32.Process32FirstW(snapshot, ctypes.byref(entry))
    while more:
        parents[entry.pid] = entry.parent
        more = rm.kernel32.Process32NextW(snapshot, ctypes.byref(entry))
    rm.kernel32.CloseHandle(snapshot)
    tree = {root} if root in parents else set()
    while True:
        more = {pid for pid, parent in parents.items() if parent in tree} - tree
        if not more:
            return tree
        tree |= more


def end_processes(pids):
    """macOS and Linux: end inference processes of our own server that outlived it."""
    for pid in pids:
        try:
            psutil.Process(pid).terminate()
        except psutil.Error:
            pass  # already ended


def process_usage(pid):
    if rm.WINDOWS:
        return rm.process_usage(pid)
    try:
        process = psutil.Process(pid)
        times, memory = process.cpu_times(), process.memory_info()
        return {"process_ram": memory.rss, "process_cpu_seconds": times.user + times.system}
    except (AttributeError, psutil.Error if psutil else OSError):
        return {}


def loaded_libraries(pid):
    """Lower-case file names of all libraries in a process, or None if they cannot be read."""
    if not rm.WINDOWS:
        try:
            return {Path(m.path).name.lower() for m in psutil.Process(pid).memory_maps()}
        except Exception:  # macOS does not support this
            return None
    k = rm.kernel32
    k.K32EnumProcessModulesEx.argtypes = [
        rm.wintypes.HANDLE, ctypes.c_void_p, rm.wintypes.DWORD, ctypes.c_void_p, rm.wintypes.DWORD]
    k.K32GetModuleBaseNameW.argtypes = [
        rm.wintypes.HANDLE, ctypes.c_void_p, ctypes.c_wchar_p, rm.wintypes.DWORD]
    handle = k.OpenProcess(0x0410, False, pid)  # read-only query access
    if not handle:
        return None
    try:
        modules, needed = (ctypes.c_void_p * 1024)(), rm.wintypes.DWORD()
        if not k.K32EnumProcessModulesEx(handle, modules, ctypes.sizeof(modules), ctypes.byref(needed), 3):
            return None
        names = set()
        for module in modules[:needed.value // ctypes.sizeof(ctypes.c_void_p)]:
            name = ctypes.create_unicode_buffer(260)
            k.K32GetModuleBaseNameW(handle, module, name, 260)
            names.add(name.value.lower())
        return names
    finally:
        k.CloseHandle(handle)


# --- Hardware ---------------------------------------------------------------


def system_memory():
    if rm.WINDOWS:
        return rm.system_memory()
    if not psutil:
        return {}
    memory, swap = psutil.virtual_memory(), psutil.swap_memory()
    return {"ram_total": memory.total, "ram_available": memory.available, "swap_used": swap.used}


def cpu_times():
    """(idle, total) in units of 100 ns over all logical CPUs, or None."""
    if rm.WINDOWS:
        return rm.cpu_times()
    if not psutil:
        return None
    times = psutil.cpu_times()
    return times.idle * 1e7, sum(times) * 1e7


def physical_cores():
    if not rm.WINDOWS:
        return psutil.cpu_count(logical=False) if psutil else None

    class Relation(ctypes.Structure):
        _fields_ = [("mask", ctypes.c_size_t), ("relationship", ctypes.c_int), ("details", ctypes.c_uint64 * 2)]

    size = rm.wintypes.DWORD(0)
    rm.kernel32.GetLogicalProcessorInformation(None, ctypes.byref(size))
    entries = (Relation * (size.value // ctypes.sizeof(Relation)))()
    if not entries or not rm.kernel32.GetLogicalProcessorInformation(entries, ctypes.byref(size)):
        return None
    return sum(entry.relationship == 0 for entry in entries)


def cpu_name():
    try:
        if rm.WINDOWS:
            import winreg

            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as key:
                return winreg.QueryValueEx(key, "ProcessorNameString")[0].strip()
        if sys.platform == "darwin":
            return subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True).stdout.strip()
        lines = Path("/proc/cpuinfo").read_text().splitlines()
        return next(line.split(":", 1)[1].strip() for line in lines if line.startswith("model name"))
    except (OSError, StopIteration):
        return platform.processor() or None


def describe_hardware():
    gpu = rm.nvidia("name,memory.total,driver_version")
    return {
        "operating_system": platform.platform(),
        "cpu": cpu_name(),
        "physical_cores": physical_cores(),
        "logical_threads": os.cpu_count(),
        "ram_bytes": system_memory().get("ram_total"),
        "gpu_present_but_not_used": gpu and {"name": gpu[0], "vram_mib": gpu[1], "driver": gpu[2]},
    }


def expand(path):
    """Existing Windows performance counters that match a path with *."""
    if not rm.WINDOWS:
        return []
    pdh, size = ctypes.WinDLL("pdh"), rm.wintypes.DWORD(0)
    pdh.PdhExpandWildCardPathW(None, path, None, ctypes.byref(size), 0)
    if not size.value:
        return []
    text = ctypes.create_unicode_buffer(size.value)
    if pdh.PdhExpandWildCardPathW(None, path, text, ctypes.byref(size), 0):
        return []
    return [part for part in text[:].split("\0") if part]


# --- Monitoring -------------------------------------------------------------


class CpuMonitor(rm.Monitor):
    """Samples the computer and the benchmark's own processes, and checks the safety limits."""

    def __init__(self, limits, read=None, on_trip=None):
        super().__init__(limits, read=read, on_trip=on_trip)
        self.root, self.last, self.cpu_high_since = None, None, None
        self.tree, self.tree_time = set(), 0

    def _start_gpu(self):
        super()._start_gpu()
        self.counters.add("cpu_performance_limit", r"\Processor Information(_Total)\% Performance Limit")
        for name, path in (("temperature", r"\Thermal Zone Information(*)\Temperature"),
                           ("throttle_reasons", r"\Thermal Zone Information(*)\Throttle Reasons"),
                           ("power", r"\Energy Meter(*PKG)\Power")):
            for number, counter in enumerate(expand(path)):
                self.counters.add(f"{name}:{number}", counter)

    def watch_tree(self, root):
        """Measure this process and everything it starts."""
        with self.lock:
            self.root, self.last, self.tree_time = root, None, 0

    def _read_hardware(self):
        gpu = self.latest_gpu if time.monotonic() - self.gpu_time < 5 else {}
        sample = {**system_memory(), **gpu}
        found = {}
        for name, value in self.counters.read().items():
            found.setdefault(name.split(":")[0], []).append(value)
        if "temperature" in found:
            sample["temperature_c"] = max(found.pop("temperature")) - 273.15
        if "power" in found:
            sample["cpu_power_w"] = sum(found.pop("power")) / 1000
        sample.update({name: max(values) for name, values in found.items()})
        sample["cpu_times"] = cpu_times()
        if self.root:
            if time.monotonic() - self.tree_time > 5:  # listing all processes is slow
                self.tree, self.tree_time = process_tree(self.root), time.monotonic()
            usage = [process_usage(pid) for pid in self.tree]
            for key in ("process_ram", "process_private", "process_cpu_seconds"):
                values = [row[key] for row in usage if key in row]
                if values:
                    sample[key] = sum(values)
        return self._add_loads(sample)

    def _add_loads(self, sample):
        """CPU load since the previous sample, where 100% means all logical CPUs."""
        now, before = sample.get("cpu_times"), self.last and self.last.get("cpu_times")
        if now and before and now[1] > before[1]:
            total = now[1] - before[1]
            sample["cpu_percent"] = 100 * (1 - (now[0] - before[0]) / total)
            seconds = [s.get("process_cpu_seconds") for s in (self.last, sample)]
            if None not in seconds and seconds[1] >= seconds[0]:
                sample["process_cpu_percent"] = min(100, 100 * (seconds[1] - seconds[0]) * 1e7 / total)
        self.last = sample
        return sample

    def violations(self, sample):
        found = super().violations(sample)
        # The GPU limits do not apply. GPU use is checked separately.
        found.pop("vram", None)
        found.pop("shared", None)
        commit = sample.get("commit_available")
        if "commit" in found and commit < self.limits["commit_emergency_mib"] * MIB:
            found["commit"] = (found["commit"][0], True)
        load = sample.get("cpu_percent")
        if load is not None and load > self.limits["max_cpu_percent"]:
            self.cpu_high_since = self.cpu_high_since or sample.get("time") or time.monotonic()
            if time.monotonic() - self.cpu_high_since >= self.limits["cpu_sustained_seconds"]:
                found["cpu"] = (f"the CPU has been above {self.limits['max_cpu_percent']:g}% for too long", False)
        else:
            self.cpu_high_since = None
        return found

    def stats(self, phase):
        """Averages and peaks of one phase. Values that were never measured are None."""
        with self.lock:
            rows = [s for s in self.samples if s["phase"] == phase]
        result = {"samples": len(rows), "seconds": round(rows[-1]["time"] - rows[0]["time"], 1) if rows else 0}

        def values(key):
            return [row[key] for row in rows if row.get(key) is not None]

        for key in ("ram_used", "commit_used", "swap_used", "process_ram", "process_private", "cpu_percent",
                    "process_cpu_percent", "gpu_percent", "vram_used", "pages_input", "pages_output",
                    "temperature_c", "cpu_power_w"):
            known = values(key)
            result[f"mean_{key}"] = statistics.fmean(known) if known else None
            result[f"peak_{key}"] = max(known, default=None)
        for key in ("ram_available", "commit_available", "cpu_performance_limit"):
            result[f"lowest_{key}"] = min(values(key), default=None)
        reasons = values("throttle_reasons")
        result["thermal_throttling_seen"] = any(reasons) if reasons else None
        for key in ("ram_used", "vram_used"):
            base = self.baseline.get(key)
            for kind in ("mean", "peak"):
                value = result[f"{kind}_{key}"]
                result[f"{kind}_extra_{key}"] = None if None in (value, base) else value - base
        return result

    def gpu_memory_of(self, pids):
        """Bytes of GPU memory the processes use on any adapter. None means it cannot be measured."""
        if not rm.WINDOWS or self.simulated:
            return None
        counters = rm.Counters()
        for pid in pids:
            for kind in ("Dedicated Usage", "Shared Usage"):
                for path in expand(rf"\GPU Process Memory(pid_{pid}_*)\{kind}"):
                    counters.add(path, path)
        try:
            # Windows lists only processes that have opened a GPU, so no entry means no GPU memory.
            return int(sum(counters.read().values())) if counters.query else None
        finally:
            counters.close()


METHOD = (
    "System values cover the whole computer, so other programs influence them. Extra RAM is the value minus the median "
    "of about 2 s before loading. Process values are the sum over the benchmark's own Ollama server and its inference "
    "process; process RAM is the working set, which Windows can shrink when memory is short. CPU percentages are "
    "averages between two samples and are normalized: 100% means all logical CPUs are busy, so 4 busy threads on a "
    "16-thread CPU are 25%. Temperature is the ACPI thermal zone, which may not be the CPU core itself. Power is the "
    "CPU package value reported by Windows. Peaks shorter than one sampling interval can be missed."
)
