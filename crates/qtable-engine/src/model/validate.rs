//! Cross-reference, structure and OSC address validation.
use super::*;
#[cfg(test)]
thread_local! {
    static STORED_VALIDATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static STORED_CHECKS: std::cell::Cell<StoredChecks> =
        const { std::cell::Cell::new(StoredChecks { tracks: 0, definitions: 0 }) };
}

/// Test only: what the stored validations since the last `take_stored_checks` walked in full.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StoredChecks {
    /// Strips (tracks, outputs and Main) whose own contents were checked.
    pub tracks: usize,
    /// Definitions whose entries were checked.
    pub definitions: usize,
}

#[cfg(test)]
pub(super) fn count_definition() {
    count_check(|checks| checks.definitions += 1);
}

#[cfg(test)]
fn count_check(add: impl FnOnce(&mut StoredChecks)) {
    STORED_CHECKS.with(|checks| {
        let mut now = checks.get();
        add(&mut now);
        checks.set(now);
    });
}

impl Project {
    pub fn validate(&self) -> ModelResult {
        self.validate_with(validate_address, None)
    }

    /// Test only: how many stored validations ran since the last call, then reset.
    #[cfg(test)]
    pub(crate) fn take_stored_validations() -> usize {
        STORED_VALIDATIONS.with(|count| count.replace(0))
    }

    /// Test only: the tracks and definitions the stored validations walked since the last call.
    #[cfg(test)]
    pub(crate) fn take_stored_checks() -> StoredChecks {
        STORED_CHECKS.with(|checks| checks.take())
    }

    /// Validate the previous file invariants, retaining newly invalid paths so clients can
    /// display and repair them one field at a time.
    pub(crate) fn validate_stored(&self) -> ModelResult {
        #[cfg(test)]
        STORED_VALIDATIONS.with(|count| count.set(count.get() + 1));
        self.validate_with(validate_stored_address, None)
    }

    /// `validate_stored` for a project that differs from `previous` by an edit: what an edit
    /// left alone isn't walked again (decided 2026-12-06). `previous` must itself have passed
    /// `validate_stored` (or this); the answer then equals `validate_stored`'s.
    ///
    /// Whole-project checks (unique ids, groups, routes, mappings, colours) always run: they are
    /// linear in tracks and clips and cheap. What is skipped is the work that grows with a
    /// track's contents: its Surfaces' values against their definitions, its parameters' outputs
    /// and delays, its clips, and each definition's entries. A strip is skipped only when it is
    /// the very `Arc` `previous` holds, every definition its Surfaces use is too, and nothing it
    /// is checked against (scenes, outputs, Main, the groups above it) moved. `Arc` identity can
    /// only say "unchanged" when nothing was written; any write copies, so a doubt re-checks.
    pub(crate) fn validate_stored_since(&self, previous: &Project) -> ModelResult {
        #[cfg(test)]
        STORED_VALIDATIONS.with(|count| count.set(count.get() + 1));
        self.validate_with(validate_stored_address, Some(previous))
    }

