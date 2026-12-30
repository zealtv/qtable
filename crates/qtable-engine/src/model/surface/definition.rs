//! The definition registry: receiver definitions that Surface devices reference, kept once on the
//! project (format 17, decided 2026-12-06), as Live's `Song.groove_pool` keeps grooves that clips
//! point at. A Surface device is an instance (`SurfaceDevice`): which definition it uses, its
//! Target Path and its current values.
use super::*;
use std::collections::BTreeMap;
use std::sync::Arc;

id_type!(DefinitionId);

/// A receiver's definition: its entries (events and parameters) and their arguments, without any
/// track's current values. Shared until mutated, like `Track`.
#[derive(Clone, Debug)]
pub struct Definition(Arc<DefinitionData>);

/// Two handles on one stored definition are equal without comparing its entries, as `Track`'s.
impl PartialEq for Definition {
    fn eq(&self, other: &Self) -> bool {
        self.ptr_eq(other) || *self.0 == *other.0
    }
}

/// Stored under the name `Definition`, which errors and the format name it by.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "Definition", deny_unknown_fields)]
pub struct DefinitionData {
    /// Unique in the project; never changes, and never goes to another definition.
    pub id: DefinitionId,
    /// What the receiver is called ("Control Surface" for a hand-typed one).
    pub name: String,
    /// What the receiver says about itself; plain text, shown by Info View.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Where the definition came from, as far as it records that (an imported receiver's mount).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<DefinitionSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<EventDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<ParameterDef>,
}

impl Definition {
    pub fn new(data: DefinitionData) -> Self {
        Self(Arc::new(data))
    }
    /// The definition for writing; copies it first if a snapshot still shares it.
    pub fn make_mut(&mut self) -> &mut DefinitionData {
        Arc::make_mut(&mut self.0)
    }
    /// Whether two handles share one stored definition (no copy happened between them).
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for Definition {
    type Target = DefinitionData;
    fn deref(&self) -> &DefinitionData {
        &self.0
    }
}

impl Serialize for Definition {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Definition {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        DefinitionData::deserialize(deserializer).map(Self::new)
    }
}

impl DefinitionData {
    /// An empty definition, as a Surface added from the Browser starts with.
    pub fn new(id: DefinitionId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            description: String::new(),
            source: None,
            events: Vec::new(),
            parameters: Vec::new(),
        }
    }

    pub fn event(&self, key: &EntryKey) -> Option<&EventDef> {
        self.events.iter().find(|e| &e.key == key)
    }

    /// The parameter a `ParameterKey` names. The key types differ (`EntryKey` is the stored one),
    /// so this is the one place that compares them.
    pub fn parameter(&self, key: &ParameterKey) -> Option<&ParameterDef> {
        #[cfg(test)]
        lookup_counts::search();
        self.parameters.iter().find(|p| p.key.0 == key.0)
    }

    pub fn parameter_mut(&mut self, key: &ParameterKey) -> Option<&mut ParameterDef> {
        self.parameters.iter_mut().find(|p| p.key.0 == key.0)
    }

    /// The argument list of the event or parameter an entry key names, and whether it is a
    /// parameter's. Events and parameters share one key space, so the key names at most one.
    pub fn entry_fields(&self, key: &EntryKey) -> Option<(&[FieldDef], bool)> {
        if let Some(event) = self.event(key) {
            return Some((&event.fields, false));
        }
        let parameter = self.parameters.iter().find(|p| &p.key == key)?;
        Some((&parameter.fields, true))
    }

    /// How the event or parameter an entry key names reads: its name, else its path's text.
    pub fn entry_name(&self, key: &EntryKey) -> Option<&str> {
        if let Some(event) = self.event(key) {
            return Some(event.display_name());
        }
        let parameter = self.parameters.iter().find(|p| &p.key == key)?;
        Some(parameter.display_name())
    }

    pub fn entry_fields_mut(&mut self, key: &EntryKey) -> Option<(&mut Vec<FieldDef>, bool)> {
        if let Some(event) = self.events.iter_mut().find(|e| &e.key == key) {
            return Some((&mut event.fields, false));
        }
        let parameter = self.parameters.iter_mut().find(|p| &p.key == key)?;
        Some((&mut parameter.fields, true))
    }

    /// Every entry's key with its arguments, events first.
    pub fn entries(&self) -> impl Iterator<Item = (&EntryKey, &[FieldDef])> {
        self.events
            .iter()
            .map(|e| (&e.key, e.fields.as_slice()))
            .chain(
                self.parameters
                    .iter()
                    .map(|p| (&p.key, p.fields.as_slice())),
            )
    }

