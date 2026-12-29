//! A joint control: one control on the face that plays several numbers at once, and so takes a run
//! of neighbouring arguments of one parameter (decided 2026-12-28).
//!
//! The first argument of the run stores it (`FieldDef::joint`). Each argument it takes, the first
//! included, keeps its own Control stored beside it, so ending the joint control gives every one of
//! them its own back. Everything below the face stays per argument: sending, ranges, Threshold,
//! Send Mode, an override, `{surface.key}` and OSCQuery read the arguments and never this.
use super::*;
use std::ops::{Range, RangeInclusive};

/// The joint control an argument stores, and the arguments it takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointControl {
    pub kind: JointKind,
    pub takes: JointReach,
    /// What a press on an XY does; another kind has none to set, and leaves the default.
    #[serde(default, skip_serializing_if = "JointPress::is_jump")]
    pub press: JointPress,
    /// What letting go of an XY does, as `press`.
    #[serde(default, skip_serializing_if = "JointRelease::is_stay")]
    pub release: JointRelease,
    #[serde(default, skip_serializing_if = "JointLane::is_one")]
    pub lane: JointLane,
    /// A colour's; another kind has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub palette: Palette,
}

/// What a press on a joint control does. A new one jumps, as Live's X-Y pads were seen to in Live
/// 12.1.1 on 2026-12-28 (decided the same day); the set file leaves that out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum JointPress {
    /// The handle goes under the pointer at once.
    #[default]
    Jump,
    /// The handle stays where it is and moves by as much as the pointer does.
    Drag,
}

impl JointPress {
    pub const ALL: &'static [Self] = &[Self::Jump, Self::Drag];

    fn is_jump(&self) -> bool {
        *self == Self::Jump
    }
}

/// What letting go of a joint control does. The set file leaves Stay out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum JointRelease {
    /// The value stays where the hand left it.
    #[default]
    Stay,
    /// Each argument goes back to its default.
    Spring,
}

impl JointRelease {
    pub const ALL: &'static [Self] = &[Self::Stay, Self::Spring];

    fn is_stay(&self) -> bool {
        *self == Self::Stay
    }
}

/// The lanes a clip automates a joint control with: the control's Lane setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum JointLane {
    /// One lane for the control, on its first argument, whose points hold its whole value.
    #[default]
    One,
    /// An ordinary lane for each argument it takes.
    Each,
}

impl JointLane {
    pub const ALL: [Self; 2] = [Self::One, Self::Each];

    fn is_one(&self) -> bool {
        *self == Self::One
    }
}

/// The kinds of joint control. What a kind's value is made of decides which arguments can carry it
/// (`check`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JointKind {
    /// A pad: one place, X then Y.
    Xy,
    /// A colour: as three numbers or, with alpha, four, or in one argument that holds all of it.
    Colour(ColourControl),
    /// A window on one range, low then high: two numbers of one type and range, low never above high.
    Span,
}

/// Which arguments a joint control takes, from the one that stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JointReach {
    /// This many neighbouring arguments of the same parameter, the storing one first and counted.
    /// (An enum, so that a control over arguments at other addresses can be one more variant.)
    Arguments(usize),
}

