#!/bin/bash
# Capture the qtable GUI window, unattended, with no clicks or key input (the machine stays in use meanwhile).
#   tools/gui-capture.sh <output.png> [--show-map-mode | --show-map-learn | --show-map-inspect-cc | --show-map-inspect-note | --show-map-inspect-encoder | --show-map-inspect-trigger | --show-map-inspect-none | --show-key-map | --show-key-learn | --show-key-inspect | --show-events-hits | --show-message-lanes | --show-lanes | --show-tab-events | --show-tab-envelopes | --show-tab-overview | --show-one-lane | --show-one-lane-unlinked | --show-one-lane-level | --show-segment-hover | --show-segment-hover-lanes | --show-no-lane | --show-device-chooser | --show-control-chooser | --show-menu-point | --show-menu-space | --show-menu-selection | --show-menu-envelope-enabled | --show-menu-envelope-disabled | --show-envelope | --show-points-gestures | --show-points-curvature | --show-points-discrete | --show-points-typed | --show-draw-switch | --show-draw-steps | --show-draw-hits | --show-multi-clip-selected | --show-multi-clip-moved | --show-multi-clip-block | --show-multi-clip-pasted | --select-first-clip | --select-first-scene | --select-first-track | --select-first-group | --select-first-output | --select-main | --show-typed-slot-open | --show-typed-slot-made | --show-typed-slot-refused | --show-launch | --show-hit-menu | --show-hit-copy | --show-menu | --show-menu-empty | --show-menu-track | --show-menu-group | --show-menu-output | --show-menu-main | --show-menu-argument | --show-route-dropdown | --show-track-paste | --show-group-paste | --show-output-paste | --show-menu-track-paste | --show-track-duplicate | --show-group-duplicate | --show-output-duplicate | --show-undo | --show-redo | --show-shortcut-settings | --show-shortcut-settings-typing | --show-shortcut-save-rejected | --show-shortcut-save-as] [project.qtable]
# Builds the debug GUI with the dev-hooks feature (release builds have none of the hooks), opens it (with the project if given), brings it to the front for ~5 s,
# captures just its window, then quits it. Run from anywhere; paths are relative to the repo root.
# --show-multi-clip-selected selects three clips of the first track (A, B on rows 1-2, C on row 4) with a click, a Shift-click and a
# Command-click; --show-multi-clip-moved then drops them two rows down, C replacing Y on row 6 and X on row 5 staying.
# --show-multi-clip-block makes the first four visible clip tracks 208, 24, 64 and 104 points wide, then clicks the first
# one's second scene and Shift-clicks the fourth one's sixth: a block across tracks, its empty slots included.
# --show-multi-clip-pasted selects the first two visible clip tracks' scenes 2 to 4, copies them and pastes them with
# their top-left on the third track's second-to-last scene: the block adds scenes, and its clips stay selected.
# --select-lone-member groups then selects the first track through ordinary startup messages.
# --show-single-track-group groups the first track through the ordinary message at startup.
# --show-hit-arguments selects the first clip and gives Detail View enough height for its hit row;
# with no project it opens crates/qtable-gui/tests/fixtures/hit-arguments.ron (seven arguments, a 900 pt window).
# --focus-path selects the first track and focuses its Path through a startup task.
# Path field captures (crates/qtable-gui/tests/fixtures/paths.ron): --select-absolute-lane shows the
# absolute event lane; --show-path-info selects the first track with its Path's addresses in the
# Info View; --show-lane-info selects the first clip with its selected hit's lane in the Info View.
# Status captures: --show-status-error rejects a path; --show-status-notice disables an output.
# Route captures: --show-route-dropdown uses the grouped fixture when no project is supplied;
# --show-route-no-output, --show-route-group, --show-route-fanout, --show-route-mixed show its faces.
# Paste captures (--show-track-paste, --show-group-paste, --show-output-paste) copy and paste the first
# top-level track, group or output of a fixture project at startup, with no input.
# --show-track-duplicate, --show-group-duplicate, --show-output-duplicate run ⌘D on the same selections.
# --show-undo renames the first track and presses ⌘Z; --show-redo then presses ⇧⌘Z (status bar names the step).
# --show-shortcut-<name> presses ⌘, (settings), ⌘, after typing a tempo (settings-typing), ⌘S after typing
# a tempo the engine refuses (save-rejected), or ⇧⌘S (save-as, which only opens the dialog). No plain ⌘S capture: it would overwrite the project through the ordinary key message.
# --show-menu-track-paste copies a track before opening its header menu; output-paste shows all outputs.
# --show-menu-argument opens the Argument menu (Re-Enable Automation, Copy Reference) of the first Target parameter's first
# argument, as a right-click on its control does (try crates/qtable-gui/tests/fixtures/target-values.ron).
# QTABLE_CAPTURE_DETAIL_VIEW=devices|clip|closed|both|both-header|clip-only|devices-only|empty-slot|blank-header|no-devices|device-selected|device-off sets up the status bar's
# clip and device thumbnails after the selection flag has run (e.g. --select-first-clip with devices, or
# --select-first-scene with devices; try examples/grid-demo.qtable). both stacks Clip View above Device View through the toggles;
# with QTABLE_CAPTURE_WINDOW=1280x640 Device View waits for room.
# QTABLE_CAPTURE_THEME=sentinel draws every theme colour as a loud one of its own: what still looks dark is drawn past the theme.
# QTABLE_CAPTURE_PLAY=1 starts real transport for an Every Frame fixture.
# QTABLE_CAPTURE_LAUNCH_SCENE=<n> plays and launches scene n (from 1), as its launch button would (the README screenshot:
# with --select-first-clip, which keeps that clip selected after the launch).
# QTABLE_CAPTURE_CONTENT=1 with QTABLE_CAPTURE_REGION=delete|paste|duplicate|sawtooth runs a region edit
# at startup; with --show-one-lane, sawtooth duplicates a 16th of the Opacity ramp three times.
# QTABLE_CAPTURE_LINE=header|message|point (with --select-first-clip, --show-tab-events or --show-tab-overview) selects the clip's first
# row by its header (message: its first message lane's), or its first envelope row with that envelope's second point, so the Message row reads out that lane's
# message; a selected hit is the startup selection (crates/qtable-gui/tests/fixtures/paths.ron shows two outputs).
# QTABLE_CAPTURE_MESSAGE_TEXT=<text>, with QTABLE_CAPTURE_LINE=message, types that into the Message field and presses Return
# (try 'surface.opacity += 0.2' or 'surface.nope = 1' on crates/qtable-gui/tests/fixtures/setters.ron).
# QTABLE_CAPTURE_ZOOM=<start>,<visible> zooms the shown clip's editor to that window in ticks, through the
# ordinary zoom action (try 960,1920 with --show-tab-events, --show-one-lane or --show-tab-overview).
# QTABLE_CAPTURE_OPEN_GROUPS=1 opens the shown clip's Triggers groups into their rows' lanes, as their triangles do
# (try crates/qtable-gui/tests/fixtures/triggers-lanes.ron with --show-lane-info).
# QTABLE_CAPTURE_GRID=<ticks> sets the clip editor's Grid to the one that many ticks long (480 is 1/8, 120 is 1/32, 1 is Off).
# QTABLE_CAPTURE_ZOOM_SELECT=<start>,<end> (with QTABLE_CAPTURE_ZOOM) selects that tick range on every lane.
# QTABLE_CAPTURE_SCROLL=<points> scrolls the Events/Overview lane list down that far (clamped to its end),
# to show the ruler header staying put (try 400 with --show-tab-overview and QTABLE_CAPTURE_WINDOW=1400x600).
# QTABLE_CAPTURE_CHAIN=drag-monitor[-drop] holds a Browser Monitor at the chain's right edge, then optionally drops it.
# QTABLE_CAPTURE_CHAIN=order-drag puts Particles before the shown track's Target and an open Monitor after both, then
# holds the Monitor over the gap before the Target; order-drop moves it there and shows its Info View text (try
# examples/grid-demo.qtable with --select-first-clip, QTABLE_CAPTURE_LAUNCH_SCENE=1 and QTABLE_CAPTURE_DETAIL_VIEW=both).
# QTABLE_CAPTURE_CHAIN=drag-right[-drop] holds a Browser Monitor far right of a Target in a wide window (try QTABLE_CAPTURE_WINDOW=1600x800), then optionally drops it.
# QTABLE_CAPTURE_OTHER_ENVELOPES=off hides the Envelopes tab's other envelopes, as the Control chooser's
# Show other envelopes does, without saving the choice (try --show-one-lane or --show-control-chooser).
# QTABLE_CAPTURE_WAIT_SECONDS=<seconds> waits after activation before capture (default 2).
# QTABLE_CAPTURE_CHAIN_SCROLL=<points> starts the device chain scrolled right (clamped to its end).
# QTABLE_CAPTURE_BROWSER_WIDTH=<points> opens the Browser (the mapping list too) at that width.
# QTABLE_CAPTURE_SIDEBAR=table|log opens that column on its Monitor view, which shows what the selection sends (try --select-main,
# examples/grid-demo.qtable and QTABLE_CAPTURE_LAUNCH_SCENE=1); QTABLE_CAPTURE_SIDEBAR_FILTER=<text> filters it.
# QTABLE_CAPTURE_DETAIL_HEIGHT=<points> drags the Detail View to that height (clamped like a drag), for short or minimum Detail View checks.
# QTABLE_CAPTURE_WINDOW=<width>x<height> opens the window at that size in points (short-window checks).
# QTABLE_CAPTURE_CHAIN=triggers adds a Triggers device of sixteen rows to the shown track (with --select-first-track),
# a key and a note mapped to two of them; triggers-expanded expands it, triggers-selected also selects a row to type
# in place, triggers-block makes the third row a block of three lines and selects it (triggers-block-refused then
# submits it with a fill group on its second line), and triggers-map shows it collapsed in MIDI Map Mode; triggers-range adds a note range from C2 over the
# list, and triggers-range-map shows that in MIDI Map Mode.
# QTABLE_CAPTURE_CHAIN=monitor-table or monitor-log adds an expanded Monitor to the shown track's chain, plays and
# launches the first scene (with --select-first-track, --select-first-group or --select-first-output and
# examples/grid-demo.qtable); QTABLE_CAPTURE_MONITOR_FILTER=<text> stores that filter on it.
# QTABLE_CAPTURE_MONITOR_INSPECT=1 with particles-stream grabs a real 64-point frame (192 values plus count) in the inspector.
# QTABLE_CAPTURE_MONITOR_SECOND=off|clear adds a second Monitor, and QTABLE_CAPTURE_MONITOR_AT ticks (33 ms, default 100) in turns the first one's Device On
# off (its rows freeze, dimmed) or presses its Clear (its counts start again), so one capture shows both.
# QTABLE_CAPTURE_CHAIN=particles-stream adds a Particles device at 64 points and QTABLE_CAPTURE_STREAM_HZ (default 25) with a
# Monitor after it, plays and launches the first scene: a real stream. QTABLE_CAPTURE_METER_KIND=bands|score draws that meter
# kind over real traffic (QTABLE_CAPTURE_METER_BANDS and _SCORE hold simulated traffic instead).
# QTABLE_CAPTURE_CHAIN=shared[-edit|-quiet|-menu|-choice] (with --select-first-track and examples/grid-demo.qtable) adds a "Video sampler" Target, a
# second one on the same track and one on the second track that use its definition (Use Definition…), so three Targets share it: the
# editor's Definition row ("used by 3 Targets"; the row shows only while a definition is shared); -edit adds an event to it; -quiet turns the first's Send at Play off; -menu opens
# the second Target's menu (Make Unique, Use Definition…); -choice opens the Use Definition… list.
# QTABLE_CAPTURE_RECEIVERS=empty|discovery|apps|app-menu|app-drag|open|server|forms|drag|imported|menu|relative|variable opens the Browser and the Info View; all but the first two start a stub OSCQuery receiver
# in the app (crates/qtable-gui/tests/fixtures/receivers.json) and adds it by its typed address: open (/strings and /strings/p opened, the dim
# /strings/p/wide chosen with its reason in the Info View); server (its row chosen, the grouped notices shown); drag (/strings held over the
# second track); imported (/strings dropped on the first track of its own three-track set, whose Output already sends there and is reused);
# menu (the menu a right-click on /brass opens, the Info View on the item QTABLE_CAPTURE_RECEIVER_ITEM names: import|relative|variable, the
# default); relative, variable (as imported, but /brass by that menu's Import Relative, or Import Relative with Variable).
# `apps` puts a made-up app that takes OSC and serves no namespace beside the stub, its row chosen; `app-menu` opens that row's menu.
# `discovery` leaves the list to the network search (servers advertising _oscjson._tcp, bopOS when it runs, and apps advertising _osc._udp);
# the other steps silence it.
# QTABLE_CAPTURE_PRESETS=folded|open|unreadable|menu|drag|loaded|save-menu|saved|shipped-Song|shipped-Track|shipped-Clip opens the Browser on a library of presets made for the
# capture (crates/qtable-gui/src/browser/presets/capture.rs). Every capture gets an empty library folder of its own,
# removed at the end, so none lists or changes yours; set QTABLE_LIBRARY_PATH to show another.
# Other places for a drop: QTABLE_CAPTURE_DROP_OVER=last|title|blank|<x>,<y> holds the drag that QTABLE_CAPTURE_RECEIVERS=drag or
# QTABLE_CAPTURE_BROWSER=grid-drag makes over the last track, the last track's title, the empty space right of the last track, or a window point
# in points (500,15 is the transport bar, where nothing takes a drop) instead of over the second track, so its label says what it would
# do there or why it would be refused; QTABLE_CAPTURE_DROP_RELEASE=1 lets go there a few ticks in, so the status bar shows the message instead.
# QTABLE_CAPTURE_RECEIVER_ADDRESS=<host:port> uses a real receiver instead; QTABLE_CAPTURE_RECEIVER_OPEN=<a>,<b> the containers to open and
# QTABLE_CAPTURE_RECEIVER_NODE=<address> the node to choose, hold or drop (e.g. bopOS: 127.0.0.1:5552, /all,/all/trig, /all).
# QTABLE_CAPTURE_RECEIVERS=forms clicks the chip of that node (one with OVERLOADS, e.g. bopOS's /all/trig/gain; the stub has none) and shows the
# Info View on its form number QTABLE_CAPTURE_RECEIVER_FORM; QTABLE_CAPTURE_RECEIVER_TICK=<n>,<n> ticks those forms first (imported then drops them).
# QTABLE_CAPTURE_CHAIN=particles-<drift|bounce|orbit|flock>[-open] with QTABLE_CAPTURE_PARTICLES_PLAY=1 plays the transport, so the points move.
# QTABLE_CAPTURE_PARTICLES_PHASE=held|muted|off|cleared|reopen, QTABLE_CAPTURE_PARTICLES_AT ticks (33 ms, default 90) after launch, stops the
# transport, mutes the track, turns the device off, turns Clear on, or (reopen) stops, selects the next track and, 45 ticks later, the first again.
# QTABLE_CAPTURE_CHAIN=boxes-var|-editor|-mixed|-hits|-play (with --select-first-track and no project) builds the variable test
# on the new set's track through the editor's own actions: a Target with event /debug/id, + Var (-var stops there), the variable named box
# (-editor), its Values typed as 0..3, all, g1 (-mixed stops there), or else a clip of four hits pinned 0..3 by their Variables field with all four selected (-hits), or played with hit 2 selected (-play),
# which sends /0/debug/id … /3/debug/id to 127.0.0.1:9000 (run tools/osc-monitor.py 9000 alongside).
# QTABLE_CAPTURE_CHAIN=track-preset[-one|-linked|-editor|-shared|-hit] (with --select-first-track and no project) loads the shipped AbletonOSC
# Track preset, as it ships, or with Variable chosen for the Track argument of Volume (-one) or of all eight entries: collapsed (-linked),
# expanded on Volume's Track argument (-editor), its definition shared too (-shared), or a clip with a hit pinned to track 3 selected (-hit).
# QTABLE_CAPTURE_THROUGHPUT=1 holds illustrative busy/deferring counters (not measured traffic).
# QTABLE_CAPTURE_METER=1 holds simulated traffic on the strip meters (streams and separate hits in turn, run through the
# real ballistics; not measured traffic).
# QTABLE_CAPTURE_METER_BANDS=few|kinds|many|dense makes every meter draw Address bands (without saving the choice) and holds simulated
# addresses on every strip: a few addresses, events beside parameters, 24 addresses (sixteen bands and "other"), or a dense load. With
# QTABLE_CAPTURE_METER_STATES set too (any value for BANDS), the states scenes hold bands for each strip's traffic. Not measured traffic.
# QTABLE_CAPTURE_METER_SCORE=set|light|drums|heavy|sixteen|all does the same with Score: eight strips with a job each, or one mix of
# traffic on every strip, up to twenty addresses. With QTABLE_CAPTURE_METER_STATES set too, any value does. Not measured traffic.
# QTABLE_CAPTURE_METER_POPUP=band|other|overview-flow|overview-score|overview-bands opens the meter popup on the first
# track's meter, with simulated traffic held behind it (not measured): one address band's popup, the folded "other", or the strip's
# overview under Peak and flow, Score, or a click beside the bands. QTABLE_CAPTURE_METER_POPUP_AT=<x>,<y> moves the click.
# QTABLE_CAPTURE_REVEAL=1 clicks the first row that can reveal its source (the open meter popup's, else the Monitor's on the shown
# track) at tick QTABLE_CAPTURE_REVEAL_AT (default 100); the same capture without it is the "before".
# QTABLE_CAPTURE_METER_STATES=tracks|groups|outputs|new-group|new-group-hosted builds a set with one strip per meter
# state, named for its state (Sending, Quiet, Nowhere, Over budget, Dropped, Off) and holds the engine's side of it
# (traffic, an Output deferring, dropped counts), not measured traffic. outputs:main=sending|quiet|nowhere|over|dropped
# also sets Main's own state; new-group is a group made on a Main with no host, new-group-hosted the same with one.
set -eu
cd "$(dirname "$0")/.."
out="$1"
shift
if [ "${1:-}" = "--focus-path" ]; then
    export QTABLE_CAPTURE_FOCUS_PATH=1
    export QTABLE_CAPTURE_TRACK=1
    shift
