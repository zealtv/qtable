use super::*;

/// Stable device-local key; never an index into a reordered parameter list.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ParameterKey(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeviceRef {
    Chain(DeviceId),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParameterRef {
    pub track: TrackId,
    pub device: DeviceRef,
    pub key: ParameterKey,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldRef {
    pub parameter: ParameterRef,
    pub field: FieldKey,
}
#[cfg(test)]
mod tests;
