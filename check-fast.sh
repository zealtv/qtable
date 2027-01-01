#!/bin/sh
# Focused check for scheduler timing work: command/frame interaction, the cluster rule, output
# stages, turns and ordering, plus the real-time worker tests for them. For iteration only;
# ./check.sh is the everyday check (run once on the final code state before tying a code change), and
# ./check.sh --gate adds the release configuration. Like them it stops on a nearly full disk, uses sccache
# when installed, and waits for a quiet machine before the timing tests (tools/check-env.sh). It runs the
# tests with `cargo test`, whether or not nextest is installed.
set -eu

cd "$(dirname "$0")"
. tools/check-env.sh
# Development checkout only: every top-level entry must be classified for release.
if [ -x .release/test-manifest.sh ]; then .release/test-manifest.sh; fi
check_disk_preflight || exit 1
check_sccache
cargo fmt --check
check_load_gate "the timing tests"
cargo test -p qtable-engine --lib -- \
    scheduler::automation \
    scheduler::values \
    scheduler::moved_frames \
    scheduler::kept_sync \
    scheduler::plan_cost_tests::dense_envelope_frame_wake_plan_cost \
    scheduler::cluster \
    scheduler::held_frame \
    scheduler::commands \
    scheduler::command_queue \
    scheduler::jumps \
    scheduler::late \
    scheduler::output_stage \
    scheduler::stage \
    scheduler::same_sends \
    scheduler::turns \
    scheduler::backlog_turn \
    scheduler::oneshots \
    scheduler::wait \
    scheduler::stopping \
    scheduler::transport \
    scheduler::valve_tests \
    scheduler::streams \
    scheduler::stream_sim_tests \
    scheduler::generators \
    engine::generator_tests \
    sent:: \
    meter::
cargo test -p qtable-engine \
    --test cluster_frames \
    --test envelope_playback \
    --test modulated_values \
    --test grid_lead \
    --test held_frame_commands \
    --test fire_event \
    --test sent_tap \
    --test meter_feed \
    --test source_ref \
    --test monitor_device \
    --test monitor_upstream \
    --test cross_output_turns \
    --test bundle_flush \
    --test launch_quantisation \
    --test receive_time_admission \
    --test launch_from_stopped \
    --test transport_stop \
    --test message_playback \
    --test message_blocks \
    --test scheduler_marks \
    --test parameter_updates \
    --test scene_tempo_playback \
    --test timing
