use super::super::{Gather, MeterKind};
use super::*;
use crate::edit::{ProjectEdit, RemapEdit};
use crate::engine::{Command, Engine};
use crate::model::*;
use crate::sent::MessageKind;
use crate::source::Source;
use qtable_test_support::TestReceiver;
use rosc::OscType;

const OUT: TrackId = TrackId(201);
const ELSEWHERE: TrackId = TrackId(202);
const T1: TrackId = TrackId(1);
const REMAP: DeviceId = DeviceId(9);

/// Track 1, to `OUT`: events `/a` and `/b` of one device, a clip with a message `/own`, and a Remap that
/// changes nothing yet.
fn set(port: u16) -> Project {
    let mut p = Project {
        scenes: vec![Scene {
            id: SceneId(1),
            name: "scene".into(),
            follow_actions: SceneFollowActions::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    };
    let mut track = Track::new(T1, "one", 1);
    track.route = Route::single(OUT);
    let mut clip = Clip::new(ClipId(1), "c", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    for path in ["/a", "/b"] {
        let path = OscAddress::Relative(path.into());
        let definition = track.ensure_event(&mut p.definitions, path, &[], || DeviceId(5));
        clip.events.push(Event {
            position: BeatTime(0),
            definition: definition.into(),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        });
    }
    let own = MessageLane::parse(MessageKey("m".into()), "/own 1").unwrap();
    clip.lanes.push(Lane::Message(own));
    track.slots[0].clip = Some(clip);
    let remap = DeviceKind::Remap(RemapDevice::default());
    track.devices.push(Device::new(REMAP, remap));
    p.tracks.push(track);
    p.outputs = vec![
        Track::new_output(OUT, "out", "127.0.0.1", port),
        Track::new_output(ELSEWHERE, "elsewhere", "127.0.0.1", port),
    ];
    p
}

fn edit(p: &mut Project, edit: impl FnOnce(&mut Track)) {
    edit(&mut p.tracks[0]);
}

/// The addresses track 1's meter lists `after` seconds past `change`, all sent one second before it. The
/// device last sent `/a` and `/b`, the clip `/own`.
fn listed(change: impl FnOnce(&mut Project), after: u64) -> Vec<String> {
    let mut p = set(9);
    let start = Instant::now();
    let mut gather = Gather::new(start);
    let hit = |device| Source::hit(T1, ClipId(1), 0, device);
    let device = p.tracks[0].devices[0].id;
    let sends = [("/a", Some(device)), ("/b", Some(device)), ("/own", None)];
    for (address, device) in sends {
        gather.record(
            MeterKind::AddressBands,
            OUT,
            Some(T1),
            MessageKind::Event,
            hit(device),
            address,
            &[OscType::Int(1)],
            start,
        );
    }
    let mut moved = Moved::new(&p);
    change(&mut p);
    let edited = start + Duration::from_secs(1);
    moved.edited(&p, edited);
    let now = edited + Duration::from_secs(after);
    let meter = gather.read(T1, now, &moved, |lane| lane.track == Some(T1));
    assert_eq!(meter.events, 3, "what it counts stays");
    meter.bands.iter().map(|b| b.address.to_string()).collect()
}

fn path(to: &'static str) -> impl FnOnce(&mut Project) {
    move |p| edit(p, |track| track.path = Path::new(to).unwrap())
}

#[test]
fn a_moved_path_lets_the_old_addresses_go_ten_seconds_on() {
    assert_eq!(listed(path("/new"), 9), ["/a", "/b", "/own"]);
    assert!(listed(path("/new"), 10).is_empty());
}

#[test]
fn silence_alone_and_edits_that_move_no_address_let_nothing_go() {
    let all = ["/a", "/b", "/own"];
    assert_eq!(listed(|_| {}, 3600), all);
    let look = |p: &mut Project| {
        edit(p, |track| {
            track.name = "renamed".into();
            track.mixer.active = false;
            track.devices[0].active = false;
        })
    };
    assert_eq!(listed(look, 60), all);
    // More to send is not less.
    let more = |p: &mut Project| p.tracks[0].route = Route::Outputs(vec![OUT, ELSEWHERE]);
    assert_eq!(listed(more, 60), all);
}

#[test]
fn only_what_the_edit_left_behind_goes() {
    // One event of the device gone: its neighbour, which only rests, stays.
    let one = |p: &mut Project| {
        let device = p.tracks[0].devices[0].id;
        let mut view = p.surface_view_mut(device).unwrap();
        view.definition_mut().events.remove(0);
    };
    assert_eq!(listed(one, 60), ["/b", "/own"]);
    let clip = |p: &mut Project| p.tracks[0].slots[0].clip = None;
    assert_eq!(listed(clip, 60), ["/a", "/b"]);
    let device = |p: &mut Project| {
        p.tracks[0].devices.remove(0);
    };
    assert_eq!(listed(device, 60), ["/own"]);
    assert!(listed(|p| p.tracks.clear(), 60).is_empty());
    let route = |p: &mut Project| p.tracks[0].route = Route::single(ELSEWHERE);
    assert!(listed(route, 60).is_empty());
}

#[test]
fn a_remap_moves_what_it_picks_and_only_by_an_address() {
    let remap = |change: fn(&mut RemapDevice)| {
        move |p: &mut Project| {
            let device = p.device_mut(REMAP).unwrap();
            let DeviceKind::Remap(remap) = &mut device.kind else {
                unreachable!()
            };
            remap.messages = "/a".into();
            change(remap);
        }
    };
    let all = ["/a", "/b", "/own"];
    assert_eq!(listed(remap(|r| r.rows.push(RemapRow::new(1))), 60), all);
    let send_as = remap(|r| r.send_as = "/x".into());
    assert_eq!(listed(send_as, 60), ["/b", "/own"]);
    let row = remap(|r| {
        r.rows.push(RemapRow {
            address: "x".into(),
            ..RemapRow::new(1)
        })
    });
    assert_eq!(listed(row, 60), ["/b", "/own"]);
}

#[test]
fn what_a_lane_folded_goes_by_its_track() {
    let p = set(9);
    let start = Instant::now();
    let mut moved = Moved::new(&p);
    let mut after = p.clone();
    after.tracks[0].path = Path::new("/new").unwrap();
    moved.edited(&after, start + Duration::from_secs(1));
    let later = start + Duration::from_secs(11);
    assert!(moved.left_behind_by(Some(T1), start, later));
    assert!(!moved.left_behind_by(Some(T1), later, later), "sent since");
    assert!(!moved.left_behind_by(Some(TrackId(2)), start, later));
    assert!(!moved.left_behind_by(None, start, later));
}

/// Through the engine: edits and undo are noted, a value moved by hand isn't, and a load starts afresh.
#[test]
fn the_engine_notes_edits_undo_and_loads() {
    let receiver = TestReceiver::bind().unwrap();
    let p = set(receiver.addr().port());
    let mut engine = Engine::new(p.clone()).unwrap();
    engine.set_meter_kind(MeterKind::AddressBands);
    let launch = Command::LaunchClip { track: T1, slot: 0 };
    engine.execute(launch).unwrap();
    engine.execute(Command::Play).unwrap();
    let by = Instant::now() + Duration::from_secs(3);
    let bands = |engine: &Engine, later: u64| {
        let now = Instant::now() + Duration::from_secs(later);
        let meters = engine.meters_at(now);
        meters.strip(T1).map_or(0, |strip| strip.bands.len())
    };
    while bands(&engine, 0) < 2 {
        assert!(Instant::now() < by, "nothing was sent");
        std::thread::sleep(Duration::from_millis(5));
    }
    engine.execute(Command::Stop).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(bands(&engine, 60), 2);
    let to_new = ProjectEdit::SetTrackPath {
        track: T1,
        path: "/new".into(),
    };
    engine.execute(Command::Edit(to_new)).unwrap();
    assert_eq!((bands(&engine, 0), bands(&engine, 11)), (2, 0));
    // Back at the old address, which is held again.
    engine.execute(Command::Undo).unwrap();
    assert_eq!(bands(&engine, 11), 2);
    engine.execute(Command::Redo).unwrap();
    assert_eq!(bands(&engine, 11), 0);
    engine.execute(Command::LoadProject(p)).unwrap();
    assert_eq!(bands(&engine, 11), 0, "a new scheduler has sent nothing");
}

/// The edits themselves, as the app makes them, so the rule stands on what they do to a set.
#[test]
fn send_as_typed_in_the_app_moves_what_it_picks() {
    let mut p = set(9);
    let start = Instant::now();
    let mut moved = Moved::new(&p);
    for change in [
        RemapEdit::SetMessages("/a".into()),
        RemapEdit::SetSendAs("/x".into()),
    ] {
        let edit = ProjectEdit::EditRemap {
            device: REMAP,
            edit: change,
        };
        crate::edit::apply(&mut p, edit).unwrap();
        moved.edited(&p, start);
    }
    let device = Owner::Device(T1, p.tracks[0].devices[0].id);
    assert_eq!(moved.at.keys().collect::<Vec<_>>(), [&device]);
}

/// A Surface's parameter that sent as `/param` and was then renamed `/xy`.
#[test]
fn a_renamed_parameter_lets_its_old_address_go() {
    let mut p = set(9);
    let device = p.tracks[0].devices[0].id;
    let mut view = p.surface_view_mut(device).unwrap();
    view.definition_mut().parameters.push(ParameterDef {
        key: EntryKey("p".into()),
        name: String::new(),
        path: OscAddress::Relative("/param".into()),
        description: String::new(),
        fields: vec![FieldDef::new(FieldKey("x".into()), FieldType::Float, true)],
        send_mode: SendMode::default(),
        source: None,
    });
    let start = Instant::now();
    let mut gather = Gather::new(start);
    let source = Source::Parameter {
        track: T1,
        device: DeviceRef::Chain(device),
        key: crate::source::KeyId::of("p"),
    };
    let mut send = |address: &str, at: Instant| {
        gather.record(
            MeterKind::RasterScope,
            OUT,
            Some(T1),
            MessageKind::Parameter,
            source,
            address,
            &[OscType::Float(0.5)],
            at,
        )
    };
    let mut moved = Moved::new(&p);
    let mut view = p.surface_view_mut(device).unwrap();
    view.definition_mut().parameters[0].path = OscAddress::Relative("/xy".into());
    let renamed = start + Duration::from_secs(1);
    send("/param", start);
    moved.edited(&p, renamed);
    send("/xy", renamed + Duration::from_secs(1));
    let listed = |after: u64| -> Vec<String> {
        let now = renamed + Duration::from_secs(after);
        let meter = gather.read(T1, now, &moved, |_| true);
        meter.bands.iter().map(|b| b.address.to_string()).collect()
    };
    assert_eq!(listed(9), ["/param", "/xy"]);
    assert_eq!(listed(10), ["/xy"]);
}
