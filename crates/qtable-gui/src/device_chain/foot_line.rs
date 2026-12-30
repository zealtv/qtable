//! What the foot of a closed face, a Control Surface's or a Triggers device's, shares: what was last
//! touched there, and the display its line stands on.
use crate::app::App;
use crate::control::device_layout;
use crate::control::path_readout::Boxed;
use crate::drafts::ControlId;
use crate::info::Id;
use crate::inspector::message_line::{self, Line};
use crate::messages::Message;
use crate::style::detail;
use iced::Element;
use iced::widget::{container, text};
use qtable_engine::model::{DeviceId, EntryKey, FieldKey, TARGET_PATH, VariableKey};

/// What was last touched on a face.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Touched {
    Entry(EntryKey),
    Variable(VariableKey),
}

impl Touched {
    /// The owner of the face control `field` of `entry`: a variable's control is keyed under the
    /// Target Path.
    pub(in crate::device_chain) fn of(entry: &EntryKey, field: &FieldKey) -> Self {
        if entry.0 == TARGET_PATH {
            Self::Variable(VariableKey(field.0.clone()))
        } else {
            Self::Entry(entry.clone())
        }
    }
}

pub(super) fn touch(app: &mut App, device: DeviceId, touched: Touched) {
    app.device_chain.touched.insert(device, touched);
}

/// `line` on a display as wide as the face it stands at the foot of: "Message" while there is none.
pub(super) fn display<'a>(
    app: &'a App,
    identity: (ControlId, Id),
    line: Option<(Line, Boxed)>,
) -> Element<'a, Message> {
    let theme = app.theme;
    let shown: Element<'a, Message> = match line {
        Some((line, boxed)) => message_line::boxed_readout(&app.controls(), identity, &line, boxed),
        None => container(
            text("Message")
                .size(detail::TEXT_SIZE)
                .color(theme.text_disabled),
        )
        .padding(iced::Padding::ZERO.horizontal(detail::CONTROL_GAP))
        .into(),
    };
    device_layout::foot(theme, shown)
}
