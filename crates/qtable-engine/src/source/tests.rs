use super::*;
use crate::model::{EntryKey, ParameterKey};

fn level(track: u64, device: u64, key: &str) -> ParameterRef {
    ParameterRef {
        track: TrackId(track),
        device: DeviceRef::Chain(DeviceId(device)),
        key: ParameterKey(key.into()),
    }
}

#[test]
fn a_key_id_is_the_same_for_the_same_key_and_differs_between_keys() {
    assert_eq!(KeyId::of("cutoff"), KeyId::of("cutoff"));
    assert_ne!(KeyId::of("cutoff"), KeyId::of("resonance"));
    assert_ne!(KeyId::of("a"), KeyId::of("b"));
    // FNV-1a of "a", as published: the id must not change between builds, or a handle kept
    // across a reload would name another key.
    assert_eq!(KeyId::of("a"), KeyId(0xaf63_dc4c_8601_ec8c));
}

#[test]
fn a_parameter_names_its_track_device_and_key() {
    let target = level(3, 9, "cutoff");
    let source = target.source();
    assert_eq!(
        source,
        Source::Parameter {
            track: TrackId(3),
            device: DeviceRef::Chain(DeviceId(9)),
            key: KeyId::of("cutoff"),
        }
    );
    assert!(source.is_parameter(&target));
    for other in [
        level(4, 9, "cutoff"),
        level(3, 8, "cutoff"),
        level(3, 9, "reso"),
    ] {
        assert!(!source.is_parameter(&other), "{other:?} is another control");
    }
    assert_eq!(source.track(), Some(TrackId(3)));
}

#[test]
fn a_source_finds_its_device_whatever_it_sent() {
    let parameter = level(3, 9, "cutoff").source();
    let event = EventRef {
        device: DeviceId(9),
        key: EntryKey("bang".into()),
    };
    let control = Source::control(TrackId(3), &event);
    let generator = Source::generator(TrackId(3), DeviceId(9), "update");
    for source in [parameter, control, generator] {
        assert!(source.is_device(TrackId(3), DeviceId(9)));
        assert!(!source.is_device(TrackId(3), DeviceId(8)));
        assert!(!source.is_device(TrackId(2), DeviceId(9)));
    }
    assert!(!Source::clip(TrackId(3), ClipId(9), 0).is_device(TrackId(3), DeviceId(9)));
    assert!(!Source::Output(TrackId(3)).is_device(TrackId(3), DeviceId(9)));
}

#[test]
fn a_clip_names_its_track_clip_and_slot_and_an_output_names_no_track() {
    let clip = Source::clip(TrackId(2), ClipId(5), 3);
    assert_eq!(
        clip,
        Source::Clip {
            track: TrackId(2),
            clip: ClipId(5),
            slot: 3
        }
    );
    assert_eq!(clip.track(), Some(TrackId(2)));
    assert_eq!(Source::Output(TrackId(201)).track(), None);
    assert_ne!(clip, Source::clip(TrackId(2), ClipId(5), 4));
}

#[test]
fn a_generator_names_its_track_device_and_output() {
    let update = Source::generator(TrackId(4), DeviceId(7), "update");
    assert_eq!(
        update,
        Source::Generator {
            track: TrackId(4),
            device: DeviceId(7),
            key: KeyId::of("update"),
        }
    );
    assert_eq!(update.track(), Some(TrackId(4)));
    assert_ne!(update, Source::generator(TrackId(4), DeviceId(7), "start"));
    assert_ne!(update, Source::generator(TrackId(4), DeviceId(8), "update"));
}

#[test]
fn a_source_is_small_and_copy() {
    fn copy<T: Copy>() {}
    copy::<Source>();
    assert!(
        std::mem::size_of::<Source>() <= 32,
        "four words at most: it rides every send"
    );
}
