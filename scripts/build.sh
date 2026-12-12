#!/usr/bin/env bash
# Build inside a bounded systemd scope.
#
# A Rust build on a desktop that is also running a game can take the machine down: rustc and the
# linker ask for gigabytes in a burst, the kernel answers by reclaiming and compressing other
# people's pages, and the desktop stops answering input before any OOM killer fires (input lag
# 63 ms -> 664 ms in fifteen seconds, then no logs at all). The kernel has no reason to kill
# anything while allocation still succeeds, so the safety net never triggers.
#
# This wrapper gives the build a budget and lets it die instead of the session:
#
#   MemoryMax=8G                     the build cannot grow past 8 GiB
#   MemorySwapMax=1G                 nor spill more than 1 GiB into zram
#   OOMPolicy=continue               one killed process does not take the whole scope with it
#   CPUQuota=150%                    at most 1.5 cores; the rest of the machine stays available
#   ManagedOOMMemoryPressure=kill    systemd-oomd kills this scope when system pressure spikes
#
# Every limit is a flag on a transient scope: nothing is written to the system, and running a
# build without the script is exactly what it was before.
#
# Usage:
#   scripts/build.sh <cargo args...>          e.g. scripts/build.sh build -p cella-ui-egui --example snapshot
#   scripts/build.sh --jobs 1 build ...       pass cargo's own job count (default: 1)
#
# The gate refuses to start when the machine is already loaded, unless FORCE=1:
#   available memory < MIN_AVAIL_MB (default 12000) or a known game process is running.
set -euo pipefail

MIN_AVAIL_MB=${MIN_AVAIL_MB:-12000}
FORCE=${FORCE:-0}
JOBS=${JOBS:-1}
MEMORY_MAX=${MEMORY_MAX:-8G}
MEMORY_SWAP_MAX=${MEMORY_SWAP_MAX:-1G}
CPU_QUOTA=${CPU_QUOTA:-150%}

while [ $# -gt 0 ]; do
    case "$1" in
        --jobs) JOBS=$2; shift 2 ;;
        --force) FORCE=1; shift ;;
        -h|--help) sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) break ;;
    esac
done

if [ $# -eq 0 ]; then
    echo "build.sh: nothing to run (pass cargo arguments, e.g. build -p cella-ui-egui)" >&2
    exit 2
fi

avail_mb=$(awk '/MemAvailable/ {print int($2 / 1024)}' /proc/meminfo)
games=$(pgrep -fc 'NarakaBladepoint|LauncherGame|wine-preloader' 2>/dev/null || true)
games=${games:-0}
pressure=$(awk '/^some/ {for (i = 1; i <= NF; i++) if ($i ~ /^avg10=/) {sub("avg10=", "", $i); print $i}}' /proc/pressure/memory)

# Status goes to stderr: a command like `cargo metadata` has stdout for its own output.
printf 'build: available %s MiB, memory pressure avg10 %s%%, game processes %s\n' "$avail_mb" "$pressure" "$games" >&2
printf 'build: budget memory %s (swap %s), cpu %s, jobs %s\n' "$MEMORY_MAX" "$MEMORY_SWAP_MAX" "$CPU_QUOTA" "$JOBS" >&2

if [ "$FORCE" != "1" ]; then
    if [ "$avail_mb" -lt "$MIN_AVAIL_MB" ]; then
        echo "build: refusing to start, ${avail_mb} MiB available is under ${MIN_AVAIL_MB} MiB (FORCE=1 overrides)" >&2
        exit 3
    fi
    if [ "$games" -gt 0 ]; then
        echo "build: refusing to start, a game is running (FORCE=1 overrides)" >&2
        exit 3
    fi
fi

# The job count goes through the environment: `cargo metadata` and friends have no `--jobs`.
export CARGO_BUILD_JOBS=$JOBS

if ! command -v systemd-run >/dev/null 2>&1 || [ "${BUILD_NO_SCOPE:-0}" = "1" ]; then
    echo "build: no systemd scope available, running unbounded: this is what the scope exists to prevent" >&2
    exec nice -n 19 cargo "$@"
fi

exec systemd-run --user --scope --quiet \
    -p "MemoryMax=$MEMORY_MAX" \
    -p "MemorySwapMax=$MEMORY_SWAP_MAX" \
    -p "OOMPolicy=continue" \
    -p "CPUQuota=$CPU_QUOTA" \
    -p "ManagedOOMMemoryPressure=kill" \
    -- nice -n 19 cargo "$@"
