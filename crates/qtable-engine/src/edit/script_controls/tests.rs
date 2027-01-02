use super::*;
use crate::edit::{self, DefinitionEdit, ProjectEdit, SurfaceEdit};

const TEXT: &str = "\
control cutoff 0.25
control busy 70 0..100
control double off
control shape saw, sine, square
control step 1, 2, 4
control pos 0.5 0.25
x... /kick";

fn lines(text: &str) -> Vec<ControlLine> {
    let program = crate::script::read(text).unwrap_or_else(|wrong| panic!("{wrong:?}"));
    program.controls().to_vec()
}

fn project() -> Project {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Kit", 0));
    project
}

fn apply(project: &mut Project, edit: ProjectEdit) -> Result<EditReport, ModelError> {
    edit::apply(project, edit)
}

fn add_to(project: &mut Project, text: &str) -> Result<EditReport, ModelError> {
    let (track, controls) = (TrackId(1), lines(text));
    apply(project, ProjectEdit::AddControls { track, controls })
}

fn parameters(project: &Project) -> Vec<ParameterDef> {
    let track = project.track(TrackId(1)).unwrap();
    let surface = track.surfaces(&project.definitions).next().unwrap();
    surface.parameters().to_vec()
}

#[test]
fn a_track_with_no_surface_gets_one_with_every_kind() {
    let mut project = project();
    add_to(&mut project, TEXT).unwrap();
    project.validate().unwrap();
    assert_eq!(project.tracks[0].devices.len(), 1);
    let made = parameters(&project);
    let names: Vec<_> = made.iter().map(|made| made.key.0.as_str()).collect();
    assert_eq!(names, ["cutoff", "busy", "double", "shape", "step", "pos"]);
    for made in &made {
        assert_eq!(made.send_mode, SendMode::Off);
        assert_eq!(made.display_name(), made.key.0);
    }
    let field = |at: usize| &made[at].fields[0];
    assert_eq!(field(0).range, Some([0.0, 1.0]));
    assert_eq!(field(0).default, OscArgument::Float(0.25));
    assert_eq!(field(1).range, Some([0.0, 100.0]));
    assert_eq!(field(1).default, OscArgument::Int(70));
    assert_eq!(field(2).control, Control::Toggle);
    assert_eq!(field(2).default, OscArgument::Bool(false));
    let labels = |at: usize| -> Vec<_> {
        let options = field(at).options.iter();
        options.map(|option| option.label.clone()).collect()
    };
    assert_eq!(labels(3), ["saw", "sine", "square"]);
    assert_eq!(field(3).default, OscArgument::String("saw".into()));
    assert_eq!(labels(4), ["1", "2", "4"]);
    let pos = &made[5];
    assert_eq!(pos.fields.len(), 2);
    assert!(pos.fields[0].joint.is_some());
    assert_eq!(pos.fields[1].default, OscArgument::Float(0.25));
}

#[test]
fn a_script_reads_each_by_its_name_at_its_default() {
    let mut project = project();
    add_to(&mut project, TEXT).unwrap();
    let track = project.track(TrackId(1)).unwrap();
    for read in [
        "cutoff", "busy", "double", "shape", "step", "pos.x", "pos.y",
    ] {
        let expression = format!("surface.{read}");
        let parsed = Expression::parse(&expression, Place::Argument).unwrap();
        let reference = &parsed.references()[0];
        let found = track.resolve_read(&project.definitions, reference);
        assert!(found.is_ok(), "{read}");
    }
    let surface = track.surfaces(&project.definitions).next().unwrap();
    let values = &surface.instance.values;
    let held = values.entry(&EntryKey("busy".into()));
    assert!(format!("{held:?}").contains("70"), "{held:?}");
}

#[test]
fn what_is_there_stays_and_only_the_rest_is_made() {
    let mut project = project();
    add_to(&mut project, "control busy 0.5").unwrap();
    let before = parameters(&project);
    add_to(&mut project, TEXT).unwrap();
    let after = parameters(&project);
    assert_eq!(after[0], before[0], "another range, and it stays");
    assert_eq!(after.len(), 6);
    assert!(add_to(&mut project, TEXT).is_err(), "nothing is missing");
    assert_eq!(parameters(&project), after);
}

#[test]
fn one_on_a_later_surface_is_there_and_the_first_takes_the_rest() {
    let mut project = project();
    let (track, kind) = (TrackId(1), NewDevice::Surface);
    add_to(&mut project, "control busy 0.5").unwrap();
    let at = Some(ChainGap::Before(project.tracks[0].devices[0].id));
    apply(&mut project, ProjectEdit::AddDevice { track, kind, at }).unwrap();
    add_to(&mut project, "control busy 0.5\ncontrol tone 0.5").unwrap();
    let names: Vec<_> = parameters(&project)
        .into_iter()
        .map(|made| made.key.0)
        .collect();
    assert_eq!(names, ["tone"]);
}

#[test]
fn surfaces_that_share_the_definition_all_have_it() {
    let mut project = project();
    add_to(&mut project, "control busy 0.5").unwrap();
    project.tracks.push(Track::new(TrackId(2), "Twin", 0));
    let (track, kind) = (TrackId(2), NewDevice::Surface);
    apply(
        &mut project,
        ProjectEdit::AddDevice {
            track,
            kind,
            at: None,
        },
    )
    .unwrap();
    let first = project.tracks[0].devices[0].id;
    let id = project.surface_view(first).unwrap().instance.definition;
    let twin = project.tracks[1].devices[0].id;
    let edit = SurfaceEdit::UseDefinition(id);
    apply(
        &mut project,
        ProjectEdit::EditSurface { device: twin, edit },
    )
    .unwrap();
    let report = add_to(&mut project, "control tone 0.5").unwrap();
    assert_eq!(report.shared_definition_users, 2);
    project.validate().unwrap();
}

#[test]
fn an_event_of_that_name_is_in_the_way() {
    let mut project = project();
    add_to(&mut project, "control busy 0.5").unwrap();
    let device = project.tracks[0].devices[0].id;
    let edit = DefinitionEdit::AddEvent {
        path: OscAddress::Relative("/tone".into()),
        name: String::new(),
    };
    let edit = ProjectEdit::edit_definition_of(&project, device, edit).unwrap();
    apply(&mut project, edit).unwrap();
    let before = project.clone();
    let refused = add_to(&mut project, "control tone 0.5\ncontrol more 0.5").unwrap_err();
    assert!(refused.0.contains("tone is an event on"), "{}", refused.0);
    assert_eq!(project, before);
}