impl JointKind {
    /// Every kind, each as a new one is, in a menu's order. A colour's two sizes are two choices.
    pub const ALL: &'static [Self] = &[
        Self::Xy,
        Self::Colour(ColourControl::new(ColourSize::Swatch)),
        Self::Colour(ColourControl::new(ColourSize::Picker)),
        Self::Span,
    ];

    /// The kind as messages and menus write it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Xy => "XY",
            Self::Colour(colour) => match colour.size {
                ColourSize::Swatch => "Swatch",
                ColourSize::Picker => "Picker",
            },
            Self::Span => "Span",
        }
    }

    /// What messages call the value a point of its lane holds.
    pub fn value_name(self) -> &'static str {
        match self {
            Self::Xy => "Place",
            Self::Colour(_) => "Colour",
            Self::Span => "Span",
        }
    }

    /// How a point of its lane may be passed through (`Breakpoint::way`).
    pub fn ways(self) -> &'static [Way] {
        match self {
            Self::Xy => &[Way::Plain, Way::Smooth],
            Self::Span => &[Way::Plain],
            Self::Colour(_) => &[Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong],
        }
    }

    /// Whether a point of this kind's lane holds what one of `other` does, however the two look or
    /// send it.
    pub fn holds_as(self, other: Self) -> bool {
        match (self, other) {
            (Self::Xy, Self::Xy)
            | (Self::Colour(_), Self::Colour(_))
            | (Self::Span, Self::Span) => true,
            (Self::Xy | Self::Colour(_) | Self::Span, _) => false,
        }
    }

    /// How many arguments a new one takes where it plays numbers. A colour's fourth is chosen as its Model.
    pub(crate) fn new_count(self) -> usize {
        match self {
            Self::Xy | Self::Span => 2,
            Self::Colour(_) => 3,
        }
    }

    /// What each of its numbers is called where it has no name.
    pub(crate) fn argument_names(self) -> &'static [&'static str] {
        match self {
            Self::Xy => &["x", "y"],
            Self::Span => &["low", "high"],
            Self::Colour(colour) => match colour.model {
                ColourModel::Rgb => &["red", "green", "blue"],
                ColourModel::Hsv => &["hue", "sat", "bri"],
            },
        }
    }

    /// How many arguments a new one lacks on the number at `first`, which choosing it there adds
    /// (accepted 2026-12-29). It takes that number, whatever its control, and the numbers right after it that
    /// have a Slider, Dial or Number box, for a Span those of its type. None where `first` is no number.
    pub fn lacks(self, fields: &[FieldDef], first: usize) -> Option<usize> {
        let number = fields.get(first)?;
        if !matches!(number.value_type, FieldType::Float | FieldType::Int) {
            return None;
        }
        let joins = |field: &&FieldDef| {
            let typed = self != Self::Span || field.value_type == number.value_type;
            field.has_control() && field.takes_range() && typed
        };
        let more = self.new_count() - 1;
        let there = fields[first + 1..].iter().take(more).take_while(joins);
        Some(more - there.count())
    }

    /// How many arguments one takes.
    fn counts(self) -> RangeInclusive<usize> {
        match self {
            Self::Xy | Self::Span => 2..=2,
            // Not two: `check`.
            Self::Colour(_) => 1..=4,
        }
    }

    /// Whether `arguments` can carry this kind's value: their number, and what each one is.
    fn check(self, arguments: &[FieldDef]) -> ModelResult {
        require(
            self.counts().contains(&arguments.len())
                && !(matches!(self, Self::Colour(_)) && arguments.len() == 2),
            &format!("{} doesn't take this many arguments", self.name()),
        )?;
        require(
            arguments.iter().all(FieldDef::has_control),
            &format!(
                "{} can't take an argument that takes a variable",
                self.name()
            ),
        )?;
        if let (Self::Colour(colour), [field]) = (self, arguments) {
            return self.check_one(colour, field);
        }
        require(
            !matches!(self, Self::Colour(colour) if colour.alpha),
            "a colour over several arguments has alpha where it takes a fourth",
        )?;
        require(
            arguments
                .iter()
                .all(|field| field.takes_range() && field.range.is_some()),
            &format!(
                "{} takes numbers with a range, each with a Slider, Dial or Number box of its own",
                self.name()
            ),
        )?;
        require(
            self != Self::Span || arguments[0].value_type == arguments[1].value_type,
            "Span takes two numbers of one type",
        )
    }

    /// Whether `field` alone can carry the colour.
    fn check_one(self, colour: ColourControl, field: &FieldDef) -> ModelResult {
        require(
            field.is_colour(),
            &format!(
                "{} takes three or four numbers, or one argument that holds a colour",
                self.name()
            ),
        )?;
        require(
            colour.model == ColourModel::Rgb,
            "a colour in one argument has no Model to set",
        )?;
        require(
            colour.alpha || field.value_type != FieldType::Colour,
            "a Colour argument always sends its alpha",
        )
    }
}

impl JointControl {
    /// A new one over `count` arguments, chosen in a menu or by an import, with the settings a new
    /// one gets.
    pub fn new(kind: JointKind, count: usize) -> Self {
        Self {
            kind,
            takes: JointReach::Arguments(count),
            press: JointPress::default(),
            release: JointRelease::default(),
            lane: JointLane::default(),
            palette: match kind {
                JointKind::Xy | JointKind::Span => Palette::new(),
                JointKind::Colour(_) => picked::new_palette(),
            },
        }
    }

