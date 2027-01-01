//! What the Info View says of a moved control.
use super::*;
use crate::info::{EntryRef, Id, Subject};

/// The Info View's lines about what moves the control called `name`.
fn info(face: &mut Face, name: &str) -> Vec<String> {
    let field = face.control(name);
    let entry = EntryRef::Parameter(field.parameter.clone());
    let subject = Subject::SurfaceField(entry, field.field);
    let app = &mut face.window.app;
    app.info.show(Id::SurfaceParameter, subject);
    crate::info::moved_lines(app)
}

#[test]
fn the_info_view_says_what_moves_a_control_how_far_and_where_it_is() {
    let mut face = every_kind();
    face.play(true);
    let app = &face.window.app;
    let at = |field: &FieldRef| {
        let spec = app.project().field(field).unwrap().spec.into_owned();
        spec.format(now(app, field).unwrap())
    };
    let row = |field: &FieldRef| {
        let held = held(app, field).remove(0);
        crate::modulation_names::depth(held.row, held.depth)
    };
    let [speed, x, y] = ["Speed", "Beam X", "Beam Y"].map(|name| face.control(name));
    let line = |moved, field| format!("{moved} LFO, {}. Now {}.", row(field), at(field));
    let (one, two) = (
        line("Moved by", &speed),
        [line("X is moved by", &x), line("Y is moved by", &y)],
    );
    assert_eq!(info(&mut face, "Speed"), [one]);
    // Either half of a pad tells of both.
    assert_eq!(info(&mut face, "Beam X"), two);
    assert_eq!(info(&mut face, "Beam Y"), two);
    assert_eq!(info(&mut face, "Plain"), [""; 0]);
    // The panel shows them.
    let line = info(&mut face, "Speed").remove(0);
    let app = &face.window.app;
    let panel = crate::info::view(
        app.theme,
        &app.info,
        app.project(),
        &[],
        std::slice::from_ref(&line),
        &Default::default(),
        &Default::default(),
    );
    let said = crate::inspector::hit_path::tests::texts(panel, 400.0);
    assert!(said.contains(&line), "{line} in {said:?}");

    face.switch_off();
    let off = info(&mut face, "Speed").remove(0);
    assert!(off.ends_with(", when it is on."), "{off}");
}