    /// Rename the variable `old` to `new` in every argument that takes it.
    pub(crate) fn rename_variable(&mut self, old: &str, new: &str) {
        let events = self.events.iter_mut().flat_map(|e| &mut e.fields);
        let parameters = self.parameters.iter_mut().flat_map(|p| &mut p.fields);
        for field in events.chain(parameters) {
            if field.variable.as_deref() == Some(old) {
                field.variable = Some(new.to_owned());
            }
        }
    }

    /// Last path part, normalized into a key unique across both entry lists.
    pub fn fresh_key(&self, path: &OscAddress) -> EntryKey {
        let base: String = path
            .text()
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_lowercase()
            .chars()
            .map(|c| {
                if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let base = if base.is_empty() { "event" } else { &base };
        let mut candidate = base.to_owned();
        let mut suffix = 2;
        while candidate == DEVICE_ON
            || candidate == TARGET_PATH
            || self
                .events
                .iter()
                .map(|e| &e.key)
                .chain(self.parameters.iter().map(|p| &p.key))
                .any(|key| key.0 == candidate)
        {
            candidate = format!("{base}-{suffix}");
            suffix += 1;
        }
        EntryKey(candidate)
    }

    pub fn validate(&self) -> ModelResult {
        self.validate_with(validate_address)
    }

    pub(in crate::model) fn validate_with(&self, address: fn(&str) -> ModelResult) -> ModelResult {
        let mut keys = HashSet::new();
        for key in self
            .events
            .iter()
            .map(|e| &e.key)
            .chain(self.parameters.iter().map(|p| &p.key))
        {
            key.validate()?;
            require(keys.insert(key), "duplicate entry key in a definition")?;
        }
        for event in &self.events {
            refuse_braces(event.path.text(), || {
                format!(
                    "the path of event {:?} on Surface {:?}",
                    event.display_name(),
                    self.name
                )
            })?;
            event.validate_with(address)?;
        }
        for parameter in &self.parameters {
            refuse_braces(parameter.path.text(), || {
                format!(
                    "the path of parameter {:?} on Surface {:?}",
                    parameter.display_name(),
                    self.name
                )
            })?;
            parameter.validate_with(address)?;
        }
        Ok(())
    }
}

/// The project's definitions, in creation order, which is also id order, so lookups by id are a
/// binary search. Ids come from the registry's own counter and are never given to another
/// definition: a new one takes the next id after both the highest held and the highest ever
/// issued here, so removing the newest definition doesn't free its id. Stored as the list alone;
/// a loaded set's counter starts after the highest id it holds, the only ids its contents name.
#[derive(Clone, Debug, Default)]
pub struct Definitions(Vec<Definition>, u64);

/// Two registries are equal when they hold the same definitions; the counter is bookkeeping.
impl PartialEq for Definitions {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Serialize for Definitions {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Definitions {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Vec::<Definition>::deserialize(deserializer).map(|list| Self(list, 0))
    }
}

impl Definitions {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn iter(&self) -> impl Iterator<Item = &Definition> {
        self.0.iter()
    }
    fn position(&self, id: DefinitionId) -> Option<usize> {
        self.0.binary_search_by_key(&id.0, |d| d.id.0).ok()
    }
    pub fn get(&self, id: DefinitionId) -> Option<&Definition> {
        Some(&self.0[self.position(id)?])
    }
    /// The definition for writing; copies it first if a snapshot still shares it.
    pub fn get_mut(&mut self, id: DefinitionId) -> Option<&mut DefinitionData> {
        let index = self.position(id)?;
        Some(self.0[index].make_mut())
    }
    /// The stored handle, for a writer that copies it only when it changes something.
    pub fn entry_mut(&mut self, id: DefinitionId) -> Option<&mut Definition> {
        let index = self.position(id)?;
        Some(&mut self.0[index])
    }
    pub fn next_id(&self) -> DefinitionId {
        DefinitionId(self.0.last().map_or(0, |d| d.id.0).max(self.1) + 1)
    }
    /// Add a definition under the next id, whatever id `data` carries, and return that id.
    pub fn add(&mut self, mut data: DefinitionData) -> DefinitionId {
        let id = self.next_id();
        data.id = id;
        self.0.push(Definition::new(data));
        self.1 = id.0;
        id
    }
    /// Take the next id after those `other` has given out too: an earlier edition of this registry,
    /// put back by an undo, must not give them to other definitions. A copied clip keeps the id of
    /// the definition it played (`edit::Carried`) while an undo takes the definition away.
    pub(crate) fn skip_issued(&mut self, other: &Definitions) {
        self.1 = self.1.max(other.next_id().0 - 1);
    }
    /// Definitions kept under the ids they carry, as a frozen reader hands over a set's, and for
    /// tests that build Surfaces numbered by their devices; validation checks their order.
    pub(crate) fn kept(list: impl IntoIterator<Item = DefinitionData>) -> Self {
        Self(list.into_iter().map(Definition::new).collect(), 0)
    }
    /// The definitions the Surfaces among `devices` use: what a copy of those devices carries, so
    /// a paste works after the source is gone or in another set.
    pub fn used_by<'a>(&self, devices: impl IntoIterator<Item = &'a Device>) -> Definitions {
        let ids: HashSet<DefinitionId> = devices
            .into_iter()
            .filter_map(Device::definition_id)
            .collect();
        Self(
            self.0
                .iter()
                .filter(|d| ids.contains(&d.id))
                .cloned()
                .collect(),
            0,
        )
    }

    /// Give a copied Surface its own definition: a copy of the one `carried` holds for it, under
    /// the next id here, with the same keys. Copies are unique, so editing one never changes its
    /// source (decided 2026-12-06). Any other kind is left as it is.
    pub fn adopt(&mut self, carried: &Definitions, device: &mut Device) -> ModelResult {
        let Some(instance) = device.kind.surface_mut() else {
            return Ok(());
        };
        let data = carried.get(instance.definition).ok_or_else(|| {
            ModelError("a copied Surface's definition didn't come with it".into())
        })?;
        instance.definition = self.add(DefinitionData::clone(data));
        Ok(())
    }

    /// Keep only the definitions `keep` answers true for.
    pub fn retain(&mut self, mut keep: impl FnMut(&Definition) -> bool) {
        self.0.retain(|d| keep(d));
    }

    /// Each definition once. With `previous`, a registry that was validated, a definition that is
    /// the very same stored handle there isn't walked again.
    pub(in crate::model) fn validate_with(
        &self,
        address: fn(&str) -> ModelResult,
        previous: Option<&Definitions>,
    ) -> ModelResult {
        require(
            self.0.windows(2).all(|pair| pair[0].id.0 < pair[1].id.0),
            "definitions must be unique and in id order",
        )?;
        for definition in &self.0 {
            if previous
                .and_then(|earlier| earlier.get(definition.id))
                .is_some_and(|earlier| earlier.ptr_eq(definition))
            {
                continue;
            }
            #[cfg(test)]
            super::super::validate::count_definition();
            definition.validate_with(address)?;
        }
        Ok(())
    }
}

/// A Surface's current value for one argument: a number for every control but Text (an Enum's
/// option index), the text for a Text argument. Stored bare (`0.5`, `"hello"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CurrentValue {
    Number(f64),
    Text(String),
}

impl CurrentValue {
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            Self::Text(_) => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Number(_) => None,
        }
    }
}