elif case "${1:-}" in --show-typed-slot-open | --show-typed-slot-made | --show-typed-slot-refused) true ;; *) false ;; esac; then
    # Typing a message into an empty slot on crates/qtable-gui/tests/fixtures/typed-slot.ron: open
    # presses / on the third slot and types; made then presses Return (the new clip shows its
    # message); refused types an unclosed quote and presses Return (outline and status bar).
    # QTABLE_CAPTURE_TYPED_TEXT=<message> types that instead (try '/{0..49}/debug/id' with refused).
    export QTABLE_CAPTURE_TYPED_SLOT="${1#--show-typed-slot-}"
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/typed-slot.ron
elif [ "${1:-}" = "--show-status-error" ]; then
    export QTABLE_CAPTURE_PATHS=error
    shift
elif [ "${1:-}" = "--show-status-notice" ]; then
    export QTABLE_CAPTURE_STATUS=notice
    shift
elif [ "${1:-}" = "--select-absolute-lane" ]; then
    export QTABLE_CAPTURE_CLIP=absolute-lane
    shift
elif [ "${1:-}" = "--show-path-info" ]; then
    export QTABLE_CAPTURE_INFO=path
    export QTABLE_CAPTURE_TRACK=1
    set -- --show-info "${@:2}"
elif [ "${1:-}" = "--show-lane-info" ]; then
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_INFO=lane
    set -- --show-info "${@:2}"
