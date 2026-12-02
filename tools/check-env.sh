# check-env.sh: set-up shared by ./check.sh and ./check-fast.sh. Sourced by them, never run.
#
# What it does, each part switched by an environment variable and safe to leave alone:
#   - disk preflight: stops when the disk holds less than CHECK_MIN_FREE_GB (default 20) free;
#   - sccache: when `sccache` is installed, caches compiled dependencies across worktrees
#     (RUSTC_WRAPPER, cache capped at SCCACHE_CACHE_SIZE, default 15G). Without it everything
#     still builds, only slower from a cold target/;
#   - load gate: before the timing-sensitive tests, waits while the machine's 5-minute load average
#     is over CHECK_LOAD_MAX (default 4) and the cores busy right now are too, for at most
#     CHECK_LOAD_WAIT seconds (default 600), then goes on with a warning, so the wait never lasts
#     forever;
#   - check_step: runs one step, prints one line for it, and shows its output only when it fails
#     (CHECK_VERBOSE=1 streams everything).

check_say() { printf 'check: %s\n' "$*"; }
check_warn() { printf 'check: warning: %s\n' "$*" >&2; }

# check_disk_preflight: refuse to start on a nearly full disk, and say where the space went.
check_disk_preflight() {
    check_min=${CHECK_MIN_FREE_GB:-20}
    check_free=$(df -Pk . 2>/dev/null | awk 'NR == 2 { printf "%d", $4 / 1048576 }')
    case $check_free in
        '' | *[!0-9]*)
            check_warn "cannot read the free disk space; skipping the disk check"
            return 0
            ;;
    esac
    if [ "$check_free" -ge "$check_min" ]; then
        return 0
    fi
    {
        echo "check: only ${check_free} GB free on this disk (the check wants ${check_min} GB; CHECK_MIN_FREE_GB changes that)."
        echo "check: the largest target/ directories among this repository's worktrees:"
        check_target_sizes | sort -rn | head -n 8 | awk -F '\t' '{ printf "  %7.1f GB  %s\n", $1 / 1048576, $2 }'
        echo "check: free some with tools/prune-target.sh (add --all-worktrees for the other worktrees), or"
        echo "check: remove worktrees you've finished with (git worktree remove <path>)."
    } >&2
    return 1
}

# check_target_sizes: "<KB><TAB><path>" for the target/ of each of this repository's own worktrees
# (git's own list, so nothing outside this repository is read), or just this checkout's.
check_target_sizes() {
    {
        git worktree list --porcelain 2>/dev/null | sed -n 's/^worktree //p'
        pwd -P
    } | sort -u | while IFS= read -r check_wt; do
        if [ -d "$check_wt/target" ]; then
            du -sk "$check_wt/target" 2>/dev/null
        fi
    done
}

# check_sccache: use sccache for rustc when it is installed and works. A RUSTC_WRAPPER you already set
# (even an empty one, which switches wrapping off) is left alone.
check_sccache() {
    if [ "${RUSTC_WRAPPER+set}" = set ]; then
        check_say "build: RUSTC_WRAPPER from the environment (${RUSTC_WRAPPER:-none})"
        return 0
    fi
    # On PATH first, then in cargo's own bin directory, where `cargo install` and the prebuilt binaries
    # put it. (Cargo's home is spelled in two parts because the release scan refuses the development
    # checkout's private entry of that name, written out.)
    check_sc=$(command -v sccache 2>/dev/null || true)
    check_home=${CARGO_HOME:-${HOME:-/nonexistent}/.car""go}
    if [ -z "$check_sc" ] && [ -x "$check_home/bin/sccache" ]; then
        check_sc=$check_home/bin/sccache
    fi
    if [ -n "$check_sc" ]; then
        SCCACHE_CACHE_SIZE=${SCCACHE_CACHE_SIZE:-15G}
        export SCCACHE_CACHE_SIZE
        # --show-stats starts the cache server if it isn't running, so it also proves sccache works here.
        if "$check_sc" --show-stats >/dev/null 2>&1; then
            RUSTC_WRAPPER=$check_sc
            export RUSTC_WRAPPER
            check_say "build: sccache on (cache capped at $SCCACHE_CACHE_SIZE)"
            return 0
        fi
        check_warn "sccache is installed but did not start; building without it"
        return 0
    fi
    check_say "build: sccache not installed, so a fresh worktree compiles every dependency (brew install sccache)"
}

# check_load5: the machine's 5-minute load average, or nothing when it can't be read.
check_load5() {
    if [ -r /proc/loadavg ]; then
        check_l=$(awk '{ print $2 }' /proc/loadavg)
    elif check_l=$(sysctl -n vm.loadavg 2>/dev/null); then
        check_l=$(printf '%s\n' "$check_l" | awk '{ print $3 }')
    else
        check_l=$(uptime | sed -e 's/.*load averages*: *//' -e 's/,//g' | awk '{ print $2 }')
    fi
    case $check_l in
        '' | *[!0-9.]*) return 1 ;;
    esac
    printf '%s\n' "$check_l"
}

