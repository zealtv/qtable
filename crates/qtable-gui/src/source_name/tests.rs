use super::*;
use qtable_engine::model::{
    BeatTime, Clip, ClipId, ColourControl, ColourSize, DeviceId, DeviceRef, EntryKey, EventRef,
    FieldDef, FieldKey, FieldType, JointControl, JointKind, LIVE_CLIP_PALETTE, OscAddress,
    ParameterDef, ParameterRef, Route, SendMode, Track,
};

thread_local! {
    /// How many times a parameter has been looked for among those of its device.
    pub(super) static LOOKED_UP: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

const PAD: TrackId = TrackId(2);
const OUT: TrackId = TrackId(1001);

/// Two tracks ("Lead", then "Pad") to one Output. Pad's device 7 holds a Dial parameter
/// "cutoff", a Toggle "mute" and a bang "hit"; its slot 2 holds clip 5, unnamed.
fn project() -> (Project, EventRef) {
    let mut lead = Track::new(TrackId(1), "Lead", 3);
    lead.route = Route::single(OUT);
    let mut pad = Track::new(PAD, "Pad", 3);
    pad.route = Route::single(OUT);
    let mut definitions = qtable_engine::model::Definitions::default();
    let device = pad.first_surface_mut_or_insert(&mut definitions, || DeviceId(7));
    let mut cutoff = ParameterDef {
        key: EntryKey("cutoff".into()),
        name: "cutoff".into(),
        path: OscAddress::Relative("/cutoff".into()),
        fields: vec![FieldDef::new(FieldKey("f".into()), FieldType::Float, true)],
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    };
    cutoff.fields[0].control = Control::Dial;
    let mut mute = cutoff.clone();
    mute.key = EntryKey("mute".into());
    mute.name = "mute".into();
    mute.fields[0].control = Control::Toggle;
    device.into_definition().parameters.extend([cutoff, mute]);
    let hit = pad.hit(
        &mut definitions,
        BeatTime::ZERO,
        OscAddress::Relative("/hit".into()),
        vec![],
        || DeviceId(7),
    );
    pad.slots[2].clip =
        Some(Clip::new(ClipId(5), "", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap());
    let project = Project {
        tracks: vec![lead, pad],
        outputs: vec![Track::new_output(OUT, "Rig", "127.0.0.1", 9000)],
        definitions,
        ..Project::default()
    };
    (project, hit.definition.event().unwrap().clone())
}

fn parameter(key: &str) -> Source {
    ParameterRef {
        track: PAD,
        device: DeviceRef::Chain(DeviceId(7)),
        key: qtable_engine::model::ParameterKey(key.into()),
    }
    .source()
}

fn name_on(project: &Project, strip: TrackId, source: Source) -> String {
    Namer::for_strip(project, strip).name(source)
}

#[test]
fn a_track_strip_names_the_control_by_its_kind_and_the_parameter_as_the_device_shows_it() {
    let (project, _) = project();
    assert_eq!(name_on(&project, PAD, parameter("cutoff")), "Dial cutoff");
    assert_eq!(name_on(&project, PAD, parameter("mute")), "Toggle mute");
}

#[test]
fn a_control_over_all_the_arguments_names_them_and_several_controls_have_no_one_word() {
    let (mut project, _) = project();
    let mut named = |count: usize, joint: Option<(JointKind, usize)>| {
        let number = |i: usize| FieldDef::new(FieldKey(format!("n{i}")), FieldType::Float, true);
        let mut fields: Vec<_> = (0..count).map(number).collect();
        fields[0].joint = joint.map(|(kind, takes)| JointControl::new(kind, takes));
        let parameters = &mut project.definition_of_mut(DeviceId(7)).unwrap().parameters;
        parameters[0].fields = fields;
        name_on(&project, PAD, parameter("cutoff"))
    };
    let swatch = JointKind::Colour(ColourControl::new(ColourSize::Swatch));
    let picker = JointKind::Colour(ColourControl::new(ColourSize::Picker));
    assert_eq!(named(2, Some((JointKind::Xy, 2))), "XY cutoff");
    assert_eq!(named(2, Some((JointKind::Span, 2))), "Span cutoff");
    assert_eq!(named(3, Some((swatch, 3))), "Swatch cutoff");
    assert_eq!(named(4, Some((picker, 4))), "Picker cutoff");
    // One control each, or one that leaves some out.
    assert_eq!(named(2, None), "cutoff");
    assert_eq!(named(3, None), "cutoff");
    assert_eq!(named(3, Some((JointKind::Xy, 2))), "cutoff");
    // A colour in one argument, by the size of its control too.
    let parameters = &mut project.definition_of_mut(DeviceId(7)).unwrap().parameters;
    let colour = FieldDef::new(FieldKey("c".into()), FieldType::Colour, true);
    parameters[0].fields = vec![colour];
    assert_eq!(name_on(&project, PAD, parameter("cutoff")), "Swatch cutoff");
}

#[test]
fn a_pad_is_named_after_its_event_and_a_clip_by_its_name_or_else_its_slot() {
    let (mut project, hit) = project();
    assert_eq!(
        name_on(&project, PAD, Source::control(PAD, &hit)),
        "Pad /hit"
    );
    let clip = Source::clip(PAD, ClipId(5), 2);
    assert_eq!(
        name_on(&project, PAD, clip),
        "clip 3",
        "slot 2 is the third"
    );
    project.tracks[1].slots[2].clip.as_mut().unwrap().name = "Chords".into();
    assert_eq!(name_on(&project, PAD, clip), "clip Chords");
    // The clip is found by its id, so moving it to another slot changes the number, not the
    // identity.
    let moved = project.tracks[1].slots[2].clip.take();
    project.tracks[1].slots[0].clip = moved;
    project.tracks[1].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .name
        .clear();
    assert_eq!(name_on(&project, PAD, clip), "clip 1");
}

#[test]
fn a_clip_with_no_name_is_named_by_its_first_message() {
    use qtable_engine::model::{Lane, MessageKey, MessageLane};
    let (mut project, _) = project();
    let clip = Source::clip(PAD, ClipId(5), 2);
    let typed = MessageLane::parse(MessageKey("m1".into()), "/trig/gain 0 1 2000").unwrap();
    let held = project.tracks[1].slots[2].clip.as_mut().unwrap();
    held.lanes.push(Lane::Message(typed));
    assert_eq!(name_on(&project, PAD, clip), "clip /trig/gain 0 1 2000");
    project.tracks[1].slots[2].clip.as_mut().unwrap().name = "Intro".into();
    assert_eq!(name_on(&project, PAD, clip), "clip Intro");
}

#[test]
fn an_output_main_or_group_leads_with_the_track_and_its_number() {
    let (project, hit) = project();
    assert_eq!(
        name_on(&project, OUT, parameter("cutoff")),
        "2 Pad \u{b7} Dial cutoff"
    );
    assert_eq!(
        name_on(&project, project.main.id, Source::control(PAD, &hit)),
        "2 Pad \u{b7} Pad /hit"
    );
    assert_eq!(
        name_on(&project, OUT, Source::clip(PAD, ClipId(5), 2)),
        "2 Pad \u{b7} clip 3"
    );
    // A track's own strip needs no track first.
    assert_eq!(name_on(&project, PAD, parameter("cutoff")), "Dial cutoff");
}

/// Pad also holds a Particles device 9, named as the Add menu names it.
fn with_particles(project: &mut Project) -> DeviceId {
    let device = DeviceId(9);
    // A generator sits ahead of the Surface. Start and End are declared once their templates
    // exist.
    let mut particles = qtable_engine::model::ParticlesDevice::default();
    particles.settings.start = Some(particles.settings.update.clone());
    particles.settings.end = Some(particles.settings.update.clone());
    project.tracks[1].devices.insert(
        0,
        qtable_engine::model::Device::new(
            device,
            qtable_engine::model::DeviceKind::Particles(Box::new(particles)),
        ),
    );
    device
}

#[test]
fn a_generators_stream_reads_as_its_device_and_the_output_it_declares() {
    let (mut project, _) = project();
    let device = with_particles(&mut project);
    let stream = |key: &str| Source::generator(PAD, device, key);
    assert_eq!(
        name_on(&project, PAD, stream("update")),
        "Particles \u{b7} Update"
    );
    assert_eq!(
        name_on(&project, PAD, stream("start")),
        "Particles \u{b7} Start"
    );
    assert_eq!(
        name_on(&project, PAD, stream("end")),
        "Particles \u{b7} End"
    );
    // An Output, Main or Group leads with the track, as for any source.
    assert_eq!(
        name_on(&project, OUT, stream("update")),
        "2 Pad \u{b7} Particles \u{b7} Update"
    );
    // The device's own name, as the user gave it.
    project.tracks[1].devices[0].name = "Swarm".into();
    assert_eq!(
        name_on(&project, PAD, stream("update")),
        "Swarm \u{b7} Update"
    );
}

#[test]
fn a_stream_whose_device_or_output_has_gone_reads_gone() {
    let (mut project, _) = project();
    let device = with_particles(&mut project);
    let namer = |project: &Project, source| Namer::for_strip(project, PAD).exists(source);
    assert!(namer(&project, Source::generator(PAD, device, "update")));
    assert!(!namer(&project, Source::generator(PAD, device, "nope")));
    assert_eq!(
        name_on(&project, PAD, Source::generator(PAD, device, "nope")),
        GONE
    );
    project.tracks[1].devices.remove(0);
    assert_eq!(
        name_on(&project, PAD, Source::generator(PAD, device, "update")),
        GONE
    );
}

#[test]
fn an_outputs_own_send_reads_as_the_output() {
    let (project, _) = project();
    assert_eq!(name_on(&project, OUT, Source::Output(OUT)), "Rig");
    assert_eq!(name_on(&project, PAD, Source::Output(OUT)), "Rig");
}

#[test]
fn a_source_gone_since_the_send_reads_gone_never_an_id() {
    let (mut project, hit) = project();
    let sources = [
        parameter("cutoff"),
        Source::control(PAD, &hit),
        Source::clip(PAD, ClipId(5), 2),
    ];
    // A control, an event or a clip that was never there.
    assert_eq!(name_on(&project, PAD, parameter("gone-key")), GONE);
    assert_eq!(
        name_on(&project, PAD, Source::clip(PAD, ClipId(99), 2)),
        GONE
    );
    assert_eq!(name_on(&project, OUT, Source::Output(TrackId(404))), GONE);
    // The track goes, and everything it sent reads gone, on any strip.
    project.tracks.remove(1);
    for source in sources {
        for strip in [OUT, project.main.id, TrackId(1)] {
            assert_eq!(name_on(&project, strip, source), GONE, "{source:?}");
        }
    }
}

#[test]
fn a_renamed_parameter_reads_by_its_new_name_with_no_other_change() {
    let (mut project, _) = project();
    let source = parameter("cutoff");
    project.definition_of_mut(DeviceId(7)).unwrap().parameters[0].name = "brightness".into();
    assert_eq!(name_on(&project, PAD, source), "Dial brightness");
}

/// The set tells what moves a parameter. The source is the control's either way, and a click still goes to it.
#[test]
fn a_parameter_that_an_lfo_moves_names_the_lfo() {
    use qtable_engine::edit::{ModulationEdit, ProjectEdit};
    use qtable_engine::engine::{Command, Engine};
    use qtable_engine::model::{FieldRef, NewDevice, ParameterKey};
    let (mut project, _) = project();
    project
        .tracks
        .iter_mut()
        .for_each(|track| track.slots.clear());
    let mut engine = Engine::new(project).unwrap();
    let run = |engine: &mut Engine, edit| engine.execute(Command::Edit(edit)).unwrap();
    let lfo = |engine: &mut Engine| {
        let (track, kind, at) = (TrackId(1), NewDevice::Lfo, None);
        run(engine, ProjectEdit::AddDevice { track, kind, at });
        let device = engine.project().track(track).unwrap().devices.last();
        let device = device.unwrap().id;
        let name = "LFO".to_owned();
        run(engine, ProjectEdit::RenameDevice { device, name });
        let target = FieldRef {
            parameter: ParameterRef {
                track: PAD,
                device: DeviceRef::Chain(DeviceId(7)),
                key: ParameterKey("cutoff".into()),
            },
            field: FieldKey("f".into()),
        };
        let edit = ModulationEdit::AddRow(target);
        run(engine, ProjectEdit::EditModulation { device, edit });
        device
    };
    let name = |engine: &Engine, strip, key| name_on(engine.project(), strip, parameter(key));
    let first = lfo(&mut engine);
    let device = engine.project().track(PAD).unwrap().devices[0].name.clone();
    let moved = format!("LFO \u{2192} {device} \u{b7} cutoff");
    assert_eq!(name(&engine, PAD, "cutoff"), moved);
    assert_eq!(name(&engine, PAD, "mute"), "Toggle mute");
    // Naming either goes through the device's parameters once.
    for key in ["cutoff", "mute"] {
        LOOKED_UP.set(0);
        name(&engine, PAD, key);
        assert_eq!(LOOKED_UP.get(), 1, "{key}");
    }
    // An Output, Main or Group says the control's track.
    let far = format!("LFO \u{2192} 2 Pad \u{b7} {device} \u{b7} cutoff");
    assert_eq!(name(&engine, OUT, "cutoff"), far);
    assert!(Namer::for_strip(engine.project(), PAD).exists(parameter("cutoff")));
    let second = lfo(&mut engine);
    // Two of one name are told apart here as in every other list.
    let both = format!("LFO (cutoff) + 1 more \u{2192} {device} \u{b7} cutoff");
    assert_eq!(name(&engine, PAD, "cutoff"), both);
    // A row that is off doesn't name it, and neither does an LFO that is.
    let row = &engine.project().device(first).unwrap().1.kind.modulation()[0];
    let edit = ModulationEdit::SetRow {
        row: row.id,
        polarity: row.polarity,
        curve: row.curve,
        on: false,
    };
    let device = first;
    run(&mut engine, ProjectEdit::EditModulation { device, edit });
    let other = moved.replace("LFO", "LFO 2 (cutoff)");
    assert_eq!(name(&engine, PAD, "cutoff"), other);
    let (devices, active) = (vec![second], false);
    run(
        &mut engine,
        ProjectEdit::SetDevicesActive { devices, active },
    );
    assert_eq!(name(&engine, PAD, "cutoff"), "Dial cutoff");
}
