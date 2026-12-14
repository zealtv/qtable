//! Nil and Impulse events put OSC's `N` and `I` tags on the wire, byte for byte, by a manual
//! fire and by clip playback, through the real worker and a real socket. The tags are
//! arguments, not an empty list, so each packet is read raw rather than decoded: a decoder
//! that took `,N` for an empty list would hide the mistake this file exists to catch.
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use std::net::UdpSocket;
use std::time::Duration;

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(2);

/// The packets each event must send, with OSC strings padded to four bytes: address, then the
/// type tag string.
const NIL: &[u8] = b"/out/track/nil\0\0,N\0\0";
const IMPULSE: &[u8] = b"/out/track/impulse\0\0,I\0\0";
const BARE: &[u8] = b"/out/track/bare\0,\0\0\0";
const TYPED: &[u8] = b"/out/track/typed\0\0\0\0,f\0\0\x3f\x00\x00\x00";
/// A manual fire sends the argument's current value, which starts at its default of 0.0.
const TYPED_FIRED: &[u8] = b"/out/track/typed\0\0\0\0,f\0\0\0\0\0\0";

struct Rig {
    project: Project,
    nil: EventRef,
    impulse: EventRef,
    bare: EventRef,
    typed: EventRef,
}

/// One track to one Output holding four events: Nil, Impulse, Bare and one with a Float
/// argument, whose clip in slot 0 hits each once in the first beat.
fn rig(port: u16) -> Rig {
    let mut track = Track::new(TRACK, "Track", 1);
    track.route = Route::single(OUT);
    track.path = Path::new("/track").unwrap();
    let mut definitions = Definitions::default();
    let mut clip = Clip::new(ClipId(7), "Clip", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    let mut hit = |at: u64, name: &str, arguments: Vec<OscArgument>| {
        let hit = track.hit(
            &mut definitions,
            BeatTime(at),
            OscAddress::Relative(format!("/{name}")),
            arguments,
            || DeviceId(1),
        );
        clip.events.push(hit.clone());
        hit.definition
    };
    let nil = hit(0, "nil", vec![]);
    let impulse = hit(120, "impulse", vec![]);
    let bare = hit(240, "bare", vec![]);
    let typed = hit(360, "typed", vec![OscArgument::Float(0.5)]);
    track
        .event_def_mut(&mut definitions, nil.event().unwrap())
        .unwrap()
        .trigger_encoding = TriggerEncoding::Nil;
    track
        .event_def_mut(&mut definitions, impulse.event().unwrap())
        .unwrap()
        .trigger_encoding = TriggerEncoding::Impulse;
    track.slots[0].clip = Some(clip);
    let output = Track::new_output(OUT, "Out", "127.0.0.1", port).with_path("/out");
    let project = Project {
        tracks: vec![track],
        outputs: vec![output],
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        definitions,
        global_quantisation: GlobalQuantisation::None,
        ..Project::default()
    };
    project.validate().unwrap();
    Rig {
        project,
        nil: nil.event().unwrap().clone(),
        impulse: impulse.event().unwrap().clone(),
        bare: bare.event().unwrap().clone(),
        typed: typed.event().unwrap().clone(),
    }
}

fn socket() -> UdpSocket {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    socket
}

/// The next `count` datagrams, as raw bytes in arrival order.
fn datagrams(socket: &UdpSocket, count: usize) -> Vec<Vec<u8>> {
    let mut buffer = [0u8; 2048];
    (0..count)
        .map(|_| {
            let (len, _) = socket.recv_from(&mut buffer).expect("a datagram arrived");
            buffer[..len].to_vec()
        })
        .collect()
}

fn fire(engine: &mut Engine, event: &EventRef) {
    engine
        .execute(Command::FireEvent {
            track: TRACK,
            event: event.clone(),
        })
        .unwrap();
}

#[test]
fn manual_fires_put_the_n_and_i_tags_on_the_wire() {
    let socket = socket();
    let rig = rig(socket.local_addr().unwrap().port());
    let mut engine = Engine::new(rig.project).unwrap();
    for (event, expected) in [
        (&rig.nil, NIL),
        (&rig.impulse, IMPULSE),
        (&rig.bare, BARE),
        (&rig.typed, TYPED_FIRED),
    ] {
        fire(&mut engine, event);
        let got = datagrams(&socket, 1).remove(0);
        assert_eq!(got, expected, "{:?} against {:?}", got, expected);
    }
}

#[test]
fn clip_playback_puts_the_n_and_i_tags_on_the_wire() {
    let socket = socket();
    let rig = rig(socket.local_addr().unwrap().port());
    let mut engine = Engine::new(rig.project).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: TRACK,
            slot: 0,
        })
        .unwrap();
    engine.execute(Command::Play).unwrap();
    // The clip's hits sit in time order, so the packets arrive in it.
    let got = datagrams(&socket, 4);
    assert_eq!(got, [NIL, IMPULSE, BARE, TYPED]);
    engine.execute(Command::Stop).unwrap();
}
