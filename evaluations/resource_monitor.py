"""Read-only hardware measurements and safety limits for evaluate_models.py.

Nothing here changes a setting or stops a program. Every value that cannot be read
is None. Only the Python standard library is used:

- system RAM and commit charge: GlobalMemoryStatusEx
- dedicated VRAM and GPU load: nvidia-smi
- shared GPU memory and per-process GPU memory: Windows performance counters
- inference process RAM and CPU time: Windows process functions
"""

import ctypes
import re
import statistics
import subprocess
import sys
import threading
import time
from ctypes import wintypes
from pathlib import Path

WINDOWS = sys.platform == "win32"
MIB = 1024**2
RUNNER = "llama-server.exe"  # the inference process started by Ollama

DEFAULT_LIMITS = {
    "sample_seconds": 0.5,
    "ram_floor_mib": 768,  # pause, then stop, below this much available RAM
    "ram_emergency_mib": 384,  # stop immediately
    "default_expected_ram_mib": 1536,  # assumed RAM need while loading a model that was never measured
    "commit_floor_mib": 1536,  # free RAM plus page file that must remain
    "vram_floor_mib": 512,  # dedicated VRAM that must stay free
    "vram_overhead_mib": 768,  # context and working buffers on top of the model file
    "max_shared_gpu_increase_mib": 1024,
    "max_pages_output_per_second": 20000,  # writing memory to the page file
    "sustained_seconds": 5,  # how long a limit must be exceeded
    "pause_seconds": 60,  # how long to wait for memory to become free again
}

if WINDOWS:
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.OpenProcess.restype = wintypes.HANDLE
    kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    kernel32.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
    kernel32.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.c_void_p] * 4
    kernel32.K32GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]


# --- System and process memory ----------------------------------------------


class MemoryStatus(ctypes.Structure):
    _fields_ = [("length", ctypes.c_uint32), ("load", ctypes.c_uint32)] + [
        (name, ctypes.c_uint64)
        for name in ("total", "available", "commit_limit", "commit_available", "total_virtual",
                     "available_virtual", "extended")
    ]


class ProcessEntry(ctypes.Structure):
    _fields_ = [
        ("size", wintypes.DWORD), ("usage", wintypes.DWORD), ("pid", wintypes.DWORD),
        ("heap", ctypes.c_size_t), ("module", wintypes.DWORD), ("threads", wintypes.DWORD),
        ("parent", wintypes.DWORD), ("priority", ctypes.c_long), ("flags", wintypes.DWORD),
        ("name", ctypes.c_wchar * 260),
    ]


class ProcessMemory(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
        (name, ctypes.c_size_t)
        for name in ("peak_working_set", "working_set", "peak_paged_pool", "paged_pool",
                     "peak_nonpaged_pool", "nonpaged_pool", "pagefile", "peak_pagefile", "private")
    ]


def system_memory():
    """RAM and commit figures in bytes, or an empty dict."""
    if not WINDOWS:
        return {}
    status = MemoryStatus(length=ctypes.sizeof(MemoryStatus))
    if not kernel32.GlobalMemoryStatusEx(ctypes.byref(status)):
        return {}
    return {
        "ram_total": status.total, "ram_available": status.available,
        "commit_limit": status.commit_limit, "commit_available": status.commit_available,
    }


def cpu_times():
    """(idle, total) time of all CPU cores since startup, or None."""
    if not WINDOWS:
        return None
    idle, kernel, user = (ctypes.c_uint64() for _ in range(3))
    if not kernel32.GetSystemTimes(ctypes.byref(idle), ctypes.byref(kernel), ctypes.byref(user)):
        return None
    return idle.value, kernel.value + user.value  # kernel time includes idle time