elif [ "${1:-}" = "--show-message-lanes" ]; then
    # The clip editor's Events tab on crates/qtable-gui/tests/fixtures/messages.ron: a Target's two event
    # rows, then three message lanes, the second selected by its hit, its text in the Message field and
    # its whole message in the Info View.
    export QTABLE_CAPTURE_CLIP=message
    export QTABLE_CAPTURE_INFO=message
    export QTABLE_CAPTURE_VIEW=tab-events
    set -- --show-info "${@:2}"
    [ $# -gt 1 ] || set -- --show-info crates/qtable-gui/tests/fixtures/messages.ron
elif [ "${1:-}" = "--show-hit-arguments" ]; then
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_HIT_ARGUMENTS=1
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/hit-arguments.ron
elif case "${1:-}" in --show-lane-traits-range | --show-lane-traits-drag | --show-lane-traits-menu | --show-lane-traits-event-menu | --show-lane-traits-go-to-device | --show-lane-traits-parameter-menu | --show-lane-traits-go-to-parameter | --show-lane-traits-paste | --show-lane-traits-reenable) true ;; *) false ;; esac; then
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_LANES=1
    export QTABLE_CAPTURE_LANE_TRAITS="${1#--show-lane-traits-}"
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/lanes.ron
elif [ "${1:-}" = "--show-lanes" ]; then
    # The clip editor's All lanes view on crates/qtable-gui/tests/fixtures/lanes.ron: an event lane,
    # then envelope lanes for Float, Int, Toggle and Enum arguments and Level, playing, with
    # Level overridden by a manual change (grey dot). With QTABLE_CAPTURE_TRACK=1 set as well, the track's
    # device chain shows instead, with the automation LEDs on the Target face.
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_LANES=1
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/lanes.ron
elif case "${1:-}" in --show-draw-switch | --show-draw-steps | --show-draw-hits) true ;; *) false ;; esac; then
    # Draw Mode on the lanes fixture (draw-mode): the transport switch lit, steps painted across the
    # first envelope lane, or hits painted across the first event lane, each a real stroke committed
    # as one ReplaceRange.
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_LANES=1
    export QTABLE_CAPTURE_DRAW="${1#--show-draw-}"
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/lanes.ron
elif case "${1:-}" in --show-points-gestures | --show-points-curvature | --show-points-discrete | --show-points-typed) true ;; *) false ;; esac; then
    # The same clip after scripted point gestures (point editing): each leaves a point selected,
    # with the strip's Position, Value and Curve. A drag in flight needs the pointer, so isn't shown.
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_LANES=1
    export QTABLE_CAPTURE_POINTS="${1#--show-points-}"
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/lanes.ron
elif [ "${1:-}" = "--show-events-hits" ]; then
    # Events with its hits unselected; --show-tab-events keeps the startup-selected hit.
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_LANES=1
    export QTABLE_CAPTURE_VIEW=events-hits
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/lanes.ron
elif case "${1:-}" in --show-tab-events | --show-tab-envelopes | --show-tab-overview) true ;; *) false ;; esac; then
    # The clip editor's Events | Envelopes | Overview tabs on the lanes fixture (clip view tabs), playing as
    # --show-lanes does, with each tab pressed through its own handler. --show-tab-envelopes opens the
    # tab without a remembered pick, so it shows the clip's first envelope.
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_LANES=1
    export QTABLE_CAPTURE_VIEW="tab-${1#--show-tab-}"
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/lanes.ron
elif case "${1:-}" in --show-one-lane | --show-one-lane-unlinked | --show-one-lane-level | --show-one-lane-enum | --show-no-lane | --show-device-chooser | --show-control-chooser | --show-menu-point | --show-menu-space | --show-menu-selection) true ;; *) false ;; esac; then
    # The clip editor's Envelopes tab on the lanes fixture (lane chooser and one-lane view), playing as
    # --show-lanes does: --show-one-lane chooses BopOS Opacity with its second point selected and the
    # clip's other envelopes as ghosts; --show-one-lane-level chooses Level (overridden, grey);
    # --show-one-lane-enum chooses Mode (an Enum) with its second point selected, the Value a dropdown;
    # --show-no-lane chooses Position x, which has no lane ("Click to start an envelope");
    # --show-one-lane-unlinked shows Opacity with its own region;
    # --show-device-chooser and --show-control-chooser open each chooser's list (one overlay slot, so
    # one at a time); --show-menu-point, --show-menu-space and --show-menu-selection open the content
    # menu on Opacity's second point, on empty lane space, or inside a time selection.
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_LANES=1
    case "$1" in
        --show-one-lane) export QTABLE_CAPTURE_VIEW=opacity ;;
        --show-one-lane-unlinked) export QTABLE_CAPTURE_VIEW=opacity-unlinked ;;
        --show-one-lane-level) export QTABLE_CAPTURE_VIEW=level ;;
        --show-one-lane-enum) export QTABLE_CAPTURE_VIEW=mode ;;
        --show-no-lane) export QTABLE_CAPTURE_VIEW=no-lane ;;
        --show-device-chooser) export QTABLE_CAPTURE_VIEW=device-chooser ;;
        --show-control-chooser) export QTABLE_CAPTURE_VIEW=control-chooser ;;
        --show-menu-point) export QTABLE_CAPTURE_VIEW=menu-point ;;
        --show-menu-space) export QTABLE_CAPTURE_VIEW=menu-space ;;
        --show-menu-selection) export QTABLE_CAPTURE_VIEW=menu-selection ;;
    esac
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/lanes.ron
elif case "${1:-}" in --show-menu-envelope-enabled | --show-menu-envelope-disabled | --show-envelope) true ;; *) false ;; esac; then
    # Show Envelope (show-envelope) on the lanes fixture, playing as --show-lanes does, with the Target
    # face showing: --show-menu-envelope-enabled opens the Opacity control's menu with the clip selected;
    # --show-menu-envelope-disabled with no selection while the clip plays (greyed out); --show-envelope
    # runs the entry from the Track tab and shows the one-lane view it opens.
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_LANES=1
    case "$1" in
        --show-menu-envelope-enabled) export QTABLE_CAPTURE_VIEW=menu-enabled QTABLE_CAPTURE_TRACK=1 ;;
        --show-menu-envelope-disabled) export QTABLE_CAPTURE_VIEW=menu-disabled QTABLE_CAPTURE_TRACK=1 ;;
        --show-envelope) export QTABLE_CAPTURE_VIEW=show-envelope ;;
    esac
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/lanes.ron
elif case "${1:-}" in --show-segment-hover | --show-segment-hover-lanes) true ;; *) false ;; esac; then
    # A pointer three quarters of the band below an envelope segment (segment hover band), placed by the canvases
    # themselves with no input: --show-segment-hover in the one-lane view as --show-one-lane does,
    # --show-segment-hover-lanes in All lanes on the first linked envelope row.
    export QTABLE_CAPTURE_CLIP=1
    export QTABLE_CAPTURE_LANES=1
    export QTABLE_CAPTURE_HOVER=segment
    [ "$1" = "--show-segment-hover" ] && export QTABLE_CAPTURE_VIEW=opacity
    shift
    [ $# -gt 0 ] || set -- crates/qtable-gui/tests/fixtures/lanes.ron
elif [ "${1:-}" = "--select-first-clip" ]; then
    export QTABLE_CAPTURE_CLIP=1
    shift
elif [ "${1:-}" = "--show-hit-menu" ]; then
    export QTABLE_CAPTURE_CLIP=hit-menu
    shift
elif [ "${1:-}" = "--show-hit-copy" ]; then
    export QTABLE_CAPTURE_CLIP=hit-copy
    shift
elif case "${1:-}" in --show-multi-clip-selected | --show-multi-clip-moved | --show-multi-clip-block | --show-multi-clip-pasted) true ;; *) false ;; esac; then
    export QTABLE_CAPTURE_CLIPS="${1#--show-multi-clip-}"
    shift