    /// What a new argument that holds one colour gets, sent as `value_type`.
    pub fn one_colour(value_type: FieldType) -> Self {
        Self::one(ColourControl::new(ColourSize::Swatch), value_type)
    }

    fn one(colour: ColourControl, value_type: FieldType) -> Self {
        let alpha = value_type == FieldType::Colour;
        Self::new(JointKind::Colour(ColourControl { alpha, ..colour }), 1)
    }

    /// Every joint control the arguments from `first` on allow: what a menu offers there. One that
    /// already takes some of them doesn't count against another, which would replace it. Text is
    /// offered a colour's, which makes it a colour's hex.
    pub fn offered(fields: &[FieldDef], first: usize) -> Vec<Self> {
        let whole = fields.get(first).filter(|field| {
            field.has_control() && matches!(field.value_type, FieldType::Colour | FieldType::String)
        });
        if let Some(field) = whole {
            let colours = JointKind::ALL.iter().filter_map(|kind| match kind {
                JointKind::Colour(colour) => Some(Self::one(*colour, field.value_type)),
                _ => None,
            });
            return colours.collect();
        }
        let kinds = JointKind::ALL.iter();
        kinds
            .flat_map(|&kind| kind.counts().map(move |count| Self::new(kind, count)))
            .filter(|joint| joint.check(fields, first).is_ok())
            .collect()
    }

    /// Whether it plays one argument that holds a whole colour.
    pub fn is_one_colour(&self) -> bool {
        matches!(self.kind, JointKind::Colour(_)) && self.takes == JointReach::Arguments(1)
    }

    /// Whether a colour's alpha is sent in the one value the colour is.
    pub(super) fn packs_alpha(&self) -> bool {
        matches!(self.kind, JointKind::Colour(colour) if colour.alpha)
    }

    /// Whether it plays a colour whose alpha is sent.
    pub fn sends_alpha(&self) -> bool {
        matches!(self.kind, JointKind::Colour(_))
            && (self.packs_alpha() || self.takes == JointReach::Arguments(4))
    }

    /// Each joint control of `fields` with the position of the argument that stores it, in order.
    pub fn all(fields: &[FieldDef]) -> impl Iterator<Item = (usize, &Self)> {
        fields
            .iter()
            .enumerate()
            .filter_map(|(first, field)| Some((first, field.joint.as_ref()?)))
    }

    /// The joint control that takes the argument at `position`, with the position of the one that
    /// stores it.
    pub fn taking(fields: &[FieldDef], position: usize) -> Option<(usize, &Self)> {
        Self::all(fields).find(|(first, joint)| joint.positions(*first).contains(&position))
    }

    /// The positions of the arguments it takes, stored on the one at `first`. They may run past the
    /// end of a list that `check` refuses.
    pub fn positions(&self, first: usize) -> Range<usize> {
        match self.takes {
            JointReach::Arguments(count) => first..first.saturating_add(count),
        }
    }

    /// Whether the arguments of a parameter's list `fields` allow it on the one at `first`.
    pub(crate) fn check(&self, fields: &[FieldDef], first: usize) -> ModelResult {
        let taken = fields.get(self.positions(first)).ok_or_else(|| {
            ModelError(format!(
                "{} takes more arguments than follow it",
                self.kind.name()
            ))
        })?;
        // A colour and a span are dragged from where they are and stay where they are left.
        let set = !self.press.is_jump() || !self.release.is_stay();
        require(
            !set || self.kind == JointKind::Xy,
            &format!("{} has no Press or Release to set", self.kind.name()),
        )?;
        require(
            self.palette.is_empty() || matches!(self.kind, JointKind::Colour(_)),
            &format!("{} has no palette", self.kind.name()),
        )?;
        picked::validate_palette(&self.palette)?;
        require(
            !self.is_one_colour() || self.lane == JointLane::One,
            "a colour in one argument has one lane",
        )?;
        self.kind.check(taken)
    }

    /// What its arguments, which it can take, must share for it to stand: a span's two have one range, and
    /// defaults in order. The edit that gives one sees to both.
    fn check_shared(&self, taken: &[FieldDef]) -> ModelResult {
        if !self.kind.keeps_order() {
            return Ok(());
        }
        if let (Some(low), Some(high)) = (taken[0].range, taken[1].range)
            && low != high
        {
            return Err(ModelError(format!(
                "{} {}: its arguments share one range, not {} to {} and {} to {}",
                self.kind.name(),
                span::named(taken),
                low[0],
                low[1],
                high[0],
                high[1],
            )));
        }
        let defaults = [taken[0].default_value(), taken[1].default_value()];
        let place = || format!("{} defaults", span::named(taken));
        self.kind.check_order(&defaults, place)
    }

