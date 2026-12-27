# Keeps the builder's home folder out of the released programs. Sourced by tools/package-macos.sh and
# tools/release.sh.
#
# rustc writes the full path of a source file into the panic messages compiled from it, and cargo keeps the
# crates it downloads in the home folder, so a program carries the builder's account name: v4.8.0's qtable-gui
# did 767 times. Nothing here prints the folder it looks for.

# remap_home_paths: has the cargo builds after it write /builder in place of the home folder. Only the release
# scripts do this: another set of flags is another build of every dependency. Cargo's own setting for it, a
# profile's trim-paths, was still unstable in cargo 1.97 (2026-12-27).
remap_home_paths() {
    [ -n "${HOME:-}" ] && [ -d "$HOME" ] || return 1
    remap_separator=$(printf '\037')
    remap_flags=${CARGO_ENCODED_RUSTFLAGS:-}
    if [ -z "$remap_flags" ]; then
        # Cargo reads one of the two variables, so flags given in the plain one move over.
        set -f
        for remap_flag in ${RUSTFLAGS:-}; do
            remap_flags=${remap_flags:+$remap_flags$remap_separator}$remap_flag
        done
        set +f
    fi
    # As it is named, and as it resolves where it is a link.
    for remap_home in "${HOME%/}" "$(cd "$HOME" && pwd -P)"; do
        remap_flags=${remap_flags:+$remap_flags$remap_separator}--remap-path-prefix=$remap_home=/builder
    done
    CARGO_ENCODED_RUSTFLAGS=$remap_flags
    export CARGO_ENCODED_RUSTFLAGS
}

# holds_home_path <program>: whether it still holds a path in the home folder. One that can't be read, or
# with no home folder to look for, counts as holding one.
holds_home_path() {
    [ -n "${HOME:-}" ] && [ -d "$HOME" ] || return 0
    for held_home in "${HOME%/}" "$(cd "$HOME" && pwd -P)"; do
        held_status=0
        LC_ALL=C grep -aqF -e "$held_home/" "$1" 2>/dev/null || held_status=$?
        [ "$held_status" = 1 ] || return 0
    done
    return 1
}
