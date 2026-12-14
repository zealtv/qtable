//! Parameter controllers share clip address and route resolution, and the track valve: a muted
//! or soloed-away source sends no parameter OSC (2026-10-22).
use super::*;

impl Project {
    /// Where an enabled parameter is configured to send, whatever its source's Activator and
    /// Solo: validation and notices read this, so muting never changes what a set may hold.
    pub fn parameter_recipients(&self, target: &ParameterRef) -> Vec<&Track> {
        if !self.parameter(target).is_some_and(|p| p.enabled) || !self.parameter_has_address(target)
        {
            return Vec::new();
        }
        self.parameter_outputs(target.track)
    }

    /// Whether the parameter has an address to send to. A generator's parameter has none: it
    /// shapes the device's stream and sends nothing itself, so it has no recipients, no send slot
    /// and no stored output to check.
    pub fn parameter_has_address(&self, target: &ParameterRef) -> bool {
        self.track(target.track)
            .and_then(|track| track.host(&self.definitions, target.device))
            .is_some_and(|host| host.address_piece(&target.key).is_some())
    }

    /// The destination rule shared by parameter slots and exact envelope jumps. Device
    /// enablement and the source valve belong to slot eligibility, so a voice's jump cursors
    /// keep advancing while either is off, and reopening resumes without a backlog.
    pub(crate) fn parameter_outputs(&self, source: TrackId) -> Vec<&Track> {
        let Some(track) = self.track(source) else {
            return Vec::new();
        };
        if track.capabilities().destination {
            return if track.accepts_sends() {
                vec![track]
            } else {
                Vec::new()
            };
        }
        self.routed_outputs(source)
            .filter(|output| output.mixer.active)
            .collect()
    }
    pub fn parameter_address(&self, target: &ParameterRef, output: TrackId) -> Option<String> {
        let piece = self
            .track(target.track)?
            .host(&self.definitions, target.device)?
            .address_piece(&target.key)?;
        self.resolve_event_address(target.track, output, &piece)
    }

    /// Where every parameter of `source` sends now, with what the track and the receiver decide
    /// for all of them: the address namespace and the delay. Empty while the source's valve is
    /// shut. A parameter still needs to be enabled and have an address to use a route
    /// (`parameter_recipients`); the rest is the same for each, so it is worked out once.
    pub(crate) fn parameter_routes(&self, source: TrackId) -> Vec<ParameterRoute> {
        if !self.source_sends(source) {
            return Vec::new();
        }
        self.parameter_outputs(source)
            .into_iter()
            .filter_map(|output| {
                Some(ParameterRoute {
                    output: output.id,
                    namespace: self.inherited_path(source, output.id, PathLevel::Under)?,
                    delay_ms: self.send_delay_ms(source, output.id),
                })
            })
            .collect()
    }
}

/// One receiver a source's parameters send to.
pub(crate) struct ParameterRoute {
    pub output: TrackId,
    namespace: String,
    pub delay_ms: f64,
}
impl ParameterRoute {
    /// The address a parameter's piece resolves to at this receiver, as
    /// `Project::parameter_address` finds it.
    pub fn address(&self, piece: &OscAddress) -> String {
        resolve_address(&self.namespace, piece)
    }
}
