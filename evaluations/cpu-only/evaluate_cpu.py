"""CPU-only benchmark of local AI models for Project Eclipse.

    python evaluate_cpu.py --dry-run             check everything, load nothing
    python evaluate_cpu.py --smoke               6 test cases per model
    python evaluate_cpu.py                       3 complete runs per model
    python evaluate_cpu.py --models granite-4.1-3b --threads 6 --runs 1
    python evaluate_cpu.py --resume results/<folder>

The test cases, prompt, label check and scoring are imported from the GPU evaluation
(../evaluate_models.py), so nothing can drift apart. Inference runs in a private,
temporary Ollama server that cannot see any GPU. The normal Ollama app is not touched,
no other program is closed and nothing is downloaded.
"""

import argparse
import contextlib
import ctypes
import json
import os
import re
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import time
from datetime import datetime
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
import evaluate_models as em
import monitor_resources as mr
import report_cpu

RESULTS_DIR = HERE / "results"
MODEL_KEYS = ("qwen3.5-4b", "qwen3-4b-instruct", "ministral-3-3b", "granite-4.1-3b")
SCHEMA = 1
WARM_UPS = 3
SERVER_START_SECONDS = 60
# RAM for the conversation memory and working buffers on top of the model file.
RAM_OVERHEAD_MIB = 768
# Every known way to hide GPUs from the inference engine. This matters because the engine can
# send large prompt calculations to a visible GPU even when no model layer is stored there.
NO_GPU = {
    "OLLAMA_LLM_LIBRARY": "cpu", "OLLAMA_VULKAN": "0", "OLLAMA_IGPU_ENABLE": "0", "CUDA_VISIBLE_DEVICES": "-1",
    "HIP_VISIBLE_DEVICES": "-1", "ROCR_VISIBLE_DEVICES": "-1", "GPU_DEVICE_ORDINAL": "-1",
    "GGML_VK_VISIBLE_DEVICES": "-1",
}

# The engine can keep copies of old prompts in up to 8 GB of RAM. In the GPU evaluation the four models
# stored at most one prompt, because all prompts start alike. It is off here, so that it can never fill the memory of this computer.
SAVE_RAM = {"LLAMA_ARG_CACHE_RAM": "0"}


class GpuUsed(em.ModelFailure):
    """CPU-only inference could not be confirmed."""


# --- Private Ollama server --------------------------------------------------


class JobLimits(ctypes.Structure):
    """JOBOBJECT_EXTENDED_LIMIT_INFORMATION; only `flags` is used."""

    _fields_ = [("times", ctypes.c_int64 * 2), ("flags", ctypes.c_uint32), ("sizes", ctypes.c_size_t * 2),
                ("active", ctypes.c_uint32), ("affinity", ctypes.c_size_t), ("classes", ctypes.c_uint32 * 2),
                ("io", ctypes.c_uint64 * 6), ("memory", ctypes.c_size_t * 4)]


def end_with_us(process):
    """Let Windows end the private server if this program is closed or crashes."""
    if os.name != "nt":
        return None
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.CreateJobObjectW.restype = ctypes.c_void_p
    kernel32.SetInformationJobObject.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p, ctypes.c_uint32]
    kernel32.AssignProcessToJobObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    job = kernel32.CreateJobObjectW(None, None)
    limits = JobLimits(flags=0x2000)  # end all processes of this job when its handle is closed
    if not job or not kernel32.SetInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits)) \
            or not kernel32.AssignProcessToJobObject(job, int(process._handle)):
        print("Warning: if this window is closed, the private Ollama server may have to be ended in Task Manager.")
    return job


