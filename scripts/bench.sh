#!/usr/bin/env bash
# Benchmark plain cargo against cargo velocity (dev and full-cache modes).
#
# Usage: scripts/bench.sh <workspace-dir> <probe-file> [runs]
#
#   workspace-dir  a Cargo workspace to build
#   probe-file     a .rs file in the workspace; each edit run appends a documented
#                  function to it and restores it afterwards
#   runs           repetitions (default 3). Reports the median of each measurement.
#
# Runs are strictly sequential. Parallel builds compete for CPU, memory, and
# disk, which distorts timings. Each variant has its own target directory and
# sccache directory, and the order of variants rotates every run.
#
# Every build's exit code is checked. A failed build aborts the benchmark
# instead of producing a timing.
set -euo pipefail

WS=${1:?workspace dir}
PROBE=${2:?probe file, relative to the workspace}
RUNS=${3:-3}
TOOLS=$(cd "$(dirname "$0")/.." && pwd)

command -v cargo-velocity >/dev/null || { echo "cargo-velocity not on PATH" >&2; exit 1; }
command -v sccache >/dev/null || { echo "sccache not on PATH" >&2; exit 1; }
cd "$WS"
[ -f "$PROBE" ] || { echo "probe file $PROBE not found" >&2; exit 1; }
cp "$PROBE" "$PROBE.bench-orig"
trap 'mv -f "$PROBE.bench-orig" "$PROBE"' EXIT

WORK=$(mktemp -d)
RESULTS="$WORK/results.tsv"
: > "$RESULTS"

now() { python3 -c 'import time; print(time.time())'; }

# time_build <label> <command...>: runs the command, records seconds and exit code.
time_build() {
    local label=$1; shift
    local start end rc
    start=$(now)
    set +e
    "$@" >"$WORK/last.log" 2>&1
    rc=$?
    set -e
    end=$(now)
    if [ "$rc" -ne 0 ]; then
        echo "build failed: $label (exit $rc)" >&2
        tail -20 "$WORK/last.log" >&2
        exit 1
    fi
    python3 -c "print(f'$label\t{$end - $start:.3f}')" >> "$RESULTS"
}

# Each variant: a name, the command prefix, and a fresh cache directory per cold run.
plain() { env -u RUSTC_WRAPPER CARGO_TARGET_DIR="$WORK/target-plain" cargo build -q; }
dev()   { CARGO_TARGET_DIR="$WORK/target-dev" SCCACHE_DIR="$WORK/sc-dev-$1" cargo-velocity build -q; }
full()  { CARGO_TARGET_DIR="$WORK/target-full" SCCACHE_DIR="$WORK/sc-full-$1" cargo-velocity build -q --velocity-full-cache; }

probe_edit() { # append a documented function, build, restore
    local label=$1; shift
    printf '\n/// benchmark probe\npub fn __bench_probe_%s() -> u32 { 1 }\n' "$RANDOM" >> "$PROBE"
    time_build "$label" "$@" || true
    cp "$PROBE.bench-orig" "$PROBE"
}

for run in $(seq 1 "$RUNS"); do
    echo "run $run/$RUNS" >&2
    # Rotate the order of the three clean-build variants each run.
    case $((run % 3)) in
        1) order="plain dev full" ;;
        2) order="dev full plain" ;;
        0) order="full plain dev" ;;
    esac
    for v in $order; do
        rm -rf "$WORK/target-$v"
        case $v in
            plain) time_build "clean_plain" plain ;;
            dev)   time_build "clean_dev_cold" dev "cold$run"
                   rm -rf "$WORK/target-dev"
                   time_build "clean_dev_warm" dev "cold$run" ;;
            full)  time_build "clean_full_cold" full "cold$run"
                   rm -rf "$WORK/target-full"
                   time_build "clean_full_warm" full "cold$run" ;;
        esac
    done

    # Edit timings: warm each target first, then time one edit per variant.
    plain >/dev/null 2>&1 || true
    dev "cold$run" >/dev/null 2>&1 || true
    full "cold$run" >/dev/null 2>&1 || true
    probe_edit "edit_plain" env -u RUSTC_WRAPPER CARGO_TARGET_DIR="$WORK/target-plain" cargo build -q
    probe_edit "edit_dev" env CARGO_TARGET_DIR="$WORK/target-dev" SCCACHE_DIR="$WORK/sc-dev-cold$run" cargo-velocity build -q
    probe_edit "edit_full" env CARGO_TARGET_DIR="$WORK/target-full" SCCACHE_DIR="$WORK/sc-full-cold$run" cargo-velocity build -q --velocity-full-cache
done

echo
echo "Median of $RUNS run(s), seconds (all builds exited 0):"
python3 - "$RESULTS" <<'PY'
import sys, statistics, collections
data = collections.defaultdict(list)
for line in open(sys.argv[1]):
    label, secs = line.rstrip("\n").split("\t")
    data[label].append(float(secs))
order = ["clean_plain", "clean_dev_cold", "clean_dev_warm",
         "clean_full_cold", "clean_full_warm",
         "edit_plain", "edit_dev", "edit_full"]
print(f"{'measurement':<20} {'median':>8} {'min':>8} {'max':>8} {'n':>3}")
for k in order:
    v = data.get(k, [])
    if v:
        print(f"{k:<20} {statistics.median(v):8.2f} {min(v):8.2f} {max(v):8.2f} {len(v):3d}")
PY
echo "raw results: $RESULTS"
