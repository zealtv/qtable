//! Where the face's modules stand: two rows of cells under headings, worked out from the definition
//! alone, so that no value, selection or drag moves one (decided 2026-12-23).
//!
//! A module's size follows what it holds. Modules go in the definition's order, each to the row that is
//! filled least far, so they read column by column with the top row first. No cell is left empty: where
//! the rows would end unevenly, `place` lets a module take both, one that gains by it if there is one.
use super::groups::{self, Group};
use crate::style::detail;
use qtable_engine::model::{
    ColourSize, Control as Kind, FieldDef, JointControl, JointKind, SurfaceView,
};

/// The rows of modules.
pub(super) const ROWS: usize = 2;

/// One module's owner: an event or a parameter, by its place in the definition's list, or a variable, by
/// its place in the Surface's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Cell {
    Entry { parameter: bool, index: usize },
    Variable(usize),
}

/// What a module needs, before it is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Shape {
    /// How many columns. More than two only for one that takes both rows.
    pub columns: usize,
    /// Both rows, for its own content.
    pub full: bool,
    /// How little it gains by taking both rows where one would do: 0 gains the most.
    pub loss: u32,
}

/// The cells a module stands on, counted from its section's first column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Place {
    pub column: usize,
    pub row: usize,
    pub columns: usize,
    pub rows: usize,
}

impl Place {
    pub(super) fn size(&self) -> iced::Size {
        iced::Size::new(span(self.columns), height(self.rows))
    }
}

/// The width of `columns` neighbouring columns, the gaps between them included.
pub(super) fn span(columns: usize) -> f32 {
    let gaps = columns.saturating_sub(1) as f32;
    columns as f32 * detail::DEVICE_CELL_WIDTH + gaps * detail::CONTROL_GAP
}

/// The height of a module that takes `rows` rows.
pub(super) const fn height(rows: usize) -> f32 {
    rows as f32 * super::collapsed::KEY_HEIGHT + (rows - 1) as f32 * detail::CONTROL_GAP
}

/// Places `shapes` in order with no empty cell. As few as can be take both rows without needing them; of
/// those choices the one with the least loss, and then the earliest.
pub(super) fn place(shapes: &[Shape]) -> Vec<Place> {
    /// How far the top row reaches past the bottom one, counted from here: two columns either way.
    const LEVEL: usize = 2;
    /// More than any module's loss.
    const STRETCH: u32 = 16;
    #[derive(Clone, Copy)]
    struct Step {
        /// The loss so far, and the places of the stretched modules, added up.
        cost: (u32, usize),
        from: usize,
        both: bool,
    }
    type Leads = [Option<Step>; 2 * LEVEL + 1];
    let start = Step {
        cost: (0, 0),
        from: LEVEL,
        both: false,
    };
    let mut steps: Vec<Leads> = vec![[None; 2 * LEVEL + 1]];
    steps[0][LEVEL] = Some(start);
    for (index, shape) in shapes.iter().enumerate() {
        let mut next: Leads = Default::default();
        let mut offer = |to: usize, step: Step| {
            if next[to].is_none_or(|known| step.cost < known.cost) {
                next[to] = Some(step);
            }
        };
        let width = shape.columns;
        for (from, step) in steps[index].iter().enumerate() {
            let Some(Step { cost, .. }) = *step else {
                continue;
            };
            if !shape.full {
                let to = if from <= LEVEL {
                    from + width
                } else {
                    from - width
                };
                let both = false;
                offer(to, Step { cost, from, both });
            }
            if from == LEVEL {
                let (loss, places) = cost;
                let cost = if shape.full {
                    cost
                } else {
                    (loss + STRETCH + shape.loss, places + index)
                };
                let both = true;
                offer(LEVEL, Step { cost, from, both });
            }
        }
        steps.push(next);
    }
    // Every module taking both rows is always one way to end level.
    let mut lead = LEVEL;
    let mut both: Vec<bool> = steps[1..]
        .iter()
        .rev()
        .map_while(|leads| {
            let step = leads[lead]?;
            lead = step.from;
            Some(step.both)
        })
        .collect();
    both.reverse();
    let mut ends = [0; ROWS];
    let places = shapes.iter().zip(both).map(|(shape, both)| {
        let columns = shape.columns;
        let row = usize::from(ends[0] > ends[1]);
        let column = ends[row];
        let rows = if both { ROWS } else { 1 };
        for end in &mut ends[row..row + rows] {
            *end += columns;
        }
        Place {
            column,
            row,
            columns,
            rows,
        }
    });
    places.collect()
}

