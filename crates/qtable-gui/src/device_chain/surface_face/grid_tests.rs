use super::*;
use qtable_engine::model::{
    ColourControl, DefinitionData, DefinitionId, Definitions, Device, DeviceId, DeviceKind,
    EntryKey, EventDef, FieldKey, FieldType, OscAddress, ParameterDef, SendMode, SurfaceDevice,
};

const ONE: Shape = shape_of(false, false, 9);
const WIDE: Shape = shape_of(true, false, 5);
const TALL: Shape = shape_of(false, true, 0);
const LARGE: Shape = shape_of(true, true, 0);
const DIAL: Shape = shape_of(false, false, 0);

const fn shape_of(wide: bool, full: bool, loss: u32) -> Shape {
    let columns = 1 + wide as usize;
    Shape {
        columns,
        full,
        loss,
    }
}

/// Every order of up to `most` of `shapes`.
fn orders(shapes: &[Shape], most: usize) -> Vec<Vec<Shape>> {
    let mut all = vec![Vec::new()];
    let mut last = all.clone();
    for _ in 0..most {
        let longer = last.iter().flat_map(|order| {
            let with = |shape: &Shape| [order.as_slice(), &[*shape]].concat();
            shapes.iter().map(with).collect::<Vec<_>>()
        });
        last = longer.collect();
        all.extend(last.iter().cloned());
    }
    all
}

#[test]
fn every_order_of_shapes_fills_its_columns_and_reads_in_order() {
    let all = orders(&[ONE, WIDE, TALL, LARGE, DIAL], 6);
    assert_eq!(all.len(), 19_531);
    for shapes in all {
        let places = place(&shapes);
        assert_eq!(places.len(), shapes.len());
        let columns = places.iter().map(|p| p.column + p.columns).max();
        let mut cells = vec![[0; ROWS]; columns.unwrap_or(0)];
        for (place, shape) in places.iter().zip(&shapes) {
            assert_eq!(place.columns, shape.columns);
            assert!(place.rows == ROWS || !shape.full, "{shapes:?}");
            for column in &mut cells[place.column..place.column + place.columns] {
                for cell in &mut column[place.row..place.row + place.rows] {
                    *cell += 1;
                }
            }
        }
        assert!(cells.iter().flatten().all(|n| *n == 1), "{places:?}");
        let at: Vec<_> = places.iter().map(|p| (p.column, p.row)).collect();
        assert!(
            at.is_sorted(),
            "column by column, the top row first: {at:?}"
        );
    }
}

/// The places of the modules that take both rows without needing them.
fn stretched(shapes: &[Shape]) -> Vec<usize> {
    let places = place(shapes);
    let both = places.iter().zip(shapes).enumerate();
    both.filter(|(_, (place, shape))| place.rows == ROWS && !shape.full)
        .map(|(at, _)| at)
        .collect()
}

/// Whether the modules in `both` (a bit each) taking both rows, and no others, leaves no empty cell.
fn fills(shapes: &[Shape], both: usize) -> bool {
    let mut ends = [0; ROWS];
    for (at, shape) in shapes.iter().enumerate() {
        let columns = shape.columns;
        if both & (1 << at) != 0 {
            if ends[0] != ends[1] {
                return false;
            }
            ends = [ends[0] + columns; ROWS];
        } else {
            ends[usize::from(ends[0] > ends[1])] += columns;
        }
    }
    ends[0] == ends[1]
}

#[test]
fn no_more_modules_than_need_be_take_both_rows() {
    let free = shape_of(true, false, 0);
    for shapes in orders(&[ONE, WIDE, DIAL, free], 6) {
        let ways = (0..1usize << shapes.len()).filter(|both| fills(&shapes, *both));
        let fewest = ways.map(usize::count_ones).min();
        let taken = stretched(&shapes).len() as u32;
        assert_eq!(Some(taken), fewest, "{shapes:?}");
    }
}

#[test]
fn an_odd_count_gives_both_rows_to_the_one_that_gains_most() {
    assert_eq!(stretched(&[ONE, ONE]), []);
    assert_eq!(stretched(&[ONE]), [0]);
    assert_eq!(stretched(&[ONE, ONE, DIAL]), [2]);
    // The first of equals.
    assert_eq!(stretched(&[DIAL, DIAL, DIAL]), [0]);
    let toggle = shape_of(false, false, 4);
    let slider = shape_of(false, false, 3);
    assert_eq!(stretched(&[toggle, toggle, slider, toggle, toggle]), [2]);
    // Only one that begins a column can, and the order stands before the gain.
    assert_eq!(stretched(&[ONE, DIAL, toggle]), [2]);
}