def runner_pids():
    """Process IDs of Ollama's inference processes."""
    if not WINDOWS:
        return set()
    snapshot = kernel32.CreateToolhelp32Snapshot(2, 0)
    if snapshot in (None, wintypes.HANDLE(-1).value):
        return set()
    kernel32.Process32FirstW.argtypes = kernel32.Process32NextW.argtypes = [
        wintypes.HANDLE, ctypes.POINTER(ProcessEntry)]
    entry, found = ProcessEntry(size=ctypes.sizeof(ProcessEntry)), set()
    more = kernel32.Process32FirstW(snapshot, ctypes.byref(entry))
    while more:
        if entry.name.lower() == RUNNER:
            found.add(entry.pid)
        more = kernel32.Process32NextW(snapshot, ctypes.byref(entry))
    kernel32.CloseHandle(snapshot)
    return found


def process_usage(pid):
    """Memory in bytes and CPU seconds of one process, or an empty dict."""
    if not WINDOWS or not pid:
        return {}
    handle = kernel32.OpenProcess(0x1000, False, pid)  # limited, read-only query access
    if not handle:
        return {}
    try:
        memory = ProcessMemory(size=ctypes.sizeof(ProcessMemory))
        times = [ctypes.c_uint64() for _ in range(4)]
        usage = {}
        if kernel32.K32GetProcessMemoryInfo(handle, ctypes.byref(memory), memory.size):
            usage.update(process_ram=memory.working_set, process_private=memory.private,
                         process_peak_ram=memory.peak_working_set)
        if kernel32.GetProcessTimes(handle, *[ctypes.byref(t) for t in times]):
            usage["process_cpu_seconds"] = (times[2].value + times[3].value) / 1e7
        return usage
    finally:
        kernel32.CloseHandle(handle)


# --- GPU --------------------------------------------------------------------


def nvidia(fields):
    """Values for the first NVIDIA GPU, or None."""
    try:
        done = subprocess.run(
            ["nvidia-smi", f"--query-gpu={fields}", "--format=csv,noheader,nounits"],
            capture_output=True, text=True, timeout=15,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    lines = done.stdout.strip().splitlines()
    return [value.strip() for value in lines[0].split(",")] if done.returncode == 0 and lines else None


def vram():
    """Dedicated VRAM of the NVIDIA GPU in bytes, or an empty dict."""
    values = nvidia("memory.total,memory.used,memory.free")
    try:
        total, used, free = (int(value) * MIB for value in values)
    except (TypeError, ValueError):
        return {}
    return {"vram_total": total, "vram_used": used, "vram_free": free}


def parse_gpu(line):
    """One line of nvidia-smi. An idle GPU can report an error for its load but still valid memory."""
    values = {}
    for name, text, unit in zip(("vram_used", "vram_free", "gpu_percent"), line.split(","), (MIB, MIB, 1)):
        if text.strip().isdigit():
            values[name] = int(text) * unit
    return values


def nvidia_luid():
    """Windows' identifier of the NVIDIA adapter, as used in performance counter names."""
    if not WINDOWS:
        return None
    import winreg

    root = r"SOFTWARE\Microsoft\DirectX"
    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, root) as parent:
            for index in range(winreg.QueryInfoKey(parent)[0]):
                with winreg.OpenKey(parent, winreg.EnumKey(parent, index)) as key:
                    try:
                        if winreg.QueryValueEx(key, "VendorId")[0] == 0x10DE:
                            luid = winreg.QueryValueEx(key, "AdapterLuid")[0]
                            return f"luid_0x{luid >> 32:08X}_0x{luid & 0xFFFFFFFF:08X}"
                    except OSError:
                        continue
    except OSError:
        pass
    return None