/// How many places an argument's control takes in a row: a Text has room for two.
pub(super) fn places(field: &FieldDef) -> usize {
    match field.control {
        _ if !field.has_control() => 0,
        Kind::Text => 2,
        _ => 1,
    }
}

/// How many columns a joint control takes on the face.
pub(super) fn joint_columns(kind: JointKind) -> usize {
    match kind {
        JointKind::Xy | JointKind::Colour(_) | JointKind::Span => 1,
    }
}

/// Whether a joint control needs both rows of its columns: all but a colour's swatch and a span.
fn joint_full(kind: JointKind) -> bool {
    match kind {
        JointKind::Xy => true,
        JointKind::Span => false,
        JointKind::Colour(colour) => colour.size == ColourSize::Picker,
    }
}

/// The arguments with a control of their own on the face: those no joint control takes.
pub(super) fn alone(fields: &[FieldDef]) -> Vec<usize> {
    (0..fields.len())
        .filter(|&at| fields[at].has_control() && JointControl::taking(fields, at).is_none())
        .collect()
}

/// The columns beside a parameter's joint controls, for the arguments none of them takes.
pub(super) fn beside(fields: &[FieldDef]) -> usize {
    let taken: usize = alone(fields).iter().map(|&at| places(&fields[at])).sum();
    match taken {
        0 => 0,
        1..=4 => 1,
        _ => 2,
    }
}

/// An entry's shape, from the arguments it has on the face.
fn shape(fields: &[FieldDef], parameter: bool) -> Shape {
    let joint: usize = JointControl::all(fields)
        .map(|(_, joint)| joint_columns(joint.kind))
        .sum();
    if joint > 0 {
        // One row holds two controls beside a swatch, each under its label.
        let others: usize = alone(fields).iter().map(|&at| places(&fields[at])).sum();
        let columns = joint + beside(fields);
        let full = others > 2
            || columns > 2
            || JointControl::all(fields).any(|(_, joint)| joint_full(joint.kind));
        return Shape {
            columns,
            full,
            // A swatch in both rows is a larger bar and little more, and so is a span.
            loss: if full { 0 } else { 6 },
        };
    }
    let taken: usize = fields.iter().map(places).sum();
    let (wide, full) = if parameter {
        (taken > 2, taken > 4)
    } else {
        (taken > 1, taken > 2)
    };
    // Lone controls first, by how much a larger one gives a hand; then what fills the room at all.
    let loss = match (FieldDef::only_control(fields), parameter) {
        (Some(only), true) => match fields[only].control {
            Kind::Dial => 0,
            Kind::Enum => 1,
            Kind::Slider => 3,
            Kind::Toggle => 4,
            Kind::NumberBox | Kind::Text | Kind::Colour => 9,
        },
        (None, false) if taken == 0 => 2,
        (_, false) => 5,
        (None, true) if taken > 0 => 7,
        (None, true) => 9,
    };
    Shape {
        columns: 1 + usize::from(wide),
        full,
        loss,
    }
}

/// A module and where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Module {
    pub cell: Cell,
    /// Its group, among its section's.
    pub group: usize,
    pub place: Place,
}

/// A heading and the modules under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Section {
    pub heading: String,
    /// The segments of each group under this heading, for short titles; none where the face has EVENTS and
    /// PARAMETERS.
    pub groups: Vec<Vec<String>>,
    /// Its first column on the face, and how many it has.
    pub column: usize,
    pub columns: usize,
    pub modules: Vec<Module>,
}

