//! The step each row has reached at a beat, for whoever lights the text as it plays. It walks the steps as
//! they are typed, so a long count costs no more than a short one, and it goes by [`super::lay`]'s rules for
//! where a step begins. Floats do here: nothing is sent by it.
use super::super::Spot;
use super::super::beats::Beats;
use super::play::Row;
use super::seq::{Node, Seq};
use crate::model::{BeatTime, TICKS_PER_BEAT};

/// Where each of `rows` stands `at` ticks after the beat they count from, each place once.
pub(super) fn reached(rows: &[Row], at: BeatTime, bar: Beats) -> Vec<Spot> {
    // A mark falls on the tick nearest to it, which may be up to half a tick before it.
    let beats = (at.0 as f64 + 0.5) / TICKS_PER_BEAT as f64;
    let mut spots = Vec::new();
    for row in rows {
        let length = row.length.unwrap_or(bar).as_f64();
        let mut walk = Walk {
            swing: row.swing.as_f64(),
            spots: &mut spots,
        };
        walk.seq(&row.steps, (beats / length).fract(), true);
    }
    spots
}

struct Walk<'s> {
    swing: f64,
    spots: &'s mut Vec<Spot>,
}

impl Walk<'_> {
    /// The step of `seq` that stands `part` of the way through it. `pairs` says that swing moves its steps.
    fn seq(&mut self, seq: &Seq, part: f64, pairs: bool) {
        let count = seq.places.len();
        let swing = if pairs && !seq.names { self.swing } else { 0.0 };
        let edge = |index: usize| {
            let late = if index % 2 == 1 && index < count {
                swing
            } else {
                0.0
            };
            index as f64 + late
        };
        let at = part * count as f64;
        let mut index = (at as usize).min(count.saturating_sub(1));
        if at < edge(index) {
            index -= 1;
        }
        let Some(place) = seq.places.get(index) else {
            return;
        };
        let tie = usize::try_from(seq.tie).unwrap_or(usize::MAX);
        let Some(last) = seq.steps.last() else { return };
        // The holds a row opens with carry on what it ends on.
        let (node, from, to, at) = if index < tie {
            let from = count - usize::try_from(last.span).unwrap_or(count).min(count);
            (&last.node, from, count + tie, at + count as f64)
        } else {
            let mut from = tie;
            let mut found = None;
            for step in &seq.steps {
                let to = from + usize::try_from(step.span).unwrap_or(count);
                if index < to {
                    let over = if to >= count { tie } else { 0 };
                    found = Some((&step.node, from, to + over, at));
                    break;
                }
                from = to;
            }
            let Some(found) = found else { return };
            found
        };
        // The end of what is held over the loop is an edge of the next pass.
        let end = if to > count {
            count as f64 + edge(to - count)
        } else {
            edge(to)
        };
        let inside = (at - edge(from)) / (end - edge(from));
        self.node(node, *place, inside.clamp(0.0, 1.0));
    }

    /// `node`, whose step is typed at `place`, `part` of the way through it.
    fn node(&mut self, node: &Node, place: Spot, part: f64) {
        match node {
            Node::Rest | Node::Hit(_) => self.light(place),
            Node::Group(seq) => self.seq(seq, part, false),
            Node::Count(node, count) => self.node(node, place, (part * *count as f64).fract()),
            Node::Ref { seq, .. } => {
                self.light(place);
                self.seq(seq, part, true);
            }
        }
    }

    fn light(&mut self, place: Spot) {
        if !self.spots.contains(&place) {
            self.spots.push(place);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::model::{BeatTime, Draw, TICKS_PER_BEAT};
    use crate::script::{Emit, Outputs, Program, Run, Spot, Stretch, Turn, read};

    const BAR: BeatTime = BeatTime(4 * TICKS_PER_BEAT);

    /// The text's lines with what is lit `beats` after the launch, and the rest as dots.
    fn lit(text: &str, beats: f64) -> Vec<String> {
        let program = read(text).unwrap();
        let at = BeatTime((beats * TICKS_PER_BEAT as f64).round() as u64);
        let spots = program.reached(at, BAR);
        let shown = |(number, line): (usize, &str)| {
            let lit = |column: u32| {
                let on = |spot: &Spot| {
                    usize::from(spot.line) == number + 1 && (spot.from..=spot.to).contains(&column)
                };
                spots.iter().any(on)
            };
            (1..)
                .zip(line.chars())
                .map(|(column, c)| if lit(column) { c } else { '·' })
                .collect()
        };
        let lines: Vec<String> = text.split('\n').enumerate().map(shown).collect();
        lines
            .iter()
            .map(|line| line.trim_end_matches('·').to_owned())
            .collect()
    }

    #[test]
    fn each_step_of_a_row_is_reached_in_turn_rests_and_holds_too() {
        for (beats, shown) in [
            (0.0, "x"),
            (0.99, "x"),
            (1.0, "·."),
            (2.0, "··x"),
            (3.0, "···_"),
            (3.999, "···_"),
            (4.0, "x"),
            (4001.0, "·."),
        ] {
            assert_eq!(lit("x.x_ /a", beats), [shown], "{beats}");
        }
    }

    #[test]
    fn brackets_counts_and_names_are_gone_into() {
        let text = "k = x.\nc3 (e3 g3) k x*4 /a";
        for (beats, first, second) in [
            (0.0, "", "c3"),
            (1.0, "", "····e3"),
            (1.5, "", "·······g3"),
            (2.0, "····x", "···········k"),
            (2.5, "·····.", "···········k"),
            (3.1, "", "·············x*4"),
            (3.9, "", "·············x*4"),
        ] {
            assert_eq!(lit(text, beats), [first, second], "{beats}");
        }
        // A name counted runs through its steps each time.
        assert_eq!(lit("k = x.\nk*2 . /a", 0.6), ["·····.", "k*2"]);
        assert_eq!(lit("k = x.\nk*2 . /a", 1.1), ["····x", "k*2"]);
    }

    #[test]
    fn swing_and_what_is_held_over_the_loop_keep_to_the_marks() {
        let text = "x.x. in 2 swing 1/2 /a";
        assert_eq!(lit(text, 0.7), ["x"]);
        assert_eq!(lit(text, 0.75), ["·."]);
        assert_eq!(lit(text, 1.0), ["··x"]);
        for (beats, shown) in [(0.0, "_"), (1.0, "·x"), (3.0, "···x")] {
            assert_eq!(lit("_x.x /a", beats), [shown], "{beats}");
        }
    }

    /// What a text plays in so many beats, a quarter at a time.
    fn hits(program: &dyn Program, beats: u64) -> Vec<Emit> {
        let (mut script, mut run) = (program.start(BAR), Run::new(&Draw::default()));
        let outputs = Outputs {
            count: 1,
            frames: 30.0,
        };
        let quarter = TICKS_PER_BEAT / 4;
        let quarters = (0..beats * 4).flat_map(|n| {
            let stretch = Stretch {
                from: BeatTime(n * quarter),
                to: BeatTime((n + 1) * quarter),
                place: None,
                seconds: n as f64 / 8.0,
                tempo: 120.0,
            };
            let mut turn = Turn::new(program, stretch, &[], Draw::default(), outputs, &mut run);
            script.render(&mut turn);
            turn.finish().0
        });
        quarters.collect()
    }

    /// Every mark is reached at the very tick it plays on, whatever the row divides its beats by.
    #[test]
    fn a_mark_is_reached_on_its_own_tick() {
        for text in [
            "xxxxxxx /a",
            "xxxxx in 3 swing 1/3 /a",
            "x (xxx) x*5 in 7/3 /a",
        ] {
            let program = read(text).unwrap();
            let hits = hits(&*program, 40);
            assert!(hits.len() > 50, "{text}");
            for emit in hits {
                let mark = program.mark(emit.line, emit.mark).unwrap().at;
                let reached = program.reached(emit.at, BAR);
                assert!(
                    reached.contains(&mark),
                    "{text} at {:?}: {reached:?}",
                    emit.at
                );
            }
        }
    }

    #[test]
    fn two_rows_at_one_step_of_a_name_light_it_once() {
        let program = read("k = x.\nk /a\nk /b").unwrap();
        assert_eq!(program.reached(BeatTime(0), BAR).len(), 3);
    }

    #[test]
    fn a_message_is_found_without_its_comment() {
        let text = "x. /a {hit.n} -- one\n  /b 2";
        let program = read(text).unwrap();
        let spot = |place| {
            program
                .message(1, place)
                .map(|at| (at.line, at.from, at.to))
        };
        assert_eq!(spot(0), Some((1, 4, 13)));
        assert_eq!(spot(1), Some((2, 3, 6)));
        assert_eq!(spot(2), None);
    }
}
