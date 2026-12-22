//! A Surface parameter for the GUI's tests to drag, type into and map: one Slider "Level" over 0
//! to 1, resting at 1. It is what the strip's Volume was for every test that needed a parameter
//! on every track, now that a parameter lives only on a device.
use crate::app::App;
use crate::device_chain::Action as DeviceAction;
use crate::device_chain::surface_face::{Action, FaceField};
use crate::messages::Message;
use qtable_engine::model::{
    Control, DefinitionData, DefinitionId, Definitions, Device, DeviceId, DeviceKind, DeviceRef,
    EntryKey, FieldDef, FieldKey, FieldRef, FieldType, OscAddress, ParameterDef, ParameterKey,
    ParameterRef, SendMode, SurfaceDevice, Track, TrackId,
};

/// The id of the Surface `with_level` puts on `track`.
pub(crate) const fn device_id(track: TrackId) -> DeviceId {
    DeviceId(500 + track.0)
}

/// `track` with a Surface on its chain holding the Level parameter, sending in `mode`, its
/// definition added to `definitions`.
pub(crate) fn with_level_in(
    mut track: Track,
    mode: SendMode,
    definitions: &mut Definitions,
) -> Track {
    let mut value = FieldDef::new(FieldKey("value".into()), FieldType::Float, true);
    value.control = Control::Slider;
    value.range = Some([0.0, 1.0]);
    value.default = qtable_engine::model::OscArgument::Float(1.0);
    let id = device_id(track.id);
    let mut definition = DefinitionData::new(DefinitionId(0), "Target");
    definition.parameters.push(ParameterDef {
        key: EntryKey("level".into()),
        name: "Level".into(),
        path: OscAddress::Relative("/level".into()),
        fields: vec![value],
        send_mode: mode,
        description: String::new(),
        source: None,
    });
    let mut surface = SurfaceDevice::new(definitions.add(definition));
    surface
        .values
        .set_number(&EntryKey("level".into()), &FieldKey("value".into()), 1.0);
    track.devices.insert(
        0,
        Device {
            id,
            name: "Target".into(),
            active: true,
            expanded: false,
            kind: DeviceKind::Surface(surface),
        },
    );
    track
}

pub(crate) fn with_level(track: Track, definitions: &mut Definitions) -> Track {
    with_level_in(track, SendMode::Continuous, definitions)
}

/// Level's argument on `track`.
pub(crate) fn field_ref(track: TrackId) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track,
            device: DeviceRef::Chain(device_id(track)),
            key: ParameterKey("level".into()),
        },
        field: FieldKey("value".into()),
    }
}

/// Level's control on the Surface face.
pub(crate) fn face(track: TrackId) -> FaceField {
    FaceField {
        device: device_id(track),
        entry: EntryKey("level".into()),
        field: FieldKey("value".into()),
        parameter: true,
    }
}

/// One drag step of Level on `track`, as the face's Slider sends it.
pub(crate) fn drag(app: &mut App, track: TrackId, value: f64) {
    act(app, Action::Value(face(track), value, false));
}

/// The drag ending at `value`.
pub(crate) fn release(app: &mut App, track: TrackId, value: f64) {
    act(app, Action::Value(face(track), value, true));
}

pub(crate) fn act(app: &mut App, action: Action) {
    let _ = crate::update::update(app, Message::Device(DeviceAction::Surface(action)));
}

/// Level as the face shows it: a held On Release drag counts.
pub(crate) fn shown(app: &App, track: TrackId) -> f64 {
    crate::parameter_gesture::shown_value(app, &field_ref(track)).unwrap()
}