impl Section {
    /// Whether the module at `index` stands right under the one before it.
    pub(super) fn under_the_last(&self, index: usize) -> bool {
        let place = self.modules[index].place;
        let last = index.checked_sub(1).map(|last| self.modules[last].place);
        place.row > 0 && last.is_some_and(|last| last.column == place.column)
    }
}

/// The face's sections, left to right, each starting a new column. The variables lead. A Surface whose
/// entries share one parent has EVENTS and PARAMETERS; otherwise the entries stand under the headings
/// of their addresses, an address's events before its parameters.
pub(super) fn sections(surface: SurfaceView<'_>) -> Vec<Section> {
    let mut sections = Vec::new();
    let mut column = 0;
    let mut push = |heading: String, groups: Vec<Vec<String>>, cells: Vec<(Cell, usize, Shape)>| {
        let shapes: Vec<Shape> = cells.iter().map(|(_, _, shape)| *shape).collect();
        let modules: Vec<Module> = cells
            .into_iter()
            .zip(place(&shapes))
            .map(|((cell, group, _), place)| Module { cell, group, place })
            .collect();
        let ends = modules.iter().map(|m| m.place.column + m.place.columns);
        let columns = ends.max().unwrap_or(0);
        sections.push(Section {
            heading,
            groups,
            column,
            columns,
            modules,
        });
        column += columns;
    };
    let variables = surface.variables().len();
    if variables > 0 {
        // The last of an odd count takes both rows.
        let cells = (0..variables).map(|index| {
            let shape = Shape {
                columns: 1,
                full: variables % ROWS == 1 && index + 1 == variables,
                loss: 0,
            };
            (Cell::Variable(index), 0, shape)
        });
        let heading = if variables == 1 {
            "VARIABLE"
        } else {
            "VARIABLES"
        };
        push(heading.into(), Vec::new(), cells.collect());
    }
    let entry = |parameter: bool, index: usize, group: usize| {
        let fields = if parameter {
            &surface.parameters()[index].fields
        } else {
            &surface.events()[index].fields
        };
        let cell = Cell::Entry { parameter, index };
        (cell, group, shape(fields, parameter))
    };
    let Some(groups) = groups::derive(surface) else {
        let kinds = [
            ("EVENTS", false, surface.events().len()),
            ("PARAMETERS", true, surface.parameters().len()),
        ];
        for (heading, parameter, count) in kinds.into_iter().filter(|(_, _, count)| *count > 0) {
            let cells = (0..count).map(|index| entry(parameter, index, 0));
            push(heading.into(), Vec::new(), cells.collect());
        }
        return sections;
    };
    for joined in groups::joined(groups) {
        let headings: Vec<&str> = joined.iter().map(|g| g.heading.as_str()).collect();
        let heading = headings.join(" · ");
        let cells = joined.iter().enumerate().flat_map(|(at, group)| {
            let events = group
                .events
                .iter()
                .map(move |&index| entry(false, index, at));
            let parameters = group.parameters.iter();
            events.chain(parameters.map(move |&index| entry(true, index, at)))
        });
        let cells = cells.collect();
        let segments = joined.into_iter().map(|g: Group| g.segments).collect();
        push(heading, segments, cells);
    }
    sections
}

/// How many columns the face has; none for an empty one.
pub(super) fn columns(sections: &[Section]) -> usize {
    sections.last().map_or(0, |last| last.column + last.columns)
}

/// The controls of the arguments at `positions` among `fields`, in rows of `per` places. A Text that
/// doesn't fit what a row has left starts the next.
pub(super) fn rows(fields: &[FieldDef], positions: &[usize], per: usize) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut left = 0;
    for &position in positions {
        let taken = places(&fields[position]).min(per);
        if taken == 0 {
            continue;
        }
        if taken > left {
            rows.push(Vec::new());
            left = per;
        }
        left -= taken;
        rows.last_mut().expect("a row was started").push(position);
    }
    rows
}

#[cfg(test)]
#[path = "grid_tests.rs"]
mod tests;