class Counters:
    """Windows performance counters. A counter that does not exist reads as None."""

    class Value(ctypes.Structure):
        _fields_ = [("status", ctypes.c_uint32), ("value", ctypes.c_double)]

    def __init__(self):
        self.handles, self.query = {}, None
        if not WINDOWS:
            return
        self.pdh = ctypes.WinDLL("pdh")
        self.pdh.PdhAddEnglishCounterW.argtypes = [
            ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_void_p)]
        self.pdh.PdhCollectQueryData.argtypes = self.pdh.PdhCloseQuery.argtypes = [ctypes.c_void_p]
        self.pdh.PdhGetFormattedCounterValue.argtypes = [
            ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.POINTER(self.Value)]
        query = ctypes.c_void_p()
        if self.pdh.PdhOpenQueryW(None, ctypes.c_size_t(0), ctypes.byref(query)) == 0:
            self.query = query

    def add(self, name, path):
        handle = ctypes.c_void_p()
        if self.query and self.pdh.PdhAddEnglishCounterW(self.query, path, 0, ctypes.byref(handle)) == 0:
            self.handles[name] = handle

    def read(self):
        if not self.query or not self.handles:
            return {}
        self.pdh.PdhCollectQueryData(self.query)
        values = {}
        for name, handle in list(self.handles.items()):
            result = self.Value()
            if self.pdh.PdhGetFormattedCounterValue(handle, 0x200, None, ctypes.byref(result)) == 0:
                values[name] = result.value
        return values

    def close(self):
        if self.query:
            self.pdh.PdhCloseQuery(self.query)
            self.query = None


# --- Ollama's own log -------------------------------------------------------


class ServerLog:
    """Reads what the inference engine reports about layers and buffers while loading."""

    def __init__(self, path):
        self.path = Path(path) if path else None
        self.start = self._size()

    def _size(self):
        try:
            return self.path.stat().st_size if self.path else None
        except OSError:
            return None

    def allocation(self):
        """Layer and buffer figures written since this object was created, or None."""
        size = self._size()
        if size is None or self.start is None:
            return None
        try:
            with self.path.open("rb") as file:
                file.seek(self.start if size >= self.start else 0)
                text = file.read().decode("utf-8", "replace")
        except OSError:
            return None
        return parse_allocation(text)


def parse_allocation(text):
    # Ollama may try more than one configuration; the last attempt is the one in use.
    text = text[text.rfind('msg="starting llama-server"'):] if 'msg="starting llama-server"' in text else text
    layers = re.findall(r"offloaded (\d+)/(\d+) layers to GPU", text)
    if not layers:
        return None
    gpu, host = 0.0, 0.0
    for device, size in re.findall(r"(\S+)\s+(?:model|KV|RS|compute|output) buffer size\s*=\s*([\d.]+) MiB", text):
        if device.startswith("CUDA") and "Host" not in device:
            gpu += float(size)
        else:
            host += float(size)
    # The first entry is the main model. A small draft model may follow it.
    return {
        "layers_on_gpu": sum(int(a) for a, _ in layers),
        "layers_total": sum(int(b) for _, b in layers),
        "gpu_buffers_bytes": int(gpu * MIB),
        "host_buffers_bytes": int(host * MIB),
        "image_part_kept_in_ram": "--no-mmproj-offload" in text,
    }


# --- Monitoring -------------------------------------------------------------


