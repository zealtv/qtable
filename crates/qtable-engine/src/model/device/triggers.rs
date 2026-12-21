//! The Triggers device: the track's own list of whole OSC messages, each a row that a clip hit, a
//! hand or a mapping fires (the accepted design of 2026-12-15, named Triggers the same day). It
//! sits with Targets in chain order, on clip tracks only, and its one automatable parameter is
//! Device On, which the parameter seam lists for every device; its own `ParameterHost` lists none.
//!
//! A row is a key, fixed when the row is made (what hits and mappings name, so reordering
//! re-points nothing), a message in the message-lane syntax (`/address 1 2.0`, `abs` for an
//! absolute address) and an optional name. Its hits hold no values: the row holds the message, so
//! editing it changes what every hit sends. The device's Path sits between the track's and each
//! relative row's own path, as a Target Path does.
//!
//! Rows answer as events through the event seam ([`EventHost`]): validation, lane labels, the
//! mapping descriptor, clip playback, a fire by hand and Device On reach them there, with no Target
//! in reach. A clip moved to a track without the device keeps each row it plays as a clip-owned
//! message lane holding the same message (`EventCarry::Message`, decided 2026-12-15).
//!
//! A row takes expressions as a clip's message lane does (`{pick(0..48)}`, decided 2026-12-15):
//! one parser, one evaluator. It takes no reference (`{target.opacity}`), which reads the Target
//! of a clip's track: a row also fires with no clip behind it. A row's hit in a clip draws as a lane's hit does, from where it
//! falls; a fire by hand, note or key has no beat and draws from the row's fire count instead
//! (`Draw::fired`).
use super::*;
use crate::model::Reference;
use std::borrow::Cow;

/// The most rows one Triggers device holds (decided 2026-12-15): a note range can't reach
/// further, and the clip editor shows the rows.
pub const MAX_TRIGGER_ROWS: usize = 128;

/// A Triggers device's stored shape: its Path and its rows, in list order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TriggersDevice {
    /// The Path its relative rows sit under, after the track's.
    #[serde(skip_serializing_if = "Path::is_empty")]
    pub path: Path,
    /// The rows, in list order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<TriggerRow>,
}

/// One row: a whole message, fired by every hit, press or mapping that names its key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerRow {
    /// Fixed when the row is made; hits and mappings name it.
    pub key: EntryKey,
    /// Shown instead of the message text when set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The message's address, stored as the message-lane path is.
    pub path: MessagePath,
    /// The message's arguments; none sends a bare address.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<MessageArgument>,
}

impl TriggerRow {
    /// A row under `key` from message text (`/id 3`, `abs /lx/blackout 1`, `/fire
    /// {rand(0, 127)}`), named `name`. Refused as the text is when it isn't a message.
    pub fn parse(key: EntryKey, name: impl Into<String>, text: &str) -> ModelResult<Self> {
        let (path, arguments) = parse_message(text)?;
        refuse_references(&arguments)?;
        Ok(Self {
            key,
            name: name.into(),
            path,
            arguments,
        })
    }

    /// Whether a send of this row counts the row's sends before it: a `shuffle` or `step` in it.
    pub fn counts_hits(&self) -> bool {
        message_counts_hits(&self.path, &self.arguments)
    }

    /// The message as its text writes it, so that `parse` gives it back.
    pub fn text(&self) -> String {
        message_text(&self.path, &self.arguments)
    }

    /// The row's name, else its message text.
    pub fn display_name(&self) -> Cow<'_, str> {
        if self.name.is_empty() {
            Cow::Owned(self.text())
        } else {
            Cow::Borrowed(&self.name)
        }
    }

    pub fn validate(&self) -> ModelResult {
        self.key.validate()?;
        refuse_references(&self.arguments)?;
        validate_message(&self.path, &self.arguments)
    }

    /// The row as an event: no description, a Bare trigger, its values on the row itself.
    fn info(&self) -> EventInfo<'_> {
        EventInfo {
            key: &self.key,
            name: Cow::Borrowed(&self.name),
            description: "",
            path: self.path.address(),
            drawn: (!self.path.is_constant()).then_some(&self.path),
            values: HitValues::OnLane(&self.arguments),
            trigger: TriggerEncoding::Bare,
        }
    }
}

