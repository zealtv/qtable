//! The text lit as it plays: the step each row has reached, each hit, and the message of each line that sends.
//!
//! On each Tick the tab takes what the scheduler noted of its clip (`Engine::script_hits`), and where the clip's rows
//! stand (`Engine::script_place`). Both say which text they are of, since an edit may wait for its beat, or have come in
//! while a late output still plays the one before. That text is read here again, for where its marks stand, and its
//! lines are found in the page as it is typed now (`changed::kept`). So a line that differs from what is heard stays
//! dark, and typing moves the lights with their lines.
//!
//! With Highlight off, or no Script tab on screen, the scheduler is told to note nothing and nothing here is kept.
use super::changed::{Changed, kept};
use super::mistakes::bytes;
use crate::app::App;
use crate::control::Theme;
use crate::control::tall_text::Lit;
use iced::Color;
use qtable_engine::activity::{FADE_WINDOW, ScriptHit};
use qtable_engine::model::ClipId;
use qtable_engine::scheduler::ScriptPlace;
use qtable_engine::script::{self, Program, Spot};
use qtable_engine::source::KeyId;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a hit shows: most of a sixteenth at 120, so that the next one shows apart from it.
const HIT: Duration = Duration::from_millis(110);
/// How many texts are kept as read: the one that sounds, the one that waits, and those an output that is late may
/// still play.
const TEXTS: usize = 4;

/// What lights the page of the clip whose tab shows.
#[derive(Default)]
pub(super) struct Lights {
    clip: Option<ClipId>,
    /// The one used last first.
    texts: Vec<Text>,
    place: Option<ScriptPlace>,
    /// When each mark, and each name it came through, was last hit.
    hits: HashMap<(KeyId, Spot), Instant>,
    /// When each message last went.
    sends: HashMap<(KeyId, Spot), Instant>,
    /// When all this was so.
    now: Option<Instant>,
}

/// A text that is heard, or was, as it was read.
struct Text {
    script: String,
    id: KeyId,
    /// None for one that doesn't play.
    program: Option<Arc<dyn Program>>,
    lines: Vec<String>,
    /// Where each of its lines stands in the page, for the text the page had. Kept by that text itself, since another
    /// page may take this one's place and have come to the same revision.
    stands: RefCell<Option<(Rc<Changed>, Stands)>>,
}

type Stands = Rc<Vec<Option<usize>>>;

impl Text {
    fn new(script: &str) -> Self {
        let line = |line: &str| line.strip_suffix('\r').unwrap_or(line).to_owned();
        Self {
            script: script.to_owned(),
            id: KeyId::of(script),
            program: script::read(script).ok(),
            lines: script.split('\n').map(line).collect(),
            stands: RefCell::default(),
        }
    }

    fn stands(&self, page: &Rc<Changed>) -> Stands {
        let mut held = self.stands.borrow_mut();
        if let Some((_, stands)) = held.as_ref().filter(|(of, _)| Rc::ptr_eq(of, page)) {
            return stands.clone();
        }
        let mut stands = vec![None; self.lines.len()];
        for (line, was) in kept(&self.lines.join("\n"), &page.text)
            .into_iter()
            .enumerate()
        {
            if let Some(was) = was {
                stands[was] = Some(line);
            }
        }
        let stands = Rc::new(stands);
        *held = Some((page.clone(), stands.clone()));
        stands
    }
}

impl Lights {
    /// Keeps `script` among the texts as read: a page's own, or the one that sounds while it waits.
    pub(super) fn know(&mut self, script: &str) {
        match self.texts.iter().position(|text| text.script == script) {
            Some(at) => self.texts[..=at].rotate_right(1),
            None => {
                self.texts.insert(0, Text::new(script));
                self.texts.truncate(TEXTS);
            }
        }
    }

    /// Where the rows stand at `now`, and what they have sent since the last call.
    pub(super) fn hear(&mut self, place: Option<ScriptPlace>, hits: &[ScriptHit], now: Instant) {
        (self.place, self.now) = (place, Some(now));
        for hit in hits {
            let text = self.texts.iter().find(|text| text.id == hit.text);
            let Some(program) = text.and_then(|text| text.program.as_ref()) else {
                continue;
            };
            if hit.begins
                && let Some(mark) = program.mark(hit.line, hit.mark)
            {
                let names = mark.through.iter().map(|(_, name)| *name);
                for spot in names.chain([mark.at]) {
                    self.hits.insert((hit.text, spot), hit.at);
                }
            }
            let sent = (0..u16::BITS as usize).filter(|place| hit.sent >> place & 1 == 1);
            for spot in sent.filter_map(|place| program.message(hit.line, place)) {
                self.sends.insert((hit.text, spot), hit.at);
            }
        }
        let lasts = |at: &Instant, long| now.saturating_duration_since(*at) < long;
        self.hits.retain(|_, at| lasts(at, HIT));
        self.sends.retain(|_, at| lasts(at, FADE_WINDOW));
    }

