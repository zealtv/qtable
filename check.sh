#!/bin/sh
# The checks a change passes. Two levels:
#
#   ./check.sh          the everyday check, for a worker branch or a contributor: formatting, clippy and
#                       the whole test suite in the development configuration (the engine's and the GUI's
#                       dev-hooks on, which is how the tests build), and the doctests. It is a sound check
#                       of the code and its tests. It does not build the release configuration.
#   ./check.sh --gate   all of that, plus what only a release build shows: clippy with no dev-hooks
#                       anywhere, the CLI built as it ships and played for a second, and the release
#                       plan_cost test. Run it once on the code about to land on main, and for a release.
#
# Quicker, and optional: with cargo-nextest installed the tests run through it (.config/nextest.toml
# holds the timing group: the load-sensitive tests, one at a time, once the machine is quiet, one retry
# each; CHECK_NEXTEST=0 skips it); without it they run with `cargo test`. With sccache installed, compiled dependencies are cached
# across worktrees. The output is one line per step; a failing step shows its output.
# tools/check-env.sh has the environment variables (CHECK_VERBOSE=1 streams everything).
set -eu

cd "$(dirname "$0")"

level=work
case "${1:-}" in
    '') ;;
    --gate) level=gate ;;
    -h | --help)
        sed -n '2,/^set -eu/p' "$0" | sed -e '/^set -eu/d' -e 's/^# \{0,1\}//'
        exit 0
        ;;
    *)
        echo "usage: ./check.sh [--gate]   (./check.sh --help says what each level covers)" >&2
        exit 2
        ;;
esac
if [ $# -gt 1 ]; then
    echo "usage: ./check.sh [--gate]" >&2
    exit 2
fi

. tools/check-env.sh

# What the dev-hooks tests build with: the tests (which turn on the engine's dev-hooks feature) and the
# GUI with its capture hooks, so the hooked code is linted and tested.
features=qtable-gui/dev-hooks

CHECK_LOG=$(mktemp -d "${TMPDIR:-/tmp}/qtable-check.XXXXXX")
CHECK_KEEP_LOG=0
CHECK_LAST_LOG=/dev/null
trap 'if [ "$CHECK_KEEP_LOG" = 1 ]; then echo "check: logs kept in $CHECK_LOG" >&2; else rm -rf "${CHECK_LOG:?}"; fi' EXIT

# The shipped CLI as a user runs it: no dev-hooks, play a project for a second. The tests above always
# link the engine with dev-hooks (their dev-dependencies turn it on), so this is the only step that
# plays through the engine without it.
shipped_cli_run() {
    cargo build --release -p qtable-cli || return 1
    if cargo tree -p qtable-cli -e normal,features -i qtable-engine | grep -Eq 'dev-hooks|test-kinds'; then
        echo "check: the shipped CLI's engine has dev-hooks or test-kinds on" >&2
        return 1
    fi
    # A non-zero exit (a project that won't load, a command that fails) fails the check.
    shipped_out=$( (printf 'quantisation none\nstart-transport\nlaunch 1 1\n'; sleep 1; printf 'status\nstop-all\nstop-transport\n') |
        target/release/qtable play examples/generic-receiver.qtable) || return 1
    printf '%s\n' "$shipped_out"
    for expected in 'Transport: playing' 'Music: Pulse (slot 1'; do
        if ! printf '%s\n' "$shipped_out" | grep -qF "$expected"; then
            echo "check: shipped CLI run printed no '$expected'" >&2
            return 1
        fi
    done
}

check_disk_preflight || exit 1
check_sccache
if [ "$level" = gate ]; then
    check_say "level: gate (everyday checks, then the release configuration)"
else
    check_say "level: everyday (./check.sh --gate adds the release configuration)"
fi

check_step "fmt" cargo fmt --check
check_step "clippy (dev-hooks)" cargo clippy --workspace --all-targets --features "$features" -- -D warnings

# nextest is used when it is installed and reads .config/nextest.toml (an old nextest that doesn't know
# its keys falls back to cargo test, rather than failing the check).
if [ "${CHECK_NEXTEST:-}" != 0 ] && cargo nextest show-config test-groups >/dev/null 2>&1; then
    # Everything but the timing group, fully parallel; then, on a quiet machine, the timing group alone.
    check_step "tests (nextest, parallel)" cargo nextest run --workspace --features "$features" \
        --profile parallel --no-tests=pass --no-fail-fast
    check_load_gate "the timing tests"
    check_step "tests (nextest, timing group)" cargo nextest run --workspace --features "$features" \
        --profile timing --no-tests=pass --no-fail-fast
    # A retry that passed is not a clean pass: say so, and name the tests.
    if grep -q 'FLAKY' "$CHECK_LAST_LOG" 2>/dev/null; then
        check_warn "these timing tests passed only on their retry (load or a real timing problem?):"
        grep 'FLAKY' "$CHECK_LAST_LOG" | sort -u >&2
    fi
    # nextest skips doctests (ValueEdit has a compile_fail one).
    check_step "doctests" cargo test --workspace --doc --features "$features"
else
    check_say "nextest not in use (not installed, too old for .config/nextest.toml, or CHECK_NEXTEST=0): running the tests with cargo test (cargo install cargo-nextest to speed them up)"
    check_load_gate "the tests"
    check_step "tests (cargo test)" cargo test --workspace --features "$features"
fi

if [ "$level" = gate ]; then
    # The release configuration: no dev-hooks anywhere, so what ships stays warning-free.
    check_step "clippy (release configuration)" cargo clippy --workspace -- -D warnings
    check_step "shipped CLI run" shipped_cli_run
    check_step "plan_cost (release)" cargo test --release -p qtable-engine --lib plan_cost -- --nocapture --test-threads=1
fi

check_say "all steps passed ($level)"