elif [ "${1:-}" = "--select-first-scene" ]; then
    export QTABLE_CAPTURE_SCENE=1
    shift
elif [ "${1:-}" = "--select-first-track" ]; then
    export QTABLE_CAPTURE_TRACK=1
    shift
elif [ "${1:-}" = "--select-lone-member" ]; then
    export QTABLE_CAPTURE_TRACK=single-member
    shift
elif [ "${1:-}" = "--show-single-track-group" ]; then
    export QTABLE_CAPTURE_TRACK=single-group
    shift
elif [ "${1:-}" = "--select-first-group" ]; then
    export QTABLE_CAPTURE_TRACK=group
    shift
elif [ "${1:-}" = "--select-first-output" ]; then
    export QTABLE_CAPTURE_OUTPUT=1
    shift
elif case "${1:-}" in --show-route-no-output | --show-route-group | --show-route-fanout | --show-route-mixed) true ;; *) false ;; esac; then
    export QTABLE_CAPTURE_CLIP=route-dropdown
    export QTABLE_CAPTURE_ROUTE_STATE="${1#--show-route-}"
    shift
elif case "${1:-}" in --show-menu | --show-menu-empty | --show-menu-track | --show-menu-group | --show-menu-output | --show-menu-main | --show-menu-argument | --show-route-dropdown) true ;; *) false ;; esac; then
    export QTABLE_CAPTURE_CLIP="${1#--show-}"
    shift