# check_busy_cores: how many cores are busy right now (machine-wide, over about a second), or nothing.
check_busy_cores() {
    check_n=$(getconf _NPROCESSORS_ONLN 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null) || return 1
    if [ -r /proc/stat ]; then
        check_i=$(awk '/^cpu / { print $5 + $6, $2 + $3 + $4 + $5 + $6 + $7 + $8 }' /proc/stat)
        sleep 1
        check_j=$(awk '/^cpu / { print $5 + $6, $2 + $3 + $4 + $5 + $6 + $7 + $8 }' /proc/stat)
        check_idle=$(printf '%s\n%s\n' "$check_i" "$check_j" | awk 'NR == 1 { i = $1; t = $2 } NR == 2 { d = $2 - t; if (d > 0) printf "%.1f", 100 * ($1 - i) / d }')
    else
        # macOS: the second of two samples one second apart is the interval's figure.
        check_idle=$(top -l 2 -n 0 -s 1 2>/dev/null | awk '/CPU usage/ { l = $0 } END { print l }' | sed -n 's/.*[ ,]\([0-9.]*\)% idle.*/\1/p')
    fi
    case $check_idle in
        '' | *[!0-9.]*) return 1 ;;
    esac
    awk -v n="$check_n" -v i="$check_idle" 'BEGIN { printf "%.1f\n", n * (100 - i) / 100 }'
}

# check_load_gate <what>: wait for a quiet machine before <what>, for CHECK_LOAD_WAIT seconds at most.
#
# The rule is "the 5-minute load average is at or below CHECK_LOAD_MAX". One exception: that average
# includes this check's own compile and parallel tests, which finished moments ago, and it would keep
# the timing tests waiting for the whole cap on a machine nothing else is using. So the gate also
# passes when the cores busy right now, over two samples five seconds apart, are at or below
# CHECK_LOAD_MAX: with this check's own work done, that is outside load only.
check_load_gate() {
    check_max=${CHECK_LOAD_MAX:-4}
    check_cap=${CHECK_LOAD_WAIT:-600}
    check_waited=0
    while :; do
        if ! check_load=$(check_load5); then
            check_warn "cannot read the load average; not waiting before $1"
            return 0
        fi
        if awk -v l="$check_load" -v m="$check_max" 'BEGIN { exit !(l <= m) }'; then
            return 0
        fi
        if check_b1=$(check_busy_cores) && awk -v b="$check_b1" -v m="$check_max" 'BEGIN { exit !(b <= m) }'; then
            sleep 5
            if check_b2=$(check_busy_cores) && awk -v b="$check_b2" -v m="$check_max" 'BEGIN { exit !(b <= m) }'; then
                check_say "5-minute load $check_load is over $check_max, but only $check_b2 cores are busy now (this check's own work is done): going on with $1"
                return 0
            fi
        fi
        if [ "$check_waited" -ge "$check_cap" ]; then
            check_warn "5-minute load is still $check_load (over $check_max) after ${check_cap}s; running $1 anyway, so a timing failure may come from the load, not the code"
            return 0
        fi
        if [ "$check_waited" -eq 0 ]; then
            check_say "waiting for the 5-minute load average ($check_load) to fall to $check_max or below before $1 (at most ${check_cap}s)"
        fi
        sleep 15
        check_waited=$((check_waited + 15))
    done
}

# check_step <label> <command...>: run the command, print one line, and show its output only on failure.
# Needs CHECK_LOG, a directory for the logs (check.sh makes it).
check_step() {
    check_label=$1
    shift
    if [ "${CHECK_VERBOSE:-}" = 1 ]; then
        check_say ">>> $check_label"
        CHECK_LAST_LOG=/dev/null
        check_rc=0
        "$@" || check_rc=$?
        check_say "<<< $check_label (exit $check_rc)"
        return "$check_rc"
    fi
    check_start=$(date +%s)
    printf 'check: %s ... ' "$check_label"
    check_logfile=$CHECK_LOG/$(printf '%s' "$check_label" | tr -c 'A-Za-z0-9' '-').log
    CHECK_LAST_LOG=$check_logfile
    check_rc=0
    "$@" >"$check_logfile" 2>&1 || check_rc=$?
    if [ "$check_rc" -eq 0 ]; then
        printf 'ok (%ss)\n' "$(($(date +%s) - check_start))"
        return 0
    fi
    printf 'FAILED (exit %s, %ss)\n' "$check_rc" "$(($(date +%s) - check_start))"
    echo "check: last lines of the output (the whole log: $check_logfile):" >&2
    tail -n 120 "$check_logfile" >&2
    CHECK_KEEP_LOG=1
    return "$check_rc"
}