#[test]
fn a_wide_module_leaves_no_hole_under_it() {
    // Two small ones, or another wide one, stand under it; alone it takes both rows.
    assert_eq!(stretched(&[WIDE, ONE, ONE]), []);
    assert_eq!(stretched(&[WIDE, WIDE]), []);
    assert_eq!(stretched(&[ONE, WIDE, ONE]), []);
    assert_eq!(stretched(&[WIDE]), [0]);
    assert_eq!(stretched(&[WIDE, ONE]), [0, 1]);
}

fn field(name: &str, control: Kind, parameter: bool) -> FieldDef {
    let value_type = match control {
        Kind::Text => FieldType::String,
        _ => FieldType::Float,
    };
    let mut field = FieldDef::new(FieldKey(name.into()), value_type, parameter);
    field.name = name.into();
    field.control = control;
    field
}

fn fields(controls: &[Kind], parameter: bool) -> Vec<FieldDef> {
    let fields = controls.iter().enumerate();
    fields
        .map(|(n, control)| field(&format!("f{n}"), *control, parameter))
        .collect()
}

#[test]
fn a_module_is_as_large_as_what_it_holds() {
    use Kind::{NumberBox as N, Text as T};
    let size = |controls: &[Kind], parameter: bool| {
        let shape = shape(&fields(controls, parameter), parameter);
        (shape.columns > 1, shape.full)
    };
    let (one, wide, large) = ((false, false), (true, false), (true, true));
    let parameters: [(&[Kind], _); 8] = [
        (&[], one),
        (&[N], one),
        (&[T], one),
        (&[N, N], one),
        (&[T, N], wide),
        (&[N; 4], wide),
        (&[N; 5], large),
        (&[N; 12], large),
    ];
    for (controls, expected) in parameters {
        assert_eq!(size(controls, true), expected, "{controls:?}");
    }
    let events: [(&[Kind], _); 6] = [
        (&[], one),
        (&[N], one),
        (&[T], wide),
        (&[N, N], wide),
        (&[N; 3], large),
        (&[N; 9], large),
    ];
    for (controls, expected) in events {
        assert_eq!(size(controls, false), expected, "{controls:?}");
    }
}

#[test]
fn a_pad_takes_both_rows_and_the_other_arguments_a_column_beside_it() {
    use qtable_engine::model::JointKind;
    let size = |count: usize| {
        let mut fields = fields(&vec![Kind::NumberBox; count], true);
        fields[0].joint = Some(JointControl::new(JointKind::Xy, 2));
        let shape = shape(&fields, true);
        assert!(shape.full);
        (shape.columns, alone(&fields).len())
    };
    assert_eq!([2, 3, 6, 7].map(size), [(1, 0), (2, 1), (2, 4), (3, 5)]);
}

#[test]
fn a_swatch_takes_one_row_until_what_is_beside_it_needs_both() {
    let colour = |size, others: usize| {
        let mut all = fields(&vec![Kind::Slider; 3 + others], true);
        let kind = JointKind::Colour(ColourControl::new(size));
        all[0].joint = Some(JointControl::new(kind, 3));
        let Shape { columns, full, .. } = shape(&all, true);
        (columns, full)
    };
    let (swatch, picker) = (ColourSize::Swatch, ColourSize::Picker);
    let shapes = [0, 1, 2, 3, 5].map(|others| colour(swatch, others));
    let both = [(2, true), (3, true)];
    assert_eq!(
        shapes,
        [(1, false), (2, false), (2, false), both[0], both[1]]
    );
    assert_eq!(
        [colour(picker, 0), colour(picker, 1)],
        [(1, true), (2, true)]
    );
}

#[test]
fn a_lone_dial_gains_most_from_both_rows_then_a_list_a_pad_a_slider_and_a_key() {
    let loss = |controls: &[Kind], parameter| shape(&fields(controls, parameter), parameter).loss;
    let ranks = [
        loss(&[Kind::Dial], true),
        loss(&[Kind::Enum], true),
        loss(&[], false),
        loss(&[Kind::Slider], true),
        loss(&[Kind::Toggle], true),
        loss(&[Kind::NumberBox], false),
        loss(&[Kind::Dial, Kind::Dial], true),
        loss(&[Kind::NumberBox], true),
    ];
    assert!(ranks.is_sorted_by(|a, b| a < b), "{ranks:?}");
}

#[test]
fn controls_fill_rows_and_a_text_has_two_places() {
    use Kind::{NumberBox as N, Text as T};
    let rows_of = |controls: &[Kind], per| {
        let fields = fields(controls, true);
        rows(&fields, &alone(&fields), per)
    };
    assert_eq!(rows_of(&[N; 5], 4), [vec![0, 1, 2, 3], vec![4]]);
    assert_eq!(rows_of(&[T, N, N, N], 4), [vec![0, 1, 2], vec![3]]);
    assert_eq!(rows_of(&[N, T, N], 2), [vec![0], vec![1], vec![2]]);
    assert_eq!(rows_of(&[T, T], 1), [vec![0], vec![1]]);
    assert!(rows_of(&[], 4).is_empty());
}