    fn validate_with(
        &self,
        address: fn(&str) -> ModelResult,
        since: Option<&Project>,
    ) -> ModelResult {
        let unchanged = since.map(|previous| Unchanged::new(self, previous));
        Tempo::new(self.tempo.bpm())?;
        TimeSignature::new(
            self.time_signature.numerator(),
            self.time_signature.denominator(),
        )?;
        if let GlobalQuantisation::Value(value) = self.global_quantisation {
            value.validate()?;
        }
        self.validate_colours()?;
        self.validate_strip_ids()?;
        let output_ids = unique_ids(self.destinations().map(|o| o.id), "output")?;
        unique_ids(self.tracks.iter().map(|t| t.id), "track")?;
        let scene_ids = unique_ids(self.scenes.iter().map(|s| s.id), "scene")?;
        unique_ids(
            self.tracks
                .iter()
                .flat_map(|t| &t.slots)
                .filter_map(|s| s.clip.as_ref().map(|c| c.id)),
            "clip",
        )?;
        unique_ids(
            self.tracks
                .iter()
                .chain(&self.outputs)
                .chain([&self.main])
                .flat_map(|track| track.devices.iter().map(|device| device.id)),
            "device",
        )?;
        self.validate_output_tracks()?;
        self.validate_main()?;
        self.validate_definitions_with(address, since.map(|p| &p.definitions))?;
        for track in self.tracks.iter().chain(&self.outputs).chain([&self.main]) {
            if unchanged.as_ref().is_some_and(|u| u.holds(self, track)) {
                continue;
            }
            #[cfg(test)]
            count_check(|checks| checks.tracks += 1);
            refuse_braces(track.path.as_str(), || {
                let kind = if track.capabilities().destination {
                    "output"
                } else if track.capabilities().foldable {
                    "group"
                } else {
                    "track"
                };
                format!("the Path of {kind} {:?}", track.name)
            })?;
            track.path.validate_with(address)?;
            track.validate_devices_with(&self.definitions, address)?;
            // One pass over the parameters, each read once: three keyed searches per parameter
            // made any edit of a shared definition cost a whole-set check (measured 2026-12-08).
            // A parameter's delay is its track's send delay to each output, the same for every
            // parameter, so it is checked once per output when any parameter could send: one that
            // is enabled and has an address, whatever its Send Mode, so that taking one off Off is
            // never refused for a delay.
            let mut sends = false;
            for (_, host) in track.hosts(&self.definitions) {
                for (parameter, piece) in host.addressed_parameters() {
                    // A parameter with no address keeps no output of its own to check.
                    if piece.is_some() {
                        refuse_braces(&parameter.output.address, || {
                            format!("the output path of a parameter on track {:?}", track.name)
                        })?;
                        parameter.output.validate_with(address)?;
                        sends |= parameter.enabled;
                    }
                }
            }
            if sends {
                for output in self.parameter_outputs(track.id) {
                    require(
                        self.send_delay_ms(track.id, output.id).abs() <= MAX_TRACK_DELAY_MS,
                        "combined parameter delay must be between -1000 and 1000 ms",
                    )?;
                }
            }
        }
        self.validate_groups()?;
        for (name, delay) in self
            .group_tracks()
            .map(|g| ("group", g.delay_ms))
            .chain([("Main", self.main.delay_ms)])
        {
            require(
                delay.is_finite() && delay.abs() <= MAX_TRACK_DELAY_MS,
                &format!("{name} delay must be between -1000 and 1000 ms"),
            )?;
        }
        for track in &self.tracks {
            if unchanged.as_ref().is_some_and(|u| u.holds(self, track)) {
                continue;
            }
            validate_route(&track.route, &output_ids)?;
            for output in self.routed_outputs(track.id) {
                require(
                    self.send_delay_ms(track.id, output.id).abs() <= MAX_TRACK_DELAY_MS,
                    "combined track, group and Main delay and output latency must be between -1000 and 1000 ms",
                )?;
            }
            require(track.delay_ms.is_finite(), "track delay must be finite")?;
            require(
                track.delay_ms.abs() <= MAX_TRACK_DELAY_MS,
                "track delay must be between -1000 and 1000 ms",
            )?;
            require(
                track.slots.len() == self.scenes.len(),
                "track must retain one slot per scene",
            )?;
            for clip in track.slots.iter().filter_map(|slot| slot.clip.as_ref()) {
                clip.validate()?;
                track.validate_clip(&self.definitions, clip)?;
                FollowMultiplier::new(
                    clip.follow_actions.multiplier.numerator(),
                    clip.follow_actions.multiplier.denominator(),
                )?;
                validate_actions(&clip.follow_actions.actions, &scene_ids)?;
            }
        }
        for scene in &self.scenes {
            validate_actions(&scene.follow_actions.actions, &scene_ids)?;
            if let Some(tempo) = scene.tempo {
                Tempo::new(tempo.bpm())?;
            }
            if let Some(signature) = scene.time_signature {
                signature.check_transport_range()?;
            }
        }
        self.validate_mappings()?;
        Ok(())
    }
}

impl Project {
    /// Each definition once, however many Surfaces use it, then that every definition has a user:
    /// an edit that removes a definition's last Surface removes the definition too, so the
    /// registry holds only definitions in use (decided 2026-12-06).
    fn validate_definitions_with(
        &self,
        address: fn(&str) -> ModelResult,
        previous: Option<&Definitions>,
    ) -> ModelResult {
        self.definitions.validate_with(address, previous)?;
        let used: HashSet<DefinitionId> = self.definition_users().map(|(id, _)| id).collect();
        require(
            self.definitions.iter().all(|d| used.contains(&d.id)),
            "every definition must be used by a Surface",
        )
    }
}

/// What `validate_stored_since` may skip: the strips, and definitions, that are the very `Arc`s
/// of an already validated project, with everything else a strip is checked against unmoved.
struct Unchanged<'a> {
    previous: &'a Project,
    strips: HashMap<TrackId, &'a Track>,
    /// Scene ids and output ids, which every track's clips and routes are checked against.
    frame_same: bool,
    /// Groups, outputs and Main that moved: a strip under, routed to or below one is re-checked
    /// for its combined delay.
    moved: HashSet<TrackId>,
    main_moved: bool,
}