elif [ "${1:-}" = "--show-track-paste" ]; then
    export QTABLE_CAPTURE_TRACK=paste
    shift
elif [ "${1:-}" = "--show-group-paste" ]; then
    export QTABLE_CAPTURE_TRACK=group-paste
    shift
elif [ "${1:-}" = "--show-track-duplicate" ]; then
    export QTABLE_CAPTURE_TRACK=duplicate
    shift
elif [ "${1:-}" = "--show-group-duplicate" ]; then
    export QTABLE_CAPTURE_TRACK=group-duplicate
    shift
elif [ "${1:-}" = "--show-output-duplicate" ]; then
    export QTABLE_CAPTURE_OUTPUT=duplicate
    export QTABLE_CAPTURE_ALL_OUTPUTS=1
    shift
elif [ "${1:-}" = "--show-menu-track-paste" ]; then
    export QTABLE_CAPTURE_TRACK=menu-paste
    shift
elif [ "${1:-}" = "--show-output-paste" ]; then
    export QTABLE_CAPTURE_OUTPUT=paste
    export QTABLE_CAPTURE_ALL_OUTPUTS=1
    shift
elif case "${1:-}" in --show-map-mode | --show-map-learn | --show-map-inspect-* | --show-key-map | --show-key-learn | --show-key-inspect) true ;; *) false ;; esac; then
    # MIDI Map Mode: --show-map-mode turns it on with a spread of mappings (the list in
    # the Browser's place, a Target parameter waiting to learn); --show-map-learn turns it on with nothing mapped.
    # The mapping inspector's cases (mapping inspector): --show-map-inspect-cc (absolute CC on a ranged
    # Float, Value Scaling), -note (a note on a switch, Gate), -encoder (relative CC at 250 % on an
    # event's Int argument), -trigger (a note on a Bang), -none (nothing selected), and
    # --show-key-inspect (a key on a Bang in Key Map Mode).
    # All open examples/grid-demo.qtable unless a project is given; add --show-info to see Info View help.
    case "$1" in
        --show-key-map) export QTABLE_CAPTURE_MAP=key-list ;;
        --show-key-learn) export QTABLE_CAPTURE_MAP=key-learn ;;
        --show-key-inspect) export QTABLE_CAPTURE_MAP=key-inspect ;;
        *) export QTABLE_CAPTURE_MAP="${1#--show-map-}" ;;
    esac
    [ "$QTABLE_CAPTURE_MAP" = "mode" ] && export QTABLE_CAPTURE_MAP=list
    export QTABLE_CAPTURE_CLIP=1
    shift
    [ $# -gt 0 ] || set -- examples/grid-demo.qtable
elif [ "${1:-}" = "--select-main" ]; then
    export QTABLE_CAPTURE_MAIN=1
    shift
elif [ "${1:-}" = "--show-undo" ] || [ "${1:-}" = "--show-redo" ]; then
    export QTABLE_CAPTURE_UNDO="${1#--show-}"
    shift
elif [[ "${1:-}" == --show-shortcut-* ]]; then
    export QTABLE_CAPTURE_SHORTCUT="${1#--show-shortcut-}"
    shift
elif [ "${1:-}" = "--show-launch" ]; then
    export QTABLE_CAPTURE_CLIP=launch
    shift
fi
mkdir -p "$(dirname "$out")"
# The capture hooks and the layout switches exist only with the dev-hooks feature.
cargo build -q -p qtable-gui --features dev-hooks
library=""
if [ -z "${QTABLE_LIBRARY_PATH:-}" ]; then
    library=$(mktemp -d -t qtable-library)
    export QTABLE_LIBRARY_PATH="$library"
fi
# The left column starts at its defaults, and yours is left alone.
layout=""
if [ -z "${QTABLE_LAYOUT_PATH:-}" ]; then
    layout=$(mktemp -d -t qtable-layout)
    export QTABLE_LAYOUT_PATH="$layout/layout.ron"
fi
# So do the settings: 100 %, Dark and the default meter, whatever yours say.
settings=""
if [ -z "${QTABLE_SETTINGS_PATH:-}" ]; then
    settings=$(mktemp -d -t qtable-settings)
    export QTABLE_SETTINGS_PATH="$settings/config.ron"
fi
"${CARGO_TARGET_DIR:-target}/debug/qtable-gui" "$@" &
pid=$!
trap 'kill $pid 2>/dev/null || true; [ -z "$settings" ] || rm -rf "$settings"; [ -z "$library" ] || rm -rf "$library"; [ -z "$layout" ] || rm -rf "$layout"' EXIT
swiftfile=$(mktemp -t qtable-wid).swift
cat > "$swiftfile" <<'SWIFT'
import Foundation
import CoreGraphics
let pid = Int(CommandLine.arguments[1])!
let l = CGWindowListCopyWindowInfo(.optionAll, kCGNullWindowID) as? [[String: Any]] ?? []
for w in l { if let p = w["kCGWindowOwnerPID"] as? Int, p == pid, let layer = w["kCGWindowLayer"] as? Int, layer == 0, (w["kCGWindowIsOnscreen"] as? Bool) == true, let name = w["kCGWindowName"] as? String, !name.isEmpty { print(w["kCGWindowNumber"]!); break } }
SWIFT
# New binaries can take longer than three seconds to open their first window.
# Wait for the capture surface rather than attempting activation before it exists.
wid=""
for attempt in {1..30}; do
    wid=$(swift "$swiftfile" "$pid" | tail -1)
    [ -n "$wid" ] && break
    sleep 2
done
[ -n "$wid" ] || { echo "No qtable window appeared for capture" >&2; exit 1; }
osascript -e "tell application \"System Events\" to set frontmost of (first process whose unix id is $pid) to true" || true
sleep "${QTABLE_CAPTURE_WAIT_SECONDS:-2}"
rm -f "$swiftfile"
screencapture -x -o -l"$wid" "$out"
echo "saved $out (window $wid)"