/// A row fires by hand, by a note or by a key as well as from a clip, with no clip's track behind
/// it, so it can't read a Target value (decided 2026-12-20).
fn refuse_references(arguments: &[MessageArgument]) -> ModelResult {
    match arguments.iter().find_map(MessageArgument::reference) {
        Some(reference) => Err(ModelError(format!(
            "a Triggers row can't read a Target value: {{{}}}",
            reference.text()
        ))),
        None => Ok(()),
    }
}

impl TriggersDevice {
    /// The row under `key`.
    pub fn row(&self, key: &EntryKey) -> Option<&TriggerRow> {
        self.entries.iter().find(|row| row.key == *key)
    }

    /// The row's place in the list.
    pub fn position(&self, key: &EntryKey) -> Option<usize> {
        self.entries.iter().position(|row| row.key == *key)
    }

    /// A key no row holds: `t<n>`, one past the highest such key (`t1` for an empty list), so a
    /// removed row's key isn't handed straight to a new row while a later one stands: a mapping
    /// or hit left on the old key would otherwise fire the new row. Past the last number (only a
    /// hand-edited key reaches it), the search starts again from `t1`.
    pub fn fresh_key(&self) -> EntryKey {
        let next = self
            .entries
            .iter()
            .filter_map(|row| row.key.0.strip_prefix('t')?.parse::<u64>().ok())
            .max()
            .map_or(Some(1), |n| n.checked_add(1))
            .unwrap_or(1);
        (next..)
            .map(|n| EntryKey(format!("t{n}")))
            .find(|key| self.row(key).is_none())
            .expect("a list holds fewer rows than there are numbers")
    }

    /// The device's own checks: its Path (no brace: path variables stay the Target's, decided
    /// 2026-12-15), the row cap, unique keys and each row. `address` is the rule the Path's text
    /// meets: the stored rule on load, the current one on edit.
    pub(in crate::model) fn validate_with(
        &self,
        address: fn(&str) -> ModelResult,
        name: &str,
    ) -> ModelResult {
        refuse_braces(self.path.as_str(), || {
            format!("the Path of Triggers device {name:?}")
        })?;
        self.path.validate_with(address)?;
        require(
            self.entries.len() <= MAX_TRIGGER_ROWS,
            &format!("a Triggers device holds at most {MAX_TRIGGER_ROWS} rows"),
        )?;
        let mut keys = HashSet::new();
        for row in &self.entries {
            row.validate()?;
            require(keys.insert(&row.key), "two Triggers rows share a key")?;
        }
        Ok(())
    }
}

impl EventHost for TriggersDevice {
    fn events(&self) -> Vec<EventInfo<'_>> {
        self.entries.iter().map(TriggerRow::info).collect()
    }

    fn event(&self, key: &EntryKey) -> Option<EventInfo<'_>> {
        self.row(key).map(TriggerRow::info)
    }

    fn path(&self) -> &Path {
        &self.path
    }

    /// A row is a whole message, so a clip on a track without the device loses nothing: each
    /// row it plays becomes one of its own message lanes (decided 2026-12-15).
    fn carry(&self, _key: &EntryKey) -> EventCarry {
        EventCarry::Message
    }
}

/// Triggers lists no parameters of its own: Device On, which `DeviceHost` lists for every
/// device, is all there is to automate or map besides its rows' fire buttons.
impl ParameterHost for TriggersDevice {
    fn host_name(&self) -> Cow<'_, str> {
        "Triggers".into()
    }
    fn parameters(&self) -> Vec<ParameterInfo<'_>> {
        Vec::new()
    }
    fn parameter(&self, _: &ParameterKey) -> Option<ParameterInfo<'_>> {
        None
    }
    fn set_values(&mut self, _: &ParameterKey, _: &[(FieldKey, f64)]) {}
    fn address_piece(&self, _: &ParameterKey) -> Option<OscAddress> {
        None
    }
}

impl Device {
    /// The Triggers device's stored shape, or None for any other kind.
    pub fn triggers(&self) -> Option<&TriggersDevice> {
        match &self.kind {
            DeviceKind::Triggers(triggers) => Some(triggers),
            _ => None,
        }
    }