    /// Lets everything go dark.
    pub(super) fn clear(&mut self) {
        *self = Self {
            texts: std::mem::take(&mut self.texts),
            clip: self.clip,
            ..Self::default()
        };
    }

    /// The parts of `page`, as it is typed, that are lit: the hits over the steps.
    pub(super) fn lit(&self, theme: &Theme, page: &Rc<Changed>) -> Vec<Lit> {
        let Some(now) = self.now else {
            return vec![];
        };
        let mut lit = Vec::new();
        let mut light = |text: &Text, spot: Spot, look: (Option<Color>, Option<Color>, f32)| {
            let line = usize::from(spot.line).saturating_sub(1);
            let stands = text.stands(page).get(line).copied().flatten();
            if let (Some(stands), (wash, ink, level)) = (stands, look) {
                lit.push(Lit {
                    line: stands,
                    bytes: bytes(&text.lines[line], spot),
                    wash,
                    ink,
                    level,
                });
            }
        };
        let text = |id: KeyId| self.texts.iter().find(|text| text.id == id);
        if let Some(place) = self.place
            && let Some(text) = text(place.text)
            && let Some(program) = &text.program
        {
            for spot in program.reached(place.at, place.bar) {
                light(text, spot, (Some(theme.step_wash), None, 0.0));
            }
        }
        for ((id, spot), at) in &self.sends {
            let since = now.saturating_duration_since(*at);
            let level = 1.0 - since.as_secs_f32() / FADE_WINDOW.as_secs_f32();
            if let Some(text) = text(*id) {
                light(text, *spot, (None, Some(theme.activity_ink), level));
            }
        }
        for (id, spot) in self.hits.keys() {
            if let Some(text) = text(*id) {
                let look = (Some(theme.pad_hit), Some(theme.pad_hit_ink), 1.0);
                light(text, *spot, look);
            }
        }
        lit
    }
}

/// Takes what was played since the last Tick, for the tab that shows.
pub(crate) fn poll(app: &mut App) {
    let wanted = app.remote.highlight_script();
    let clip = wanted.then(|| super::in_sight(app)).flatten();
    app.engine.light_script(clip);
    let lights = &mut app.scripts.lights;
    if lights.clip != clip {
        *lights = Lights {
            clip,
            ..Lights::default()
        };
    }
    let Some((clip, page)) = clip.and_then(|clip| Some((clip, app.scripts.pages.get(&clip)?)))
    else {
        return;
    };
    let hits = app.engine.script_hits();
    if !app.snapshot.playing {
        // What a late output still sends isn't shown: a stop leaves nothing lit.
        lights.clear();
        return;
    }
    lights.know(&page.applied);
    if let Some(sounding) = &page.sounding {
        lights.know(sounding);
    }
    let now = Instant::now();
    lights.hear(app.engine.script_place(clip, now), &hits, now);
}

/// Switches the lighting for every clip, on this computer.
pub(super) fn switch(app: &mut App) {
    let on = !app.remote.highlight_script();
    if let Err(error) = app.remote.set_highlight_script(on) {
        app.status.show_error(error);
    }
    // At once, not on the next Tick: off and on again between two, what was sent before doesn't flash.
    app.engine.light_script(None);
    app.scripts.lights.clear();
}

/// What a picture or a measure shows, with no engine running: the page's rows at `at`, and of the messages and marks,
/// those `hits` names as (line, mark), each so long ago.
#[cfg(test)]
pub(crate) fn pretend(
    app: &mut App,
    clip: ClipId,
    at: qtable_engine::model::BeatTime,
    hits: &[(u16, u16, Duration)],
) {
    use qtable_engine::model::BeatTime;
    let applied = app.scripts.pages[&clip].applied.clone();
    let now = Instant::now();
    let text = KeyId::of(&applied);
    let hits = hits.iter().map(|(line, mark, ago)| ScriptHit {
        clip,
        text,
        line: *line,
        mark: *mark,
        sent: 0b1111,
        begins: true,
        at: now - *ago,
    });
    let hits: Vec<_> = hits.collect();
    let lights = &mut app.scripts.lights;
    lights.clip = Some(clip);
    lights.clear();
    if app.remote.highlight_script() {
        lights.know(&applied);
        let bar = BeatTime::from_beats(4).unwrap();
        lights.hear(Some(ScriptPlace { text, at, bar }), &hits, now);
    }
}
