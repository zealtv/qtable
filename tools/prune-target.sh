#!/bin/sh
# Prune stale build output from this repository's own target/ directories, and nothing else.
#
# Usage: tools/prune-target.sh [--days N] [--release] [--all-worktrees] [--dry-run]
#
#   --days N          what counts as stale: not touched for N days (default 7)
#   --release         also remove target/release when it is stale (./qtable.sh fast runs from it)
#   --all-worktrees   do the same for the other worktrees of this repository, as git lists them
#   --dry-run         say what would go, and remove nothing
#
# It removes, from a target/ that cargo made:
#   - incremental-compilation caches (target/<profile>/incremental/<crate>-<hash>) stale for N days;
#   - whole build profiles other than debug and release (a custom [profile.x], such as a
#     measurement build) stale for N days.
# Everything it removes, cargo rebuilds on demand. It never follows a symlink, never leaves the
# target/ directory it was pointed at, and never touches source, git, or any path outside the
# worktrees `git worktree list` names for this repository.
set -eu

days=7
release=0
all=0
dry=0
while [ $# -gt 0 ]; do
    case $1 in
        --days)
            [ $# -ge 2 ] || { echo "prune-target: --days needs a number" >&2; exit 2; }
            days=$2
            shift
            ;;
        --release) release=1 ;;
        --all-worktrees) all=1 ;;
        --dry-run) dry=1 ;;
        -h | --help)
            sed -n '2,/^set -eu/p' "$0" | sed -e '/^set -eu/d' -e 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "prune-target: unknown argument '$1' (try --help)" >&2
            exit 2
            ;;
    esac
    shift
done
case $days in '' | *[!0-9]*) echo "prune-target: --days wants a whole number" >&2; exit 2 ;; esac

here=$(cd "$(dirname "$0")/.." && pwd -P)

# remove <target> <path>: delete <path> (inside <target>) and count what it held.
remove() {
    case $2 in
        "$1"/*) ;;
        *) echo "prune-target: refusing '$2', outside '$1'" >&2; return 1 ;;
    esac
    [ -L "$2" ] && return 0
    kb=$(du -sk "$2" 2>/dev/null | awk '{ print $1 }')
    kb=${kb:-0}
    if [ "$dry" -eq 1 ]; then
        printf '  would remove %7.1f MB  %s\n' "$(awk -v k="$kb" 'BEGIN { print k / 1024 }')" "${2#"$1"/}"
    else
        rm -rf -- "$2"
        printf '  removed       %7.1f MB  %s\n' "$(awk -v k="$kb" 'BEGIN { print k / 1024 }')" "${2#"$1"/}"
    fi
}

prune_one() {
    root=$1
    target=$root/target
    if [ -L "$target" ] || [ ! -d "$target" ]; then
        echo "prune-target: $root: no target/ directory of its own, skipped"
        return 0
    fi
    # Only a directory cargo made: it writes CACHEDIR.TAG (or .rustc_info.json) at the top.
    if [ ! -f "$target/CACHEDIR.TAG" ] && [ ! -f "$target/.rustc_info.json" ]; then
        echo "prune-target: $target doesn't look like a cargo target/ directory, skipped"
        return 0
    fi
    echo "prune-target: $target (stale = untouched for $days days)"
    # Incremental caches inside any profile directory, one level of triple included.
    for profile in "$target"/*/ "$target"/*/*/; do
        profile=${profile%/}
        [ -d "$profile/incremental" ] && [ ! -L "$profile/incremental" ] || continue
        find "$profile/incremental" -mindepth 1 -maxdepth 1 -type d -mtime "+$days" -print |
            while IFS= read -r stale; do remove "$target" "$stale"; done
    done
    # Custom profile directories (a cargo profile directory holds .fingerprint and deps).
    for profile in "$target"/*/; do
        profile=${profile%/}
        name=${profile##*/}
        [ -L "$profile" ] && continue
        [ -d "$profile/.fingerprint" ] && [ -d "$profile/deps" ] || continue
        case $name in
            debug) continue ;;
            release) [ "$release" -eq 1 ] || continue ;;
        esac
        if [ -z "$(find "$profile" -maxdepth 1 -mtime "-$days" -print -quit)" ] &&
            [ -z "$(find "$profile/deps" -maxdepth 1 -mtime "-$days" -print -quit)" ]; then
            remove "$target" "$profile"
        fi
    done
}

if [ "$all" -eq 1 ]; then
    roots=$(git -C "$here" worktree list --porcelain | sed -n 's/^worktree //p')
else
    roots=$here
fi
printf '%s\n' "$roots" | while IFS= read -r root; do
    [ -n "$root" ] && prune_one "$root"
done
