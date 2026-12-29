//! A handle of a control that plays several arguments: a part a hand can take hold of that is no
//! argument itself, such as a colour's hue when red, green and blue go out.
//!
//! A handle works through its control, as the hand does: read what the arguments hold, move the one
//! part, and write every argument. So it needs the arguments' numbers as they are now, which a running
//! clip may drive, and for a colour the one last picked, which says what black and grey can't.
//! `ControlRef::Handle` names one by the control's first argument.
use super::*;
use std::collections::HashMap;

/// A new handle is a name here, what it reads in `JointPlayed::value`, and what it moves in
/// `JointPlayed::moved`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Handle {
    /// A colour's, in degrees.
    Hue,
    /// A colour's, from 0 to 1.
    Saturation,
    /// A colour's, from 0 to 1.
    Brightness,
    /// A span's window, from 0 to 1 of the room its width leaves it: both ends move and the width holds.
    Slide,
    /// The colour at a place of the palette, from 0: a press takes it. The place stays one to map
    /// while it is empty, and a press on it then does nothing.
    Chip(u8),
}

impl Handle {
    /// A colour's three parts, in the order it shows them.
    pub const COLOUR: [Self; 3] = [Self::Hue, Self::Saturation, Self::Brightness];

    /// The handle as a mapping's name writes it.
    pub fn name(self) -> String {
        match self {
            Self::Hue => "Hue".into(),
            Self::Saturation => "Saturation".into(),
            Self::Brightness => "Brightness".into(),
            Self::Slide => "Slide".into(),
            Self::Chip(place) => format!("Chip {}", u16::from(place) + 1),
        }
    }
}

/// The colour last picked at each colour control, by its first argument. It lasts a session and is never
/// saved: the arguments' numbers are what is stored.
pub type PickedColours = HashMap<FieldRef, PickedColour>;

/// What a move of a handle makes of its control.
#[derive(Clone, Debug, PartialEq)]
pub struct HandleMove {
    /// A number for each argument the control plays, in order.
    pub numbers: Vec<f64>,
    /// The colour they stand for, on a colour control.
    pub picked: Option<PickedColour>,
}

/// A control over several arguments, with what they hold.
pub struct JointPlayed<'a> {
    pub joint: &'a JointControl,
    pub fields: &'a [FieldDef],
    /// Each argument, the one that stores the control first.
    pub references: Vec<FieldRef>,
    /// What each argument holds: the set's own number, until the caller knows a later one.
    pub numbers: Vec<f64>,
}

impl Project {
    /// The control over several arguments whose first is `first`.
    pub fn joint_played(&self, first: &FieldRef) -> Option<JointPlayed<'_>> {
        let DeviceRef::Chain(device) = first.parameter.device;
        let track = self.track(first.parameter.track)?;
        let surface = track.device(device)?.surface_view(&self.definitions)?;
        let fields = &surface.parameter(&first.parameter.key)?.fields;
        let (position, joint) =
            JointControl::all(fields).find(|(at, _)| fields[*at].key == first.field)?;
        let fields = fields.get(joint.positions(position))?;
        let references: Vec<_> = (fields.iter())
            .map(|field| FieldRef {
                field: field.key.clone(),
                ..first.clone()
            })
            .collect();
        let numbers = references.iter().map(|at| Some(self.field(at)?.value));
        Some(JointPlayed {
            joint,
            fields,
            numbers: numbers.collect::<Option<_>>()?,
            references,
        })
    }

    /// How many such controls the parameter of `first` has.
    pub(super) fn joints_beside(&self, first: &FieldRef) -> usize {
        let DeviceRef::Chain(device) = first.parameter.device;
        let surface = self.surface_view(device);
        let parameter = surface.and_then(|surface| surface.parameter(&first.parameter.key));
        parameter.map_or(0, |parameter| JointControl::all(&parameter.fields).count())
    }
}

impl JointPlayed<'_> {
    fn colour(&self, last: Option<PickedColour>) -> Option<PickedColour> {
        let JointKind::Colour(control) = self.joint.kind else {
            return None;
        };
        Some(control.model.colour(self.fields, &self.numbers, last))
    }

    fn window(&self) -> Option<Window> {
        (self.joint.kind == JointKind::Span).then_some(())?;
        Some(Window {
            ends: self.numbers.as_slice().try_into().ok()?,
            range: self.fields.first()?.range?,
        })
    }

    /// What `handle` is and holds now. `None` where the control has no such handle.
    pub fn value(&self, handle: Handle, last: Option<PickedColour>) -> Option<ControlValue> {
        let colour = || self.colour(last);
        let (high, value) = match handle {
            Handle::Hue => (360.0, colour()?.hue),
            Handle::Saturation => (1.0, colour()?.saturation),
            Handle::Brightness => (1.0, colour()?.brightness),
            Handle::Slide => (1.0, self.window()?.place()),
            Handle::Chip(place) => {
                colour()?;
                return (usize::from(place) < PALETTE_COLOURS).then(ControlValue::trigger);
            }
        };
        Some(ControlValue {
            kind: ControlKind::Float,
            range: Some([0.0, high]),
            access: ControlAccess::ReadWrite,
            value: Some(value),
        })
    }

    /// The control once `handle` is at `value`, or has been pressed where it holds none. `None` where
    /// there is nothing to do.
    pub fn moved(
        &self,
        handle: Handle,
        value: Option<f64>,
        last: Option<PickedColour>,
    ) -> Option<HandleMove> {
        if handle == Handle::Slide {
            let ends = self.window()?.at(value?);
            let ends = self.fields.iter().zip(ends);
            return Some(HandleMove {
                numbers: ends
                    .map(|(field, end)| field.spec().check(end).ok())
                    .collect::<Option<_>>()?,
                picked: None,
            });
        }
        let JointKind::Colour(control) = self.joint.kind else {
            return None;
        };
        let mut colour = self.colour(last)?;
        match handle {
            Handle::Hue => colour.hue = value?.clamp(0.0, 360.0),
            Handle::Saturation => colour.saturation = value?.clamp(0.0, 1.0),
            Handle::Brightness => colour.brightness = value?.clamp(0.0, 1.0),
            Handle::Slide => return None,
            Handle::Chip(place) => {
                colour = (*self.joint.palette.get(usize::from(place))?)?;
                if self.fields.len() < 4 {
                    colour.alpha = 1.0;
                }
            }
        }
        Some(HandleMove {
            numbers: control.model.numbers(self.fields, colour, &self.numbers),
            picked: Some(colour),
        })
    }
}