/// One Surface's current values by entry and argument key: the face's values and what a bang
/// sends. They belong to the instance, not the definition (decided 2026-12-06). Stored by entry
/// key, then argument key, each value bare: `values: { ("gain"): { ("f1"): 0.5 } }`, and a Text
/// argument's as a string.
///
/// Held flat, one row per value in (entry, argument) key order, found by binary search. The
/// nested map this replaced (same stored shape) took a 544-byte B-tree leaf per held value,
/// about 640 KB for a 1,000-parameter Surface against about 84 KB flat (measured 2026-12-08), and
/// each value edit keeps one copy of its track in the undo history.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceValues(Vec<(EntryKey, FieldKey, CurrentValue)>);

impl Serialize for SurfaceValues {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        /// One entry's rows, stored as a map from argument key to value.
        struct Fields<'a>(&'a [(EntryKey, FieldKey, CurrentValue)]);
        impl Serialize for Fields<'_> {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_map(self.0.iter().map(|(_, field, value)| (field, value)))
            }
        }
        serializer.collect_map(
            self.0
                .chunk_by(|a, b| a.0 == b.0)
                .map(|rows| (&rows[0].0, Fields(rows))),
        )
    }
}

impl<'de> Deserialize<'de> for SurfaceValues {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let nested =
            BTreeMap::<EntryKey, BTreeMap<FieldKey, CurrentValue>>::deserialize(deserializer)?;
        // Both maps iterate in key order, so the rows arrive sorted.
        Ok(Self(
            nested
                .into_iter()
                .flat_map(|(entry, fields)| {
                    fields
                        .into_iter()
                        .map(move |(field, value)| (entry.clone(), field, value))
                })
                .collect(),
        ))
    }
}

