#!/bin/bash
# Measures a model on this Mac with the pipeline of the application: memory, pressure, swap, time and
# decisions. First alone, then while other programs hold so much that macOS reports a shortage.
#
#   macos-model.sh <folder with llama-server> <model.gguf> <pipeline> <folder for results> [cases]
#
# The results of a virtual Mac say little about a real one: its GPU cannot calculate with most weights.
set -u
runtime=$1/llama-server model=$2 pipeline=$3 results=$4 limit=${5:-30}
cases=$(cd "$(dirname "$0")/../../evaluations" && pwd)/production_test_cases.json
mkdir -p "$results"

state() {
  echo "$(date +%T) pressure $(sysctl -n kern.memorystatus_vm_pressure_level), swap $(sysctl -n vm.swapusage | grep -o 'used = [^ ]*')," \
    "$(vm_stat | awk '/page size/ {p=$8} /Pages free/ {f=$3} /File-backed/ {b=$3} /purgeable/ {u=$3} /Pages inactive/ {i=$3} /occupied by/ {c=$5}
      END {m=p/1048576; printf "free %d, files %d, purgeable %d, inactive %d, compressed %d MB", f*m, b*m, u*m, i*m, c*m}')"
}

measure() { # name, backend, reserve
  echo "--- $1: $2, reserve $3 MB"
  state
  (while sleep 1; do
    process=$(pgrep -x llama-server) || continue
    echo "$(state) $(footprint -p "$process" 2>/dev/null | grep -m1 -o 'Footprint: [0-9]* .B')"
  done) > "$results/$1.txt" & sampler=$!
  "$pipeline" --runtime "$runtime" --model "$model" --backend "$2" --reserve "$3" --limit "$limit" \
    --output "$results/$1.json" "$cases" 2>&1 | grep -vE "RUST_BACKTRACE|^ (left|right)" || true
  kill $sampler; wait $sampler 2>/dev/null
  echo "Most memory: $(grep -o 'Footprint: .*' "$results/$1.txt" | sort -k2 -n | tail -n 1)"
  echo "Seconds with pressure 1, 2 and 4: $(for level in 1 2 4; do grep -c "pressure $level" "$results/$1.txt"; done | xargs)"
  state
  sleep 15 # What the model used becomes free.
}

system_profiler SPHardwareDataType | grep -E "Model|Chip|Cores|Memory"
shasum -a 256 "$model"
measure gpu auto 768
measure cpu cpu 768

# Half of it cannot be compressed. It stops growing as soon as macOS reports a shortage.
python3 -c '
import os, subprocess, time
level = lambda: int(subprocess.check_output(["sysctl", "-n", "kern.memorystatus_vm_pressure_level"]))
kept, calm = [], 0
while calm < 5 and len(kept) < 12000:
    if level() == 1:
        calm = 0
        kept += [os.urandom(1 << 19) + b"text" * (1 << 17) for _ in range(64)]
    else:
        calm += 1
        time.sleep(1)
print("held", len(kept), "MB", flush=True)
time.sleep(3000)' > "$results/held.txt" & holder=$!
for _ in $(seq 120); do grep -q held "$results/held.txt" && break; sleep 1; done
cat "$results/held.txt"
measure short-768 auto 768
measure short-256 auto 256
kill $holder