    /// The rules of one entry's whole list: only a parameter's arguments carry joint controls, each
    /// carries what it takes, and no argument is taken twice.
    pub(super) fn validate_all(fields: &[FieldDef], parameter: bool) -> ModelResult {
        let mut free = 0;
        for (first, joint) in Self::all(fields) {
            let name = joint.kind.name();
            require(
                parameter,
                &format!("{name} belongs to a parameter; an event's arguments can't take it"),
            )?;
            joint.check(fields, first)?;
            joint.check_shared(&fields[joint.positions(first)])?;
            require(
                first >= free,
                &format!("{name} can't take an argument another control has taken"),
            )?;
            free = joint.positions(first).end;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(key: &str) -> FieldDef {
        FieldDef::new(FieldKey(key.into()), FieldType::Float, true)
    }

    fn xy(count: usize) -> JointControl {
        JointControl::new(JointKind::Xy, count)
    }

    /// `x y radius angle`, with `joint` on the argument at `first`.
    fn place(first: usize, joint: JointControl) -> Vec<FieldDef> {
        let mut fields: Vec<_> = ["x", "y", "radius", "angle"].map(number).into();
        fields[first].joint = Some(joint);
        fields
    }

    fn refusal(fields: &[FieldDef]) -> String {
        FieldDef::validate_fields(fields, true).unwrap_err().0
    }

    #[test]
    fn an_xy_takes_two_neighbours_anywhere_in_the_list() {
        for first in 0..=2 {
            assert_eq!(
                FieldDef::validate_fields(&place(first, xy(2)), true),
                Ok(())
            );
        }
        assert!(refusal(&place(3, xy(2))).contains("more arguments than follow"));
        for count in [0, 1, 3] {
            assert!(
                refusal(&place(0, xy(count))).contains("this many"),
                "{count}"
            );
        }
        assert!(refusal(&place(1, xy(usize::MAX))).contains("more arguments than follow"));
    }

    #[test]
    fn an_xy_takes_ranged_numbers_with_controls_of_their_own() {
        let with = |change: fn(&mut FieldDef)| {
            let mut fields = place(0, xy(2));
            change(&mut fields[1]);
            FieldDef::validate_fields(&fields, true)
        };
        for control in [Control::Slider, Control::Dial, Control::NumberBox] {
            let mut fields = place(0, xy(2));
            fields[1].control = control;
            assert_eq!(FieldDef::validate_fields(&fields, true), Ok(()));
        }
        assert_eq!(
            with(|f| *f = FieldDef::new(f.key.clone(), FieldType::Int, true)),
            Ok(()),
            "an Int beside a Float"
        );
        for change in [
            (|f| f.control = Control::Toggle) as fn(&mut FieldDef),
            |f| *f = FieldDef::new(f.key.clone(), FieldType::Bool, true),
            |f| *f = FieldDef::new(f.key.clone(), FieldType::String, true),
        ] {
            assert!(with(change).unwrap_err().0.contains("numbers with a range"));
        }
        let error = with(|f| f.variable = Some("seat".into())).unwrap_err().0;
        assert!(error.contains("variable"), "{error}");
    }

    #[test]
    fn no_argument_is_taken_twice_and_no_event_has_one() {
        let mut fields = place(0, xy(2));
        fields[2].joint = Some(xy(2));
        assert_eq!(FieldDef::validate_fields(&fields, true), Ok(()));
        fields[2].joint = None;
        fields[1].joint = Some(xy(2));
        assert!(refusal(&fields).contains("another control has taken"));
        let error = FieldDef::validate_fields(&place(0, xy(2)), false).unwrap_err();
        assert!(error.0.contains("event"), "{error:?}");
    }

    fn colour(count: usize) -> JointControl {
        JointControl::new(
            JointKind::Colour(ColourControl::new(ColourSize::Swatch)),
            count,
        )
    }

    #[test]
    fn a_colour_takes_three_or_four_ranged_numbers() {
        for (first, count) in [(0, 3), (0, 4), (1, 3)] {
            let fields = place(first, colour(count));
            assert_eq!(FieldDef::validate_fields(&fields, true), Ok(()));
        }
        assert!(refusal(&place(0, colour(2))).contains("this many"));
        assert!(refusal(&place(1, colour(4))).contains("more arguments than follow"));
        let mut fields = place(0, colour(3));
        fields[2].control = Control::Toggle;
        assert!(refusal(&fields).contains("Swatch takes numbers with a range"));
        fields[2].control = Control::Dial;
        fields[2].variable = Some("seat".into());
        assert!(refusal(&fields).contains("variable"));
    }

    #[test]
    fn a_colour_has_no_press_or_release_and_its_palette_holds_colours() {
        let with = |change: fn(&mut JointControl)| {
            let mut joint = colour(3);
            change(&mut joint);
            FieldDef::validate_fields(&place(0, joint), true)
        };
        let settings: [fn(&mut JointControl); 2] = [
            |joint| joint.press = JointPress::Drag,
            |joint| joint.release = JointRelease::Spring,
        ];
        for change in settings {
            assert!(with(change).unwrap_err().0.contains("Press or Release"));
        }
        fn chip(joint: &mut JointControl, colour: PickedColour) {
            joint.palette = vec![None, None, Some(colour)];
        }
        assert_eq!(
            with(|j| chip(j, PickedColour::new(360.0, 1.0, 0.0))),
            Ok(())
        );
        for change in [
            (|j| chip(j, PickedColour::new(361.0, 1.0, 1.0))) as fn(&mut JointControl),
            |j| chip(j, PickedColour::new(0.0, -0.1, 1.0)),
            |j| chip(j, PickedColour::new(0.0, 1.0, f64::NAN)),
        ] {
            assert!(with(change).unwrap_err().0.contains("palette"));
        }
        let nine = with(|joint| joint.palette = vec![None; 9]);
        assert!(nine.unwrap_err().0.contains("up to 8"));
        let mut pad = xy(2);
        pad.palette = colour(3).palette;
        assert!(refusal(&place(0, pad)).contains("XY has no palette"));
    }

    #[test]
    fn both_sizes_of_a_colour_are_offered_with_alpha_and_without() {
        let named = |first: usize| -> Vec<_> {
            let fields = place(0, xy(2));
            let offered = JointControl::offered(&fields, first);
            let count = |joint: &JointControl| joint.positions(0).end;
            (offered.iter())
                .filter(|joint| joint.kind != JointKind::Span)
                .map(|joint| (joint.kind.name(), count(joint)))
                .collect()
        };
        let sizes = |counts: &[usize]| {
            let of = |name| counts.iter().map(move |&count| (name, count));
            of("Swatch").chain(of("Picker")).collect::<Vec<_>>()
        };
        assert_eq!(named(0)[1..], sizes(&[3, 4]));
        assert_eq!(named(1)[1..], sizes(&[3]));
        assert_eq!(named(2)[1..], []);
    }

    #[test]
    fn what_the_arguments_allow_is_what_is_offered() {
        let mut fields = place(0, xy(2));
        fields.truncate(3);
        fields[2].control = Control::Dial;
        let is_xy = |joint: &JointControl| joint.kind == JointKind::Xy;
        let offered = |fields: &[FieldDef], first| -> Vec<_> {
            let offered = JointControl::offered(fields, first).into_iter();
            offered.filter(is_xy).collect()
        };
        assert_eq!(offered(&fields, 0), [xy(2)], "the one it has");
        let new = &offered(&fields, 0)[0];
        assert_eq!((new.press, new.lane), (JointPress::Jump, JointLane::One));
        assert_eq!(offered(&fields, 1), [xy(2)], "in its place");
        assert_eq!(offered(&fields, 2), [], "no neighbour");
        fields[2].control = Control::Toggle;
        assert_eq!(offered(&fields, 1), []);
        assert_eq!(offered(&fields, 2), []);
    }

    #[test]
    fn the_one_taking_an_argument_is_found_from_each_it_takes() {
        let fields = place(1, xy(2));
        let first = |position| JointControl::taking(&fields, position).map(|(first, _)| first);
        assert_eq!([0, 1, 2, 3].map(first), [None, Some(1), Some(1), None]);
    }
}