/// The face's measures for a definition held bare, as a device using it would hold it.
fn measure<T>(definition: &DefinitionData, measure: impl FnOnce(SurfaceView<'_>) -> T) -> T {
    let mut definitions = Definitions::default();
    let id = definitions.add(definition.clone());
    let device = Device::new(DeviceId(1), DeviceKind::Surface(SurfaceDevice::new(id)));
    measure(device.surface_view(&definitions).unwrap())
}

fn event(path: &str, controls: &[Kind]) -> EventDef {
    EventDef {
        key: EntryKey(path.trim_start_matches('/').replace('/', "_")),
        name: String::new(),
        path: OscAddress::Absolute(path.into()),
        fields: fields(controls, false),
        description: String::new(),
        source: None,
        trigger_encoding: Default::default(),
    }
}

fn parameter(path: &str, control: Kind) -> ParameterDef {
    ParameterDef {
        key: EntryKey(path.trim_start_matches('/').replace('/', "_")),
        name: String::new(),
        path: OscAddress::Absolute(path.into()),
        fields: fields(&[control], true),
        send_mode: SendMode::default(),
        description: String::new(),
        source: None,
    }
}

/// bopOS `/all`'s shape (its tree as read on 2026-12-09): four nodes, `play` with five arguments.
fn all_nodes() -> DefinitionData {
    let mut definition = DefinitionData::new(DefinitionId(0), "bopOS");
    let number = Kind::NumberBox;
    definition.events = vec![
        event("/all/trig/play", &[number; 5]),
        event("/all/trig/stop", &[]),
        event("/all/tilt/start", &[number]),
        event("/all/tilt/stop", &[]),
        event("/all/bg/start", &[number]),
        event("/all/point/start", &[number; 2]),
    ];
    let paths = ["trig/gain", "tilt/gain", "tilt/slope", "tilt/angle"];
    let parameters = paths.iter().map(|p| format!("/all/{p}"));
    definition.parameters = parameters.map(|p| parameter(&p, Kind::Slider)).collect();
    definition
}

#[test]
fn each_heading_starts_a_column_and_neighbours_of_one_entry_share() {
    let found = measure(&all_nodes(), |surface| {
        let sections = sections(surface).into_iter();
        let found = sections.map(|s| (s.heading, s.column, s.columns, s.modules.len()));
        found.collect::<Vec<_>>()
    });
    let headings: Vec<_> = found
        .iter()
        .map(|(heading, column, columns, modules)| (heading.as_str(), *column, *columns, *modules))
        .collect();
    assert_eq!(
        headings,
        [
            // `play` on two columns and both rows, then `stop` over `gain`.
            ("TRIG", 0, 3, 3),
            // Five modules, one of them on both rows.
            ("TILT", 3, 3, 5),
            // One entry each: the start of `bg` over nothing would leave a hole, so both stretch.
            ("BG · POINT", 6, 3, 2),
        ]
    );
}

#[test]
fn a_surface_of_one_parent_keeps_events_and_parameters_in_columns_of_their_own() {
    let mut definition = DefinitionData::new(DefinitionId(0), "Flat");
    assert!(measure(&definition, |s| sections(s).is_empty()));
    definition.events = vec![event("/kick", &[])];
    definition.parameters = vec![parameter("/kick/level", Kind::Slider)];
    let found = measure(&definition, sections);
    let headings: Vec<_> = found
        .iter()
        .map(|s| (s.heading.as_str(), s.column))
        .collect();
    // Kinds rather than addresses, so an entry of each doesn't share a heading.
    assert_eq!(headings, [("EVENTS", 0), ("PARAMETERS", 1)]);
    let both = |s: &Section| s.modules[0].place.rows == ROWS;
    assert!(found.iter().all(both), "alone, each takes both rows");
    let definition_again = definition.clone();
    assert_eq!(measure(&definition_again, sections), found);
}

#[test]
fn a_module_knows_whether_it_stands_under_the_last() {
    let mut definition = DefinitionData::new(DefinitionId(0), "Flat");
    definition.events = (0..5).map(|n| event(&format!("/e{n}"), &[])).collect();
    let sections = measure(&definition, sections);
    let under: Vec<bool> = (0..5).map(|at| sections[0].under_the_last(at)).collect();
    // The first of five takes both rows.
    assert_eq!(under, [false, false, true, false, true]);
}