class CpuServer(em.Ollama):
    """A temporary Ollama server without access to any GPU."""

    def __init__(self, threads):
        super().__init__()
        self.options = {**em.OPTIONS, "num_gpu": 0, "num_thread": threads}
        self.process = self.log = self.log_path = self.job = None

    def __enter__(self):
        program = find_ollama()
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            self.port = free.getsockname()[1]
        # NOPRUNE: starting this server must never clean up the user's model files.
        environment = {**os.environ, **NO_GPU, **SAVE_RAM, "OLLAMA_HOST": f"127.0.0.1:{self.port}", "OLLAMA_NOPRUNE": "1",
                       "OLLAMA_NO_CLOUD": "1", "OLLAMA_MAX_LOADED_MODELS": "1", "OLLAMA_NUM_PARALLEL": "1"}
        handle, name = tempfile.mkstemp(prefix="eclipse-cpu-benchmark-", suffix=".log")
        self.log, self.log_path = os.fdopen(handle, "wb"), Path(name)
        started = time.perf_counter()
        try:
            self.process = subprocess.Popen(
                [program, "serve"], env=environment, stdin=subprocess.DEVNULL, stdout=self.log, stderr=self.log,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
            self.job = end_with_us(self.process)
            while True:
                try:
                    self.number = self.call("/api/version", timeout=2)["version"]
                    break
                except (ConnectionError, TimeoutError):
                    if self.process.poll() is not None or time.perf_counter() - started > SERVER_START_SECONDS:
                        raise em.ModelFailure("The private Ollama server did not start.") from None
                    time.sleep(0.1)
        except BaseException:
            self.__exit__()
            raise
        self.start_seconds = round(time.perf_counter() - started, 3)
        return self

    def __exit__(self, *_):
        """End only the processes that this server started."""
        if self.process:
            children = mr.process_tree(self.process.pid) - {self.process.pid}
            self.process.terminate()
            self.process.wait(15)
            if os.name != "nt":
                mr.end_processes(children)
        if self.job:
            kernel32 = ctypes.WinDLL("kernel32")
            kernel32.CloseHandle.argtypes = [ctypes.c_void_p]
            kernel32.CloseHandle(self.job)  # also ends an inference process that is still running
            self.job = None
        self.log.close()
        for _ in range(50):  # Windows keeps the file locked until the last process has ended
            with contextlib.suppress(PermissionError):
                self.log_path.unlink(missing_ok=True)
                break
            time.sleep(0.1)

    def read_log(self, start=0):
        """(text, end position) of the server log."""
        # A separate handle, because sharing one would also share the server's writing position.
        with self.log_path.open("rb") as file:
            file.seek(start)
            text = file.read()
        return text.decode("utf-8", "replace"), start + len(text)

    def load(self, tag):
        return self.call("/api/generate", {"model": tag, "keep_alive": "30m", "options": self.options},
                         em.LOAD_TIMEOUT, can_abort=True)

    def chat(self, tag, model, prompt, timeout):
        body = {"model": tag, "messages": [{"role": "user", "content": prompt}], "stream": False,
                "keep_alive": "30m", "options": self.options}
        if model["disable_thinking"]:
            body["think"] = False
        return self.call("/api/chat", body, timeout, can_abort=True)


def find_ollama():
    program = shutil.which("ollama")
    if not program and os.name == "nt":
        usual = Path(os.environ.get("LOCALAPPDATA", "")) / "Programs" / "Ollama" / "ollama.exe"
        program = str(usual) if usual.is_file() else None
    if not program:
        raise em.SetupError("Ollama was not found. Get it from https://ollama.com/download")
    return program


# --- CPU-only check ---------------------------------------------------------


def parse_engine_log(text):
    """What the inference engine says about threads, devices and buffers."""
    text = text[max(0, text.rfind('msg="starting llama-server"')):]
    threads = re.search(r"system_info: n_threads = (\d+) \(n_threads_batch = (\d+)\)", text)
    layers = re.findall(r"offloaded (\d+)/(\d+) layers to GPU", text)
    buffers = [(device, float(size)) for device, size in re.findall(
        r"([\w.]+)\s+(?:model|KV|RS|compute|output) buffer size\s*=\s*([\d.]+) MiB", text)]
    command = re.search(r"starting llama-server\" cmd=\"(.*?)\"\s*$", text, re.M)
    return {
        "threads": int(threads[1]) if threads else None,
        "threads_for_prompts": int(threads[2]) if threads else None,
        "layers_on_gpu": sum(int(a) for a, _ in layers) if layers else 0,
        "layers_total": sum(int(b) for _, b in layers) if layers else None,
        "gpu_devices": sorted({d for d, _ in buffers if re.match(r"(?i)(cuda|vulkan|rocm|hip|metal|sycl)", d)}
                              | set(re.findall(r"using device (\S+)", text))),
        "cpu_buffers_mib": round(sum(size for device, size in buffers if device.upper().startswith("CPU")), 1),
        # Without the paths, which contain the Windows user name.
        "stores_old_prompts": "prompt cache is enabled" in text,
        "engine_options": re.sub(r"\S*[\\/]\S*", "<path>", command[1]) if command else None,
    }


def check_cpu_only(server, monitor, pids):
    """Collect independent evidence. Raise GpuUsed if any of it shows GPU use or if too little is known."""
    text, _ = server.read_log()
    log = parse_engine_log(text)
    loaded = server.loaded()
    libraries, unreadable = set(), False
    for pid in pids:
        names = mr.loaded_libraries(pid)
        unreadable |= names is None
        libraries |= {name for name in names or () if name.startswith(mr.GPU_LIBRARIES)}
    evidence = {
        "engine_devices": re.findall(r'msg="inference compute" .*?library=(\w+)', text),
        "vram_reported_by_ollama": sum(entry.get("size_vram") or 0 for entry in loaded),
        "gpu_libraries_in_process": None if unreadable or not pids else sorted(libraries),
        "gpu_memory_of_process": monitor.gpu_memory_of(pids),
        **log,
    }
    problems = []
    if evidence["engine_devices"] != ["cpu"]:
        problems.append(f"the engine reports the devices {evidence['engine_devices'] or 'unknown'}")
    if log["threads"] is None:
        problems.append("the engine log could not be read")
    elif log["threads"] != server.options["num_thread"]:
        problems.append(f"the engine uses {log['threads']} threads instead of {server.options['num_thread']}")
    if log["layers_on_gpu"] or log["gpu_devices"]:
        problems.append(f"GPU devices in use: {log['gpu_devices']}, {log['layers_on_gpu']} layers")
    if evidence["vram_reported_by_ollama"]:
        problems.append("Ollama reports GPU memory")
    if libraries:
        problems.append(f"GPU libraries are loaded: {', '.join(sorted(libraries))}")
    if evidence["gpu_memory_of_process"]:
        problems.append(f"the process uses {evidence['gpu_memory_of_process'] / mr.MIB:.0f} MiB of GPU memory")
    evidence["verified"] = not problems
    if problems:
        raise GpuUsed("CPU-only inference is not confirmed: " + "; ".join(problems))
    return evidence


# --- Resource checks --------------------------------------------------------


def shortages(sample, need_mib, limits):
    missing = []
    for key, name, floor in (("ram_available", "RAM", "ram_floor_mib"),
                             ("commit_available", "RAM plus page file", "commit_floor_mib")):
        if sample.get(key) is None:
            if key == "ram_available":
                return ["free RAM cannot be measured, so safety cannot be checked"]
            continue
        free = sample[key] / mr.MIB
        if free < need_mib + limits[floor]:
            missing.append(f"not enough {name}: about {need_mib:.0f} MiB needed plus {limits[floor]:.0f} MiB kept free, "
                           f"{free:.0f} MiB available")
    return missing


def needed_ram(model):
    return model["download_bytes"] / mr.MIB + RAM_OVERHEAD_MIB


def wait_for_ram(monitor, model, limits):
    """Wait a while for enough RAM, then raise ResourceSkip."""
    deadline, told = time.monotonic() + limits["pause_seconds"], False
    while missing := shortages(monitor.latest(), needed_ram(model), limits):
        if time.monotonic() > deadline or "measured" in missing[0]:
            raise em.ResourceSkip("; ".join(missing))
        if not told:
            print(f"  Waiting up to {limits['pause_seconds']:g} s: {'; '.join(missing)}", flush=True)
            told = True
        time.sleep(limits["sample_seconds"])
    monitor.tripped = None


def other_models_loaded():
    """Models in the user's normal Ollama server. They are never unloaded."""
    try:
        return [entry["name"] for entry in em.Ollama().loaded()]
    except (ConnectionError, TimeoutError, em.ModelFailure, em.SetupError):
        return []  # it is not running


# --- Benchmark --------------------------------------------------------------


def engine_timing(text):
    """Work actually done for one request. Ollama's own figure also counts reused prompt tokens."""
    prompt = re.findall(r"prompt eval time =\s*([\d.]+) ms /\s*(\d+) tokens", text)
    answer = re.findall(r"(?<!prompt )eval time =\s*([\d.]+) ms /\s*(\d+) tokens", text)
    return {
        "prompt_seconds": float(prompt[-1][0]) / 1000 if prompt else None,
        "prompt_tokens_processed": int(prompt[-1][1]) if prompt else None,
        "generation_seconds": float(answer[-1][0]) / 1000 if answer else None,
    }


def timed_case(server, tag, model, case, timeout):
    _, position = server.read_log()
    result = em.run_case(server, tag, model, case, timeout)
    if result["outcome"] not in ("timeout", "error"):
        text = ""
        for _ in range(10):  # the engine writes its timing just after it has answered
            text, _ = server.read_log(position)
            if "total time =" in text:
                break
            time.sleep(0.01)
        result.update({key: value for key, value in engine_timing(text).items()
                       if value is not None or key == "prompt_tokens_processed"})
    return result


def warm_up_cases(count):
    case = em.WARM_UP_CASE
    for number in range(count):
        yield {"id": f"WARM-{number + 1}", "expected": "unrelated", "group": {}, "assignment": case["assignment"],
               "metadata": {**case["metadata"], "title": f"{case['metadata']['title']} ({number + 1})"}}


def run_once(server, tag, model, cases, number, settings, monitor, progress):
    """One pass over all test cases. Returns (results, stop reason, kind)."""
    results, failures = [], 0
    monitor.phase = f"run {number}"
    say = lambda text: print(text, flush=True)
    try:
        for index, case in enumerate(cases, start=1):
            for _ in range(1 + em.MAX_RESTARTS):
                if not monitor.wait_for_headroom(say):
                    return results, monitor.tripped, "resources"
                server.aborted.clear()
                result = timed_case(server, tag, model, case, settings["timeout_seconds"])
                if not monitor.tripped or result["outcome"] != "error":
                    break  # otherwise the monitor cancelled the request, so it says nothing about the model
            else:
                return results, monitor.tripped, "resources"
            result.update(run=number, dataset=case["dataset"])
            results.append(result)
            progress(result)
            if index % 10 == 0 or index == len(cases) or result["outcome"] in ("timeout", "error"):
                free = monitor.latest().get("ram_available")
                correct = sum(r["correct"] for r in results)
                say(f"  run {number}/{settings['runs']}, case {index:>3}/{len(cases)}: {result['response_seconds']:.2f} s, "
                    f"{correct}/{index} labels correct, RAM free: {'n/a' if free is None else f'{free / mr.MIB:.0f} MiB'}")
            failures = failures + 1 if result["outcome"] in ("timeout", "error") else 0
            if failures == em.MAX_CONSECUTIVE_FAILURES:
                return results, f"{failures} timeouts or errors in a row: {result['note']}", "failure"
    except KeyboardInterrupt:
        return results, "interrupted by the user", "interrupted"
    return results, None, None


def benchmark_model(model, cases, settings, limits, record, save, progress):
    """Benchmark one model and fill `record`. Returns True if the user interrupted."""
    others = other_models_loaded()
    if others:
        raise em.ResourceSkip(f"{', '.join(others)} is loaded in your normal Ollama and was left alone. "
                              "It would distort the measurements. Unload it with: ollama stop MODEL")
    server = CpuServer(settings["threads"])
    with mr.CpuMonitor(limits, on_trip=server.abort) as monitor:
        record["baseline"] = monitor.set_baseline(max(2, 3 * limits["sample_seconds"]))
        wait_for_ram(monitor, model, limits)
        stopped = None
        try:
            with server:
                monitor.watch_tree(server.process.pid)
                entry = em.find_installed(model, server.installed())
                if not entry:
                    raise em.ModelFailure(em.missing_reason(model, server.installed()))
                record["identity"] = em.identify(server, model, entry)
                record["ollama_version"], tag = server.number, entry["name"]
                print(f"  Loading {tag} with {settings['threads']} CPU threads ...", flush=True)
                monitor.phase = "loading"
                server.aborted.clear()
                started = time.perf_counter()
                try:
                    server.load(tag)
                    record["loading"] = {"server_start_seconds": server.start_seconds,
                                         "load_seconds": round(time.perf_counter() - started, 3)}
                    monitor.phase = "loaded"
                    with monitor.lock:
                        monitor.tree_time = 0
                    pids = mr.process_tree(server.process.pid)
                    time.sleep(3 * limits["sample_seconds"])
                    if [e["digest"] for e in server.loaded()] != [entry["digest"]]:
                        raise em.ModelFailure("The expected model is not the only loaded model.")
                    record["cpu_only"] = {"after_loading": check_cpu_only(server, monitor, pids)}
                    monitor.phase = "warm-up"
                    record["warm_up"] = [timed_case(server, tag, model, case, max(300, settings["timeout_seconds"]))
                                         for case in warm_up_cases(settings["warm_up_requests"])]
                except (ConnectionError, em.ModelFailure):
                    if monitor.tripped:
                        raise em.ResourceSkip(f"stopped while loading: {monitor.tripped}") from None
                    raise
                failed = [r for r in record["warm_up"] if r["outcome"] in ("timeout", "error")]
                if failed:
                    if monitor.tripped:
                        raise em.ResourceSkip(f"stopped during the warm-up: {monitor.tripped}")
                    raise em.ModelFailure(f"The warm-up failed: {failed[0]['note']}")
                cold = record["warm_up"][0]["response_seconds"]
                record["loading"].update(
                    first_request_seconds=cold,
                    ready_seconds=round(server.start_seconds + record["loading"]["load_seconds"], 3),
                    cold_start_seconds=round(server.start_seconds + record["loading"]["load_seconds"] + cold, 3))
                print(f"  CPU only: confirmed. Loaded in {record['loading']['load_seconds']:.1f} s, "
                      f"first answer {cold:.1f} s, then {record['warm_up'][-1]['response_seconds']:.1f} s", flush=True)
                finished = {run["run"] for run in record["runs"] if run["completed"]}
                for number in range(1, settings["runs"] + 1):
                    if number in finished:
                        continue
                    started, begun = time.monotonic(), datetime.now().astimezone().isoformat(timespec="seconds")
                    results, reason, kind = run_once(server, tag, model, cases, number, settings, monitor, progress)
                    run = {"run": number, "completed": reason is None, "stopped_by": kind, "reason": reason,
                           "started_at": begun, "seconds": round(time.monotonic() - started, 1),
                           "cases_finished": len(results), "resources": monitor.stats(f"run {number}"), "results": results}
                    record["runs"] = [r for r in record["runs"] if r["run"] != number] + [run]
                    save()
                    if kind == "interrupted":
                        return True
                    if kind == "resources":
                        raise em.ResourceSkip(f"stopped in run {number} after {len(results)} of {len(cases)} cases: {reason}")
                    if kind:
                        raise em.ModelFailure(f"stopped in run {number} after {len(results)} of {len(cases)} cases: {reason}")
                    # Check again after the work, when a GPU would have been used.
                    record["cpu_only"][f"after_run_{number}"] = check_cpu_only(server, monitor, mr.process_tree(server.process.pid))
        finally:
            monitor.phase = "released"
            monitor.watch_tree(None)
            for phase in ("loading", "loaded", "warm-up"):
                record.setdefault("resources", {})[phase] = monitor.stats(phase)
            if server.process:
                settle(monitor, settings["settle_seconds"])
                record["resources"]["released"] = monitor.stats("released")
                record["released"] = server.process.poll() is not None and not mr.process_tree(server.process.pid)
    return False


def settle(monitor, seconds):
    """Give Windows time to take the memory back before the next baseline."""
    with contextlib.suppress(KeyboardInterrupt):
        time.sleep(seconds)


# --- Session ----------------------------------------------------------------


def load_cases(smoke):
    cases = []
    for name in em.DATASETS:
        rows = em.load_dataset(name)
        if smoke:  # the same cases as in the smoke test of the GPU evaluation
            rows = [next(c for c in rows if em.decide(c["expected"]) == d) for d in ("ALLOW", "BLOCK")]
        cases += [{**case, "dataset": name} for case in rows]
    return cases


def conditions(settings, cases):
    """Everything that must be equal before old and new runs may be combined."""
    return em.sha([em.sha([(c["id"], c["assignment"], c["metadata"], c["expected"]) for c in cases]), em.OPTIONS,
                   em.base.INSTRUCTIONS, em.base.QUESTION, em.base.FEW_SHOT_EXAMPLES,
                   {k: settings[k] for k in ("threads", "timeout_seconds", "warm_up_requests", "smoke")}])


def write_text(path, text):
    """Replace one of our own result files without ever leaving a half-written one."""
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(text, encoding="utf-8", newline="\n")
    temporary.replace(path)


def run_session(models, cases, settings, limits, folder, summary):
    holder = em.reserve_single_run()
    em.keep_awake()
    folder.mkdir(parents=True, exist_ok=True)
    interrupted = False
    records = {record["key"]: record for record in summary["models"]}

    def save():
        summary["models"] = list(records.values())
        write_text(folder / "summary.json", json.dumps(summary, indent=1, ensure_ascii=False) + "\n")

    try:
        # Every finished case is written at once, so even a power failure loses at most one.
        with (folder / "progress.jsonl").open("a", encoding="utf-8", newline="\n") as log:
            for position, model in enumerate(models, start=1):
                print(f"\n[{position}/{len(models)}] {model['name']} ({model['quantization']})", flush=True)
                record = records.setdefault(model["key"], {"key": model["key"], "model": model, "runs": []})
                if sum(run["completed"] for run in record["runs"]) >= settings["runs"]:
                    print("  Already finished, skipped.")
                    continue

                def progress(result, key=model["key"]):
                    log.write(json.dumps({"model": key, **result}, ensure_ascii=False) + "\n")
                    log.flush()

                try:
                    interrupted = benchmark_model(model, cases, settings, limits, record, save, progress)
                    record["status"], record["reason"] = ("interrupted", "by the user") if interrupted else ("completed", None)
                except em.ResourceSkip as skip:
                    record["status"], record["reason"] = "stopped by resource limits", str(skip)
                except (em.ModelFailure, ConnectionError, TimeoutError, OSError) as error:
                    record["status"], record["reason"] = "failed", str(error) or type(error).__name__
                except KeyboardInterrupt:
                    record["status"], record["reason"], interrupted = "interrupted", "by the user", True
                print(f"  {record['status'].capitalize()}" + (f": {record['reason']}" if record["reason"] else ""), flush=True)
                save()
                if interrupted:
                    break
    finally:
        holder.close()
        save()
        report_cpu.write_reports(folder, summary, cases, write_text)
    print("\n=== Summary ===")
    for line in report_cpu.terminal_summary(summary):
        print(line)
    print(f"\nResults: {folder}")
    if interrupted or any(record["status"] != "completed" for record in records.values()):
        print(f"Continue later with: python evaluations/cpu-only/evaluate_cpu.py --resume \"{folder}\"")
    return interrupted


def print_plan(models, cases, settings, limits, summary):
    hardware, memory = summary["hardware"], mr.system_memory()
    print(f"CPU: {hardware['cpu']}, {hardware['physical_cores']} cores, {hardware['logical_threads']} threads. "
          f"Inference threads: {settings['threads']}")
    if memory:
        print(f"RAM: {memory['ram_available'] / mr.MIB:.0f} of {memory['ram_total'] / mr.MIB:.0f} MiB available")
    print(f"{len(models)} model(s), {settings['runs']} run(s) of {len(cases)} test cases each")
    try:
        installed = em.Ollama().installed()
    except (ConnectionError, TimeoutError, em.SetupError):
        installed = None
        print("Your normal Ollama is not running, so installed models are checked when the benchmark starts.")
    for model in models:
        missing = shortages(memory, needed_ram(model), limits)
        if installed is not None:
            entry = em.find_installed(model, installed)
            if entry:
                identity = em.identify(em.Ollama(), model, entry)
                state = f"{entry['name']}, verified {identity['quantization']}, digest {entry['digest'][:12]}"
            else:
                state = em.missing_reason(model, installed)
        else:
            state = model["ollama_tag"]
        print(f"  {model['key']}: {state}; " + ("; ".join(missing) if missing else "enough RAM now"))


def positive_int(text):
    value = int(text)
    if value < 1:
        raise argparse.ArgumentTypeError("must be 1 or more")
    return value


def parse_arguments(config, arguments=None):
    limits = {**mr.DEFAULT_LIMITS, **{k: v for k, v in config.get("resource_limits", {}).items() if k != "sample_seconds"}}
    cores = mr.physical_cores() or max(1, (os.cpu_count() or 2) // 2)
    seconds = em.base.positive_seconds
    parser = argparse.ArgumentParser(description="CPU-only benchmark of local AI models for Project Eclipse.")
    parser.add_argument("--models", nargs="+", choices=MODEL_KEYS, default=list(MODEL_KEYS), metavar="KEY",
                        help=f"models to test (default: all of {', '.join(MODEL_KEYS)})")
    parser.add_argument("--runs", type=positive_int, help="complete runs per model (default: 3, smoke test: 1)")
    parser.add_argument("--threads", type=positive_int, default=max(1, cores // 2), metavar="N",
                        help=f"CPU threads for inference (default: half of the physical cores, here {max(1, cores // 2)})")
    parser.add_argument("--timeout", type=seconds, default=em.DEFAULT_TIMEOUT, metavar="SECONDS",
                        help=f"longest wait for each answer (default: {em.DEFAULT_TIMEOUT})")
    parser.add_argument("--interval", type=seconds, default=limits["sample_seconds"], metavar="SECONDS",
                        help=f"time between resource measurements (default: {limits['sample_seconds']:g})")
    parser.add_argument("--min-free-ram", type=positive_int, default=limits["ram_floor_mib"], metavar="MIB",
                        help=f"RAM that must stay available (default: {limits['ram_floor_mib']})")
    parser.add_argument("--max-cpu", type=seconds, default=limits["max_cpu_percent"], metavar="PERCENT",
                        help=f"highest lasting CPU load of the whole computer (default: {limits['max_cpu_percent']})")
    parser.add_argument("--pause", type=seconds, default=limits["pause_seconds"], metavar="SECONDS",
                        help=f"how long to wait when resources are low (default: {limits['pause_seconds']})")
    parser.add_argument("--smoke", action="store_true", help="quick test with 6 cases per model")
    parser.add_argument("--dry-run", action="store_true", help="check the setup and show the plan without loading a model")
    parser.add_argument("--resume", type=Path, metavar="FOLDER", help="add missing runs to an earlier results folder")
    options = parser.parse_args(arguments)
    if options.threads > (os.cpu_count() or options.threads):
        parser.error(f"--threads must not exceed the {os.cpu_count()} logical threads of this CPU")
    if options.min_free_ram <= limits["ram_emergency_mib"]:
        parser.error(f"--min-free-ram must be above the emergency limit of {limits['ram_emergency_mib']} MiB")
    limits.update(sample_seconds=options.interval, ram_floor_mib=options.min_free_ram,
                  max_cpu_percent=options.max_cpu, pause_seconds=options.pause)
    settings = {
        "threads": options.threads, "runs": options.runs or (1 if options.smoke else 3),
        "timeout_seconds": options.timeout, "smoke": options.smoke, "warm_up_requests": WARM_UPS,
        "settle_seconds": 10, "concurrent_requests": 1, "retries_after_timeout_or_error": 0, "thinking": "disabled",
    }
    return options, settings, limits


def main(arguments=None):
    sys.stdout.reconfigure(errors="replace")  # keep printing even if the terminal cannot show a character
    config = em.load_config()
    options, settings, limits = parse_arguments(config, arguments)
    em.base.check_examples()
    known = {model["key"]: model for model in config["models"]}
    if options.resume:
        folder = options.resume.resolve()
        summary = em.read_json(folder / "summary.json")
        # The original settings are used, so that all runs stay comparable.
        runs = max(settings["runs"], summary["settings"]["runs"]) if options.runs else summary["settings"]["runs"]
        settings = {**summary["settings"], "runs": runs}
        if "--models" not in (arguments or sys.argv):
            options.models = [key for key in summary["selected_models"]]
        summary["selected_models"] = list(dict.fromkeys([*summary["selected_models"], *options.models]))
        summary["settings"] = settings
    models = [known[key] for key in options.models]
    cases = load_cases(settings["smoke"])
    if options.resume:
        if summary["schema"] != SCHEMA or summary["conditions"] != conditions(settings, cases):
            raise em.SetupError("This folder used other test cases, prompts or settings, so it cannot be continued.")
        for record in summary["models"]:
            if record["model"]["digest"] != known[record["key"]]["digest"]:
                raise em.SetupError(f"{record['key']} was tested with another model file, so it cannot be continued.")
    else:
        folder = RESULTS_DIR / (("smoke_" if options.smoke else "") + em.timestamp())
        summary = {"schema": SCHEMA, "created_at": datetime.now().astimezone().isoformat(timespec="seconds"),
                   "conditions": conditions(settings, cases), "selected_models": options.models, "models": []}
    summary.update({
        "settings": settings, "resource_limits": limits, "hardware": mr.describe_hardware(),
        "inference_options": {**em.OPTIONS, "num_gpu": 0, "num_thread": settings["threads"]},
        "backend": {"name": "Ollama (llama.cpp-based), private server without GPU access", "environment": {**NO_GPU, **SAVE_RAM}},
        "measurement_method": mr.METHOD,
    })
    print_plan(models, cases, settings, limits, summary)
    if options.dry_run:
        print("Dry run: nothing was loaded or saved.")
        return 0
    return 130 if run_session(models, cases, settings, limits, folder, summary) else \
        int(any(record["status"] == "failed" for record in summary["models"]))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except em.SetupError as problem:
        print(f"\nThe benchmark could not run.\n{problem}", file=sys.stderr)
        sys.exit(2)
    except KeyboardInterrupt:
        print("\nStopped.", file=sys.stderr)
        sys.exit(130)