class Monitor:
    """Samples resources in the background and checks the safety limits.

    `tripped` holds the reason once a limit was exceeded for too long.
    """

    PEAKS = ("ram_used", "commit_used", "vram_used", "shared_gpu", "process_ram", "process_private",
             "process_vram", "process_shared_gpu", "pages_input", "pages_output", "gpu_percent")
    LOWS = ("ram_available", "commit_available", "vram_free")

    def __init__(self, limits, read=None, on_trip=None):
        self.limits, self.on_trip = limits, on_trip
        self.samples, self.tripped, self.phase = [], None, "baseline"
        self.pid, self.baseline = None, {}
        self.exceeded = {}
        self.lock = threading.Lock()
        self.read = read or self._read_hardware
        self.simulated = read is not None
        self.smi, self.latest_gpu, self.gpu_time = None, {}, 0

    def __enter__(self):
        self.stopped = threading.Event()
        if not self.simulated:
            self._start_gpu()
        self._sample()  # the first counter reading only sets a starting point
        self.samples.clear()
        self.thread = threading.Thread(target=self._loop, daemon=True)
        self.thread.start()
        return self

    def __exit__(self, *_):
        self.stopped.set()
        self.thread.join(10)
        if self.smi:
            self.smi.terminate()  # our own nvidia-smi process
            self.smi.wait(10)
        if not self.simulated:
            self.counters.close()

    def _start_gpu(self):
        self.luid = nvidia_luid()
        self.counters = Counters()
        self.counters.add("pages_input", r"\Memory\Pages Input/sec")
        self.counters.add("pages_output", r"\Memory\Pages Output/sec")
        if self.luid:
            self.counters.add("shared_gpu", rf"\GPU Adapter Memory({self.luid}_phys_0)\Shared Usage")
        self.latest_gpu = vram()
        self.latest_gpu.pop("vram_total", None)
        self.gpu_time = time.monotonic()
        try:
            # One long-lived process is cheaper than starting nvidia-smi for every sample.
            self.smi = subprocess.Popen(
                ["nvidia-smi", "--query-gpu=memory.used,memory.free,utilization.gpu",
                 "--format=csv,noheader,nounits", f"-lms={int(self.limits['sample_seconds'] * 1000)}"],
                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
            )
            threading.Thread(target=self._follow_gpu, daemon=True).start()
        except OSError:
            self.smi = None

    def _follow_gpu(self):
        for line in self.smi.stdout:
            values = parse_gpu(line)
            if "vram_free" in values:
                self.latest_gpu, self.gpu_time = values, time.monotonic()

    def watch(self, pid):
        """Also measure this inference process."""
        with self.lock:
            self.pid = pid
            if pid and not self.simulated and self.luid:
                for name, counter in (("process_vram", "Dedicated Usage"), ("process_shared_gpu", "Shared Usage")):
                    self.counters.add(name, rf"\GPU Process Memory(pid_{pid}_{self.luid}_phys_0)\{counter}")

    def _read_hardware(self):
        # Old GPU values would hide a problem, so they are dropped.
        gpu = self.latest_gpu if time.monotonic() - self.gpu_time < 5 else {}
        sample = {**system_memory(), **gpu, **self.counters.read(), **process_usage(self.pid)}
        sample["cpu_times"] = cpu_times()
        return sample

    def _sample(self):
        with self.lock:
            sample = self.read()
            if "ram_total" in sample:
                sample["ram_used"] = sample["ram_total"] - sample["ram_available"]
            if "commit_limit" in sample:
                sample["commit_used"] = sample["commit_limit"] - sample["commit_available"]
            sample["time"], sample["phase"] = time.monotonic(), self.phase
            self.samples.append(sample)
        self._check(sample)
        return sample

    def _loop(self):
        while not self.stopped.wait(self.limits["sample_seconds"]):
            try:
                self._sample()
            except Exception as error:  # without measurements nothing would protect the computer
                self._trip(f"resource monitoring failed: {error}")
                return

    def latest(self):
        with self.lock:
            return self.samples[-1] if self.samples else {}

    def _trip(self, reason):
        if self.tripped is None:
            self.tripped = reason
            if self.on_trip:
                self.on_trip()

    def violations(self, sample):
        """Limits exceeded in this sample, as {name: (message, act immediately)}."""
        limit = lambda name: self.limits[name] * MIB
        found = {}
        ram, commit = sample.get("ram_available"), sample.get("commit_available")
        free, shared = sample.get("vram_free"), sample.get("shared_gpu")
        if ram is not None and ram < limit("ram_floor_mib"):
            found["ram"] = (f"only {ram / MIB:.0f} MiB of RAM available", ram < limit("ram_emergency_mib"))
        if commit is not None and commit < limit("commit_floor_mib"):
            found["commit"] = (f"only {commit / MIB:.0f} MiB of RAM plus page file left", False)
        if free is not None and free < limit("vram_floor_mib"):
            found["vram"] = (f"only {free / MIB:.0f} MiB of dedicated VRAM free", False)
        if free is None and "vram_free" in self.baseline:
            found["vram"] = ("dedicated VRAM can no longer be measured", False)
        if shared is not None and self.baseline.get("shared_gpu") is not None:
            extra = shared - self.baseline["shared_gpu"]
            if extra > limit("max_shared_gpu_increase_mib"):
                found["shared"] = (f"shared GPU memory grew by {extra / MIB:.0f} MiB", False)
        if (sample.get("pages_output") or 0) > self.limits["max_pages_output_per_second"]:
            found["paging"] = (f"heavy paging ({sample['pages_output']:.0f} pages/s written)", False)
        return found

    def _check(self, sample):
        found = self.violations(sample)
        self.exceeded = {name: self.exceeded.get(name, sample["time"]) for name in found}
        for name, (message, immediately) in found.items():
            if immediately or sample["time"] - self.exceeded[name] >= self.limits["sustained_seconds"]:
                self._trip(message)

    def set_baseline(self, seconds=2.0):
        """Average a short quiet period before loading a model."""
        time.sleep(seconds)
        with self.lock:
            rows = [s for s in self.samples if s["phase"] == "baseline"] or self.samples[-1:]
        keys = {key for row in rows for key, value in row.items() if isinstance(value, (int, float))} - {"time"}
        self.baseline = {key: statistics.median([r[key] for r in rows if key in r]) for key in keys}
        return self.baseline

    def wait_for_headroom(self, say=print):
        """Pause while a limit is exceeded. Returns False if memory did not recover in time."""
        if not self.thread.is_alive():
            return False
        found = self.violations(self.latest())
        if not found:
            self.tripped = None
            return True
        reason = "; ".join(message for message, _ in found.values())
        say(f"  Paused: {reason}. Waiting up to {self.limits['pause_seconds']} s.")
        deadline = time.monotonic() + self.limits["pause_seconds"]
        while time.monotonic() < deadline:
            time.sleep(self.limits["sample_seconds"])
            found = self.violations(self.latest())
            if any(immediately for _, immediately in found.values()):
                break
            if not found:
                self.tripped = None
                say("  Continuing.")
                return True
        self.tripped = self.tripped or reason
        return False

    def summary(self, phase):
        """Peaks, lows and averages of one phase."""
        with self.lock:
            rows = [s for s in self.samples if s["phase"] == phase]
        known = lambda key: [row[key] for row in rows if row.get(key) is not None]
        result = {"samples": len(rows), "seconds": round(rows[-1]["time"] - rows[0]["time"], 1) if rows else 0}
        for key in self.PEAKS:
            result[f"peak_{key}"] = max(known(key), default=None)
        for key in self.LOWS:
            result[f"lowest_{key}"] = min(known(key), default=None)
        for key in ("ram_used", "commit_used", "vram_used", "shared_gpu"):
            peak, base = result[f"peak_{key}"], self.baseline.get(key)
            result[f"extra_{key}"] = None if peak is None or base is None else peak - base
        loads = known("gpu_percent")
        result["mean_gpu_percent"] = round(statistics.mean(loads), 1) if loads else None
        times = known("cpu_times")
        result["mean_cpu_percent"] = result["mean_process_cpu_percent"] = None
        if len(times) > 1 and times[-1][1] > times[0][1]:
            total = times[-1][1] - times[0][1]
            result["mean_cpu_percent"] = round(100 * (1 - (times[-1][0] - times[0][0]) / total), 1)
            used = known("process_cpu_seconds")
            if len(used) > 1:
                result["mean_process_cpu_percent"] = round(100 * (used[-1] - used[0]) * 1e7 / total, 1)
        return result


METHOD = (
    "RAM, commit, VRAM, shared GPU memory, paging and CPU/GPU load are measured for the whole computer, so other "
    "programs influence them. 'extra' values are the peak minus the median of about 2 s before loading. 'process' "
    "values belong to Ollama's llama-server process only. Its RAM figure is the working set, which Windows can reduce "
    "under memory pressure; its private figure includes memory that was paged out and may include memory backing GPU "
    "allocations. Shared GPU memory is system RAM and is also counted as RAM. Spikes shorter than one sampling "
    "interval can be missed."
)
