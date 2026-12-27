//! Tab and Shift+Tab in a clip's name field, typed in the whole window's own field. The first set and what
//! is asked of it are what Live 12 did with the same clips on 2026-12-27.
use super::view::{CLIP_COLUMNS, SCENE_ROWS};
use super::*;
use crate::app::App;
use crate::device_chain::typing_tests::Window;
use crate::messages::{EditMessage, Message};
use iced::advanced::widget::{self, Operation, operation::Focusable};
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Rectangle, Vector};
use qtable_engine::engine::Engine;
use qtable_engine::model::{BeatTime, ClipId, LIVE_CLIP_PALETTE, Project, Scene};

const GROUP: TrackId = TrackId(107);

/// `tracks` clip tracks over `scenes` scenes, a clip in each of `clips` (track, scene), all counted from 1.
/// Each is named for its place, except those of track 3, which have no name.
fn project(tracks: u64, scenes: usize, clips: &[(u64, usize)]) -> Project {
    let mut project = Project {
        tracks: (1..=tracks)
            .map(|id| Track::new(TrackId(id), format!("T{id}"), scenes))
            .collect(),
        scenes: (1..=scenes as u64)
            .map(|id| Scene {
                id: SceneId(id),
                name: String::new(),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        ..Project::default()
    };
    for &(track, scene) in clips {
        let name = match track {
            3 => String::new(),
            _ => format!("{track}-{scene}"),
        };
        let id = ClipId(track * 100 + scene as u64);
        let clip = Clip::new(id, name, BeatTime(960), LIVE_CLIP_PALETTE[0]);
        project.tracks[track as usize - 1].slots[scene - 1].clip = Some(clip.unwrap());
    }
    project
}

/// The set of the check.
fn checked() -> Project {
    project(3, 4, &[(1, 1), (1, 2), (1, 4), (2, 1), (2, 3), (3, 4)])
}

fn at((track, scene): (u64, usize)) -> Selection {
    Selection {
        track: TrackId(track),
        slot: scene - 1,
    }
}

struct Naming(Window);

impl Naming {
    /// Command-R with the slots from `first` to `last` selected, `last` the one clicked last.
    fn over(project: Project, first: (u64, usize), last: (u64, usize)) -> Self {
        let app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        let mut naming = Self(Window::new(app));
        naming.select(first, last);
        naming
            .0
            .chord(Key::Character("r".into()), Modifiers::COMMAND);
        naming
    }

    fn on(project: Project, clip: (u64, usize)) -> Self {
        Self::over(project, clip, clip)
    }

    fn select(&mut self, first: (u64, usize), last: (u64, usize)) {
        let (from, to) = (at(first), at(last));
        self.send(Message::Grid(Action::Select(from.track, from.slot)));
        if from != to {
            self.send(Message::Grid(Action::ClickClip {
                track: to.track,
                slot: to.slot,
                range: true,
            }));
        }
    }

    fn send(&mut self, message: Message) {
        let task = crate::update::update(&mut self.0.app, message);
        self.0.task(task);
    }

    fn tab(&mut self) {
        self.0.key(Key::Named(Named::Tab));
    }

    fn shift_tab(&mut self) {
        self.0.chord(Key::Named(Named::Tab), Modifiers::SHIFT);
    }

    /// The clip's name in the set.
    fn name(&self, clip: (u64, usize)) -> &str {
        let at = at(clip);
        &self.0.app.project().clip(at.track, at.slot).unwrap().name
    }

    /// The field has the keyboard, on `clip` and holding its name, and that clip alone is selected.
    #[track_caller]
    fn is_on(&mut self, clip: (u64, usize)) {
        let app = &self.0.app;
        assert_eq!(app.clip_actions.renaming, Some(at(clip)));
        assert_eq!(app.clip_actions.draft, self.name(clip));
        assert_eq!(app.selection.clip, Some(at(clip)));
        assert_eq!(app.selection.selected_clips(app.project()), [at(clip)]);
        assert!(self.look().field.is_some(), "the field has the keyboard");
    }

    fn undo(&mut self) {
        let _ = crate::undo::update(&mut self.0.app, crate::undo::Step::Undo);
    }

    fn look(&mut self) -> Look {
        let mut look = Look::default();
        self.0.operate(&mut look);
        look
    }

    /// Whether all of the field shows in the scrolled grid.
    fn field_shows(&mut self) -> bool {
        let look = self.look();
        let (field, (across, x), (down, y)) = (
            look.field.unwrap(),
            look.columns.unwrap(),
            look.rows.unwrap(),
        );
        let shown = field - Vector::new(x, y);
        shown.x >= across.x
            && shown.x + shown.width <= across.x + across.width
            && shown.y >= down.y + HEADER_H
            && shown.y + shown.height <= down.y + down.height
    }
}

/// The name field that has the keyboard, and where the grid's scrolled parts are and how far they have gone.
#[derive(Default)]
struct Look {
    field: Option<Rectangle>,
    columns: Option<(Rectangle, f32)>,
    rows: Option<(Rectangle, f32)>,
}

impl Operation for Look {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn focusable(&mut self, id: Option<&widget::Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() && id == Some(&crate::clip_actions::rename_editor_id()) {
            self.field = Some(bounds);
        }
    }
    fn scrollable(
        &mut self,
        id: Option<&widget::Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn widget::operation::Scrollable,
    ) {
        if id == Some(&widget::Id::new(CLIP_COLUMNS)) {
            self.columns = Some((bounds, translation.x));
        } else if id == Some(&widget::Id::new(SCENE_ROWS)) {
            self.rows = Some((bounds, translation.y));
        }
    }
}

#[test]
fn tab_keeps_the_name_and_goes_along_the_scene_and_round() {
    let mut naming = Naming::on(checked(), (1, 1));
    naming.is_on((1, 1));
    naming.0.type_text("Intro");
    naming.tab();
    assert_eq!(naming.name((1, 1)), "Intro");
    naming.is_on((2, 1));
    // Its old name is selected, so typing replaces it.
    naming.0.type_text("Verse");
    naming.tab();
    assert_eq!(naming.name((2, 1)), "Verse");
    naming.is_on((1, 1));
    naming.shift_tab();
    naming.is_on((2, 1));
    naming.shift_tab();
    naming.is_on((1, 1));
    naming.0.key(Key::Named(Named::Enter));
    assert_eq!(naming.0.app.clip_actions.renaming, None);
}

/// What is typed in the frame of the Tab can't reach the next field: it goes nowhere, and never into the
/// name just left.
#[test]
fn keys_in_one_frame_with_tab_never_reach_the_name_it_leaves() {
    for back in [false, true] {
        let mut naming = Naming::on(checked(), (1, 1));
        let letter = |c: char| (Key::Character(c.to_string().into()), Modifiers::NONE);
        let held = if back {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        let keys = "verse".chars().map(letter);
        let keys = keys.chain([(Key::Named(Named::Tab), held), letter('c')]);
        naming.0.at_once(keys);
        assert_eq!(naming.name((1, 1)), "verse");
        assert_eq!(naming.name((2, 1)), "2-1");
        naming.is_on((2, 1));
        naming.0.type_text("chorus");
        naming.0.key(Key::Named(Named::Enter));
        assert_eq!(naming.name((2, 1)), "chorus");
    }
}

/// The app moves the field as it hears the Tab, not a turn later, when a key could have come between.
#[test]
fn the_field_is_on_the_next_clip_as_soon_as_the_app_hears_tab() {
    let mut naming = Naming::on(checked(), (1, 1));
    let _later = crate::update::update(&mut naming.0.app, Message::TabField(false));
    assert_eq!(naming.0.app.clip_actions.renaming, Some(at((2, 1))));
}

#[test]
fn shift_tab_goes_the_other_way_along_three_clips() {
    let mut naming = Naming::on(project(4, 1, &[(1, 1), (2, 1), (4, 1)]), (1, 1));
    for clip in [(4, 1), (2, 1), (1, 1), (4, 1)] {
        naming.shift_tab();
        naming.is_on(clip);
    }
    for clip in [(1, 1), (2, 1), (4, 1), (1, 1)] {
        naming.tab();
        naming.is_on(clip);
    }
}

#[test]
fn tab_passes_over_an_empty_slot_to_a_clip_with_no_name() {
    let mut naming = Naming::on(checked(), (1, 4));
    naming.tab();
    naming.is_on((3, 4));
    assert_eq!(naming.0.app.clip_actions.draft, "");
    naming.0.type_text("Out");
    naming.shift_tab();
    assert_eq!(naming.name((3, 4)), "Out");
    naming.is_on((1, 4));
}

#[test]
fn a_clip_alone_in_its_scene_keeps_the_field_and_the_new_name_selected() {
    let mut naming = Naming::on(checked(), (2, 3));
    naming.0.type_text("One");
    naming.tab();
    assert_eq!(naming.name((2, 3)), "One");
    naming.is_on((2, 3));
    naming.0.type_text("Two");
    naming.shift_tab();
    assert_eq!(naming.name((2, 3)), "Two");
    naming.is_on((2, 3));
}

#[test]
fn after_naming_several_clips_tab_names_one() {
    // Four clips, from (1,1) to (2,3).
    let mut naming = Naming::over(checked(), (1, 1), (2, 3));
    naming.0.type_text("All");
    naming.tab();
    for clip in [(1, 1), (1, 2), (2, 1), (2, 3)] {
        assert_eq!(naming.name(clip), "All");
    }
    assert_eq!(naming.name((1, 4)), "1-4", "not selected");
    naming.is_on((2, 3));
    naming.0.type_text("Own");
    naming.0.key(Key::Named(Named::Enter));
    assert_eq!(naming.name((2, 3)), "Own");
    assert_eq!(naming.name((1, 1)), "All", "the others keep theirs");
}

#[test]
fn tab_goes_to_a_clip_that_was_not_selected() {
    let mut naming = Naming::over(checked(), (1, 2), (1, 1));
    naming.0.type_text("Both");
    naming.tab();
    assert_eq!(naming.name((1, 1)), "Both");
    assert_eq!(naming.name((1, 2)), "Both");
    assert_eq!(naming.name((2, 1)), "2-1");
    naming.is_on((2, 1));
}

#[test]
fn each_rename_is_one_undo_step_and_escape_drops_only_the_name_being_typed() {
    let mut naming = Naming::over(checked(), (1, 2), (1, 1));
    let before = naming.0.app.project().clone();
    naming.0.type_text("Both");
    naming.tab();
    let both = naming.0.app.project().clone();
    naming.0.type_text("Verse");
    naming.tab();
    let verse = naming.0.app.project().clone();
    // Through (1,1), its name as it was: nothing to undo.
    naming.tab();
    naming.is_on((2, 1));
    naming.0.type_text("Dropped");
    naming.0.key(Key::Named(Named::Escape));
    assert_eq!(naming.0.app.clip_actions.renaming, None);
    assert_eq!(*naming.0.app.project(), verse, "the names made stay");
    naming.undo();
    assert_eq!(*naming.0.app.project(), both);
    naming.undo();
    assert_eq!(
        *naming.0.app.project(),
        before,
        "two clips go back together"
    );
}

#[test]
fn tab_passes_over_a_groups_slot_and_the_tracks_it_hides() {
    for folded in [false, true] {
        let mut set = project(3, 1, &[(1, 1), (2, 1), (3, 1)]);
        let mut group = Track::new_group(GROUP, "G", 1);
        group.fold_state = folded;
        set.insert_group(group, &[TrackId(2)]);
        let mut naming = Naming::on(set, (1, 1));
        naming.tab();
        if !folded {
            naming.is_on((2, 1));
            naming.tab();
        }
        naming.is_on((3, 1));
        naming.tab();
        naming.is_on((1, 1));
    }
}

#[test]
fn the_grid_scrolls_to_the_field() {
    let mut naming = Naming::on(project(30, 60, &[(1, 40), (30, 40)]), (1, 40));
    assert!(naming.field_shows());
    naming.tab();
    naming.is_on((30, 40));
    assert!(naming.field_shows(), "thirty tracks along");
    // The rows wheeled away under the field: its scene is the one shown last, and still comes back.
    let task = scroll_scenes(0.0);
    naming.0.task(task);
    naming.send(Message::Grid(Action::ScrollScenes { offset: 0 }));
    assert!(!naming.field_shows());
    naming.tab();
    naming.is_on((1, 40));
    assert!(naming.field_shows(), "back home, in a scene out of view");
}

#[test]
fn a_typed_message_and_a_tracks_or_scenes_name_leave_tab_as_it_was() {
    let mut naming = Naming::on(checked(), (1, 1));
    naming.0.key(Key::Named(Named::Escape));
    // An empty slot, with a clip on its left.
    naming.select((2, 2), (2, 2));
    naming.0.key(Key::Character("/".into()));
    naming.0.type_text("go");
    naming.tab();
    assert_eq!(naming.0.app.clip_actions.renaming, Some(at((2, 2))));
    assert_eq!(naming.0.app.clip_actions.draft, "/go");
    assert_eq!(naming.0.app.selection.clip, Some(at((2, 2))));
    naming.0.key(Key::Named(Named::Escape));
    for begin in [
        EditMessage::BeginRenameHeader(TrackId(1)),
        EditMessage::BeginRenameScene(SceneId(1)),
    ] {
        naming.send(Message::Edit(begin));
        let target = naming.0.app.header_actions.renaming;
        assert!(target.is_some());
        naming.0.type_text("New");
        naming.tab();
        let app = &naming.0.app;
        assert_eq!(app.clip_actions.renaming, None, "{target:?}");
        assert_eq!(app.header_actions.renaming, target);
        naming.0.key(Key::Named(Named::Escape));
    }
}