impl SurfaceValues {
    /// Where `(entry, field)` sits: `Ok` at its row, `Err` where it would go.
    fn find(&self, entry: &EntryKey, field: &FieldKey) -> Result<usize, usize> {
        self.0
            .binary_search_by(|(e, f, _)| (e, f).cmp(&(entry, field)))
    }
    /// The rows that hold `entry`'s values.
    fn rows(&self, entry: &EntryKey) -> std::ops::Range<usize> {
        let start = self.0.partition_point(|(e, _, _)| e < entry);
        let end = start + self.0[start..].partition_point(|(e, _, _)| e == entry);
        start..end
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn get(&self, entry: &EntryKey, field: &FieldKey) -> Option<&CurrentValue> {
        self.find(entry, field).ok().map(|row| &self.0[row].2)
    }
    /// The values held for one entry by argument key, or None if it holds none.
    pub fn entry(&self, entry: &EntryKey) -> Option<BTreeMap<FieldKey, CurrentValue>> {
        let rows = &self.0[self.rows(entry)];
        (!rows.is_empty()).then(|| {
            rows.iter()
                .map(|(_, field, value)| (field.clone(), value.clone()))
                .collect()
        })
    }
    pub fn set(&mut self, entry: &EntryKey, field: &FieldKey, value: CurrentValue) {
        match self.find(entry, field) {
            Ok(row) => self.0[row].2 = value,
            Err(row) => self.0.insert(row, (entry.clone(), field.clone(), value)),
        }
    }
    pub fn set_number(&mut self, entry: &EntryKey, field: &FieldKey, value: f64) {
        self.set(entry, field, CurrentValue::Number(value));
    }
    pub fn remove_entry(&mut self, entry: &EntryKey) {
        let rows = self.rows(entry);
        self.0.drain(rows);
    }
    pub fn remove(&mut self, entry: &EntryKey, field: &FieldKey) -> Option<CurrentValue> {
        let row = self.find(entry, field).ok()?;
        Some(self.0.remove(row).2)
    }
    /// The value `seed` gives an argument that holds `current`, or None if it keeps it.
    fn seeded(current: Option<&CurrentValue>, field: &FieldDef) -> Option<CurrentValue> {
        if field.control == Control::Text {
            match current {
                Some(CurrentValue::Text(_)) => None,
                _ => Some(CurrentValue::Text(match &field.default {
                    OscArgument::String(v) => v.clone(),
                    _ => String::new(),
                })),
            }
        } else {
            match current {
                Some(CurrentValue::Number(_)) => None,
                _ => Some(CurrentValue::Number(field.default_value())),
            }
        }
    }
    /// Give the argument a current value from its default where it holds none, and replace a
    /// value of the kind its control does not use (a number for a Text argument, or text for
    /// any other) with the default.
    pub fn seed(&mut self, entry: &EntryKey, field: &FieldDef) {
        if let Some(seeded) = Self::seeded(self.get(entry, &field.key), field) {
            self.set(entry, &field.key, seeded);
        }
    }
    /// Hold values for exactly `definition`'s arguments: drop those of entries and arguments it
    /// no longer has, and seed the rest (`seed`).
    pub fn conform(&mut self, definition: &DefinitionData) {
        // One walk of the definition's entries, each finding its rows: linear in values.
        let mut keep = vec![false; self.0.len()];
        for (entry, defined) in definition.entries() {
            for row in self.rows(entry) {
                keep[row] = defined.iter().any(|f| f.key == self.0[row].1);
            }
        }
        let mut keep = keep.into_iter();
        self.0.retain(|_| keep.next().unwrap_or(false));
        self.seed_all(definition);
    }

    /// The values held for one entry alone, as values of their own: what an edit of that entry
    /// works on before `set_entry` writes it back.
    pub fn split_entry(&self, entry: &EntryKey) -> SurfaceValues {
        Self(self.0[self.rows(entry)].to_vec())
    }

    /// Hold for `entry` exactly what `part` holds for it (nothing, if it holds nothing).
    pub fn set_entry(&mut self, entry: &EntryKey, part: &SurfaceValues) {
        let rows = self.rows(entry);
        self.0
            .splice(rows, part.0[part.rows(entry)].iter().cloned());
    }

    /// `conform` for one entry: drop its values if `definition` no longer has it, else drop
    /// those of arguments it lacks and seed the rest.
    pub fn conform_entry(&mut self, definition: &DefinitionData, entry: &EntryKey) {
        let Some((defined, _)) = definition.entry_fields(entry) else {
            self.remove_entry(entry);
            return;
        };
        let rows = self.rows(entry);
        let gone: Vec<usize> = rows
            .filter(|&row| !defined.iter().any(|f| f.key == self.0[row].1))
            .collect();
        for row in gone.into_iter().rev() {
            self.0.remove(row);
        }
        for field in defined {
            self.seed(entry, field);
        }
    }

    /// Seed every argument of every entry of `definition`. Missing values are gathered and
    /// sorted in once, rather than each inserted into the middle.
    pub fn seed_all(&mut self, definition: &DefinitionData) {
        let mut added = Vec::new();
        for (entry, fields) in definition.entries() {
            for field in fields {
                match self.find(entry, &field.key) {
                    Ok(row) => {
                        if let Some(seeded) = Self::seeded(Some(&self.0[row].2), field) {
                            self.0[row].2 = seeded;
                        }
                    }
                    Err(_) => {
                        if let Some(seeded) = Self::seeded(None, field) {
                            added.push((entry.clone(), field.key.clone(), seeded));
                        }
                    }
                }
            }
        }
        if !added.is_empty() {
            self.0.append(&mut added);
            self.0.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
        }
    }

    /// Each value held is the kind its argument's control uses, and nothing else is held: no
    /// value for an entry or argument the definition lacks. An argument with no value reads as
    /// its default.
    pub(in crate::model) fn validate(&self, definition: &DefinitionData) -> ModelResult {
        // One walk of the definition's entries (whose keys are unique), each finding its rows.
        // Every row must be matched by one, so the counts must agree.
        let mut matched = 0;
        for (entry, fields) in definition.entries() {
            for (_, key, current) in &self.0[self.rows(entry)] {
                matched += 1;
                let Some(field) = fields.iter().find(|f| &f.key == key) else {
                    return Err(ModelError(
                        "a Surface holds a value for an argument its definition lacks".into(),
                    ));
                };
                if field.control == Control::Text {
                    require(
                        matches!(current, CurrentValue::Text(_)),
                        "an argument holds the current value its control uses",
                    )?;
                } else {
                    let CurrentValue::Number(value) = current else {
                        return Err(ModelError(
                            "an argument holds the current value its control uses".into(),
                        ));
                    };
                    let snapped = field.spec().check(*value).map_err(ModelError)?;
                    require(
                        snapped == *value,
                        "argument value must be integral for a stepped control",
                    )?;
                }
            }
            self.check_spans(entry, fields)?;
        }
        require(
            matched == self.0.len(),
            "a Surface holds a value for an entry its definition lacks",
        )
    }
}

impl Project {
    /// Every Surface device with the definition it uses, in set order (tracks, outputs, Main).
    pub fn definition_users(&self) -> impl Iterator<Item = (DefinitionId, DeviceId)> + '_ {
        self.tracks
            .iter()
            .chain(&self.outputs)
            .chain([&self.main])
            .flat_map(|track| &track.devices)
            .filter_map(|device| Some((device.definition_id()?, device.id)))
    }

    /// The Surfaces that use definition `id`, each with the track (of any kind) that holds it, in
    /// set order: what a change to that definition must conform.
    pub fn users_of(&self, id: DefinitionId) -> Vec<(TrackId, DeviceId)> {
        self.tracks
            .iter()
            .chain(&self.outputs)
            .chain([&self.main])
            .flat_map(|track| {
                track
                    .devices
                    .iter()
                    .filter(move |device| device.definition_id() == Some(id))
                    .map(move |device| (track.id, device.id))
            })
            .collect()
    }

    /// Remove the definitions no Surface uses any more: what an edit that removed a definition's
    /// last user leaves behind, so the registry holds only definitions in use (decided
    /// 2026-12-06).
    pub(crate) fn remove_unused_definitions(&mut self) {
        if self.definitions.is_empty() {
            return;
        }
        let used: HashSet<DefinitionId> = self.definition_users().map(|(id, _)| id).collect();
        if self.definitions.iter().all(|d| used.contains(&d.id)) {
            return;
        }
        self.definitions.retain(|d| used.contains(&d.id));
    }
}