impl<'a> Unchanged<'a> {
    fn new(project: &Project, previous: &'a Project) -> Self {
        let strips: HashMap<TrackId, &Track> = previous
            .tracks
            .iter()
            .chain(&previous.outputs)
            .chain([&previous.main])
            .map(|track| (track.id, track))
            .collect();
        let frame_same = previous
            .scenes
            .iter()
            .map(|s| s.id)
            .eq(project.scenes.iter().map(|s| s.id))
            && previous
                .outputs
                .iter()
                .map(|o| o.id)
                .eq(project.outputs.iter().map(|o| o.id));
        let moved = project
            .tracks
            .iter()
            .filter(|track| track.is_group())
            .chain(&project.outputs)
            .filter(|track| strips.get(&track.id).is_none_or(|old| !old.ptr_eq(track)))
            .map(|track| track.id)
            .collect();
        let main_moved = !previous.main.ptr_eq(&project.main);
        Self {
            previous,
            strips,
            frame_same,
            moved,
            main_moved,
        }
    }

    /// Whether `track` needs no check: it is as `previous` held it and so is all it depends on.
    fn holds(&self, project: &Project, track: &Track) -> bool {
        self.frame_same
            && !self.main_moved
            && self
                .strips
                .get(&track.id)
                .is_some_and(|old| old.ptr_eq(track))
            && track
                .devices
                .iter()
                .filter_map(Device::definition_id)
                .all(|definition| {
                    match (
                        project.definitions.get(definition),
                        self.previous.definitions.get(definition),
                    ) {
                        (Some(now), Some(then)) => now.ptr_eq(then),
                        _ => false,
                    }
                })
            && !project
                .ancestors(track.id)
                .filter_map(Ancestor::group)
                .any(|group| self.moved.contains(&group.id))
            && !project
                .resolved_route(track.id)
                .iter()
                .any(|output| self.moved.contains(output))
    }
}

fn unique_ids<T: Eq + std::hash::Hash>(
    ids: impl Iterator<Item = T>,
    kind: &str,
) -> ModelResult<HashSet<T>> {
    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(ModelError(format!("duplicate {kind} ID")));
        }
    }
    Ok(seen)
}

impl Project {
    fn validate_groups(&self) -> ModelResult {
        validate_group_shape(&self.tracks)
    }
}

/// Group tracks: groups may hold groups, in preorder (format 11 on), and each is followed
/// directly by all its members and holds no clips. Output references are not checked here; the
/// route pass in `validate_with` covers every track, so this reads only the track list.
pub(crate) fn validate_group_shape(tracks: &[Track]) -> ModelResult {
    validate_forest_shape(tracks)
}

fn validate_forest_shape(tracks: &[Track]) -> ModelResult {
    let topology = Topology::build(tracks)?;
    require(
        topology.childless_groups().next().is_none(),
        "track group must not be empty",
    )?;
    for track in tracks {
        if !track.is_group() {
            require(!track.fold_state, "only a group track can be folded")?;
            continue;
        }
        require_group_content(track)?;
        require(
            track.group.is_some() || !matches!(track.route, Route::Group),
            "group route cannot inherit a group",
        )?;
    }
    Ok(())
}

fn require_group_content(group: &Track) -> ModelResult {
    require(
        group.slots.iter().all(|s| s.clip.is_none()),
        "a group track cannot hold clips",
    )
}

pub(crate) fn validate_route(route: &Route, ids: &HashSet<TrackId>) -> ModelResult {
    if let Route::Outputs(outputs) = route {
        unique_ids(outputs.iter().copied(), "route output")?;
        require(
            outputs.iter().all(|id| ids.contains(id)),
            "missing output reference",
        )?;
    }
    Ok(())
}

pub(super) fn validate_actions(actions: &FollowActions, scenes: &HashSet<SceneId>) -> ModelResult {
    for action in [actions.action_a, actions.action_b] {
        if let FollowAction::Jump(id) = action {
            require(
                scenes.contains(&id),
                "follow action jumps to missing scene row",
            )?;
        }
    }
    Ok(())
}

impl Project {
    /// Live never shows black, so black (`Colour::UNSET`) never survives into a valid project.
    fn validate_colours(&self) -> ModelResult {
        let clips = self
            .tracks
            .iter()
            .flat_map(|t| &t.slots)
            .filter_map(|s| s.clip.as_ref());
        let colours = self
            .outputs
            .iter()
            .map(|o| o.colour)
            .chain(self.tracks.iter().map(|t| t.colour))
            .chain(clips.map(|c| c.colour));
        for colour in colours {
            require(!colour.is_unset(), "colour must not be black")?;
        }
        Ok(())
    }
}