    pub fn triggers_mut(&mut self) -> Option<&mut TriggersDevice> {
        match &mut self.kind {
            DeviceKind::Triggers(triggers) => Some(triggers),
            _ => None,
        }
    }
}

/// Fill: the messages one typed or pasted text makes, in order. Each line that holds anything is
/// a message; a line holding one brace group of values, in the syntax path variables use (ranges
/// and names separated by commas: `0..48`, `intro, verse`), makes one message per value, the
/// value standing where the braces stood, so `/{0..48}/debug/id` makes 49 and
/// `/debug/id {0..48}` makes 49 with an Int each. The braces are expanded here, before anything is
/// stored, so no fill brace reaches a stored message. A brace group holding a parenthesis is an
/// expression (`{rand(0, 127)}`) and stays in the message for the row to read, so a fill and an
/// expression can share a line; a group spelled as a reference (`{target.opacity}`) stays too,
/// for the row to refuse. More than one fill group on a line, a group that doesn't read as
/// values, or more messages than a device holds is refused, saying which.
pub fn fill_messages(text: &str) -> ModelResult<Vec<String>> {
    let mut messages = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let groups = fill_groups(line);
        let Some(&(open, close)) = groups.first() else {
            messages.push(line.to_owned());
            continue;
        };
        require(
            groups.len() == 1,
            &format!("{line} holds more than one brace group; a line fills from one"),
        )?;
        let inside = &line[open + 1..close];
        require(
            !inside.trim().is_empty(),
            &format!(
                "{line}: the braces hold no values; type a range like {{0..48}} or names like \
                 {{intro, verse}}"
            ),
        )?;
        let values = VariableValues::parse(inside).map_err(|e| {
            ModelError(format!(
                "{{{inside}}} can't fill rows: {}",
                fill_reason(&e.0)
            ))
        })?;
        let count = values.len();
        require(
            messages.len() as u64 + count <= MAX_TRIGGER_ROWS as u64,
            &format!(
                "{{{inside}}} makes {count} rows; a Triggers device holds at most \
                 {MAX_TRIGGER_ROWS}"
            ),
        )?;
        let (before, after) = (&line[..open], &line[close + 1..]);
        messages.extend(
            values
                .iter()
                .map(|value| format!("{before}{}{after}", value.text())),
        );
    }
    require(
        messages.len() <= MAX_TRIGGER_ROWS,
        &format!(
            "this makes {} rows; a Triggers device holds at most {MAX_TRIGGER_ROWS}",
            messages.len()
        ),
    )?;
    Ok(messages)
}

/// A fill's values read as a path variable's do, so each is held to what a path part may hold,
/// even where the braces stand in an argument (`/color {#f00, #0f0}`). Say that in fill's own
/// words rather than as a path error.
fn fill_reason(error: &str) -> String {
    match error.split_once(": path part cannot contain ") {
        Some((value, reason)) => {
            let value = value.strip_suffix(" can't be a name").unwrap_or(value);
            format!(
                "{value} holds {reason}, which a value to fill can't, even in an argument; type \
                 that row by itself"
            )
        }
        None => error.to_owned(),
    }
}

/// Where a line's fill brace groups open and close: each closed group with no parenthesis in it
/// and not spelled as a reference, outside quoted text. A reference (`{target.opacity}`) would
/// otherwise read as a fill of one name and make a row sending its text; left in place, the row's
/// parser refuses it, since a Triggers row can't read a Target value. A quoted argument is text the row sends as it stands, braces and all
/// (`/say "{hello}"`), as the message parser reads it.
fn fill_groups(line: &str) -> Vec<(usize, usize)> {
    let mut groups = Vec::new();
    let mut open = None;
    for (index, c) in crate::model::message::unquoted(line) {
        match (c, open) {
            ('{', None) => open = Some(index),
            ('}', Some(start)) => {
                let inside = &line[start + 1..index];
                if !inside.contains(['(', ')', '{']) && !Reference::spelled(inside) {
                    groups.push((start, index));
                }
                open = None;
            }
            _ => {}
        }
    }
    groups
}
