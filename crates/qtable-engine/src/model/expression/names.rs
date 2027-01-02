//! Every name an expression can be typed with, and what each is: the one table that completion
//! reads (built 2026-12-27), beside the grammar whose names they are. A test holds the table's names equal to
//! those the parser takes, so neither can drift from the other. The lines and examples are those of
//! `docs/expressions.md`, shortened.

/// What the names are listed under in the reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NameGroup {
    /// What is so at this hit: of the track's Surface, the hit, the clip and the set.
    Reads,
    Draws,
    Numbers,
    Maths,
    Time,
}

impl NameGroup {
    pub const ALL: [Self; 5] = [
        Self::Reads,
        Self::Draws,
        Self::Numbers,
        Self::Maths,
        Self::Time,
    ];
}

/// One name an expression can hold, and what a client says about it.
#[derive(Debug, PartialEq, Eq)]
pub struct Name {
    pub group: NameGroup,
    /// What completing it types: a read whole (`hit.n`), a scope with its dot (`surface.`), a
    /// function with its bracket open (`round(`).
    pub inserts: &'static str,
    /// How it is written in full: `rand(a, b)`.
    pub form: &'static str,
    /// The type it gives: `Int`, or in words where that hangs on what it holds (`the set's`).
    pub gives: &'static str,
    /// A few words, at most 40 characters.
    pub word: &'static str,
    /// What it does, in a sentence or two.
    pub line: &'static str,
    /// A message or a line that uses it.
    pub example: &'static str,
}

impl Name {
    /// The name as the parser reads it, without the bracket or the dot that completing it types.
    pub fn name(&self) -> &'static str {
        let end = self.inserts.find('(').unwrap_or(self.inserts.len());
        self.inserts[..end].trim_end_matches('.')
    }

    /// Whether it is a function.
    pub fn is_function(&self) -> bool {
        self.inserts.contains('(')
    }

    /// Whether it is a scope whose names follow its dot: the track's Surface says which.
    pub fn is_scope(&self) -> bool {
        self.inserts.ends_with('.')
    }
}

macro_rules! names {
    ($($group:ident { $($inserts:literal, $form:literal, $gives:literal, $word:literal, $line:literal, $example:literal;)* })*) => {
        &[$($(Name {
            group: NameGroup::$group,
            inserts: $inserts,
            form: $form,
            gives: $gives,
            word: $word,
            line: $line,
            example: $example,
        }),*),*]
    };
}

/// The names on offer, in the order they are listed: reads, then functions as the reference
/// orders them. `target.` and `path.`, the older words for `surface.` and `var.`, are read for good
/// and left out here.
pub const NAMES: &[Name] = names! {
    Reads {
        "surface.", "surface.key", "the parameter's", "a value on this track's Surface",
            "Reads a value from the Control Surface on this track, by its parameter's key.",
            "/fade {surface.opacity}";
        "var.", "var.name", "Int or String", "a variable of the Surface",
            "Reads a variable of the Control Surface on this track, by its name.",
            "/{var.box}/debug/id";
        "hit.n", "hit.n", "Int", "hits since the launch, from 0",
            "How many hits of this lane, or of this row in a script, have played since the launch, counting from 0.",
            "/{hit.n % 8}/on";
        "clip.phase", "clip.phase", "Float", "how far through the loop, 0 to 1",
            "How far through the clip's loop this hit sits, from 0 up to 1. The same on every pass.",
            "/level {mix(0.2, 0.8, clip.phase)}";
        "clip.beat", "clip.beat", "Float", "beats since the clip was launched",
            "Beats since the clip was launched, at this hit. It runs on through every pass.",
            "/level {0.5 + 0.5 * sin(clip.beat / 16)}";
        "set.beat", "set.beat", "Float", "the set's own beat",
            "The set's own beat at this hit. Two clips launched at different moments read the same number.",
            "/level {sin(set.beat / 16)}";
        "set.tempo", "set.tempo", "Float", "beats per minute at this hit",
            "The tempo at this hit's beat, in beats per minute. It follows a change of tempo by hand or by a scene.",
            "/lfo/rate {set.tempo / 60}";
    }
    Draws {
        "pick(", "pick(set)", "the set's", "one of a set, chosen evenly",
            "One value of the set, chosen evenly, at each send.",
            "/preset/load {pick(intro, verse)}";
        "shuffle(", "shuffle(set)", "the set's", "each value once, then a new order",
            "Every value of the set once in a random order, then a new order.",
            "/{shuffle(0..48)}/debug/id";
        "step(", "step(set)", "the set's", "the values in order, one per hit",
            "The set's values in the order typed, one per hit of its lane, or of its row in a script, then again from the first.",
            "/cue/go {step(1..8)}";
        "rand(", "rand(a, b)", "Int or Float", "a number between two bounds",
            "A number between two bounds: an Int where both are whole, both ends included, else a Float.",
            "/level {rand(0.2, 0.8)}";
        "chance(", "chance(percent)", "Bool", "true that often",
            "A Bool: true about as often as the percentage says, else false, drawn at each send.",
            "/strobe {chance(25)}";
    }
    Numbers {
        "min(", "min(a, b, …)", "Int or Float", "the smallest",
            "The smallest of two numbers or more; an Int if all are, else a Float.",
            "/x {min(pick(0..9), 4)}";
        "max(", "max(a, b, …)", "Int or Float", "the largest",
            "The largest of two numbers or more; an Int if all are, else a Float.",
            "/x {max(0, pick(-3..3))}";
        "clamp(", "clamp(x, low, high)", "Int or Float", "x held between two bounds",
            "x held between the bounds, in either order; an Int if all three are, else a Float.",
            "/{clamp(pick(0..20) - 10, 0, 7)}/on";
        "scale(", "scale(x, a, b, c, d)", "Float", "x moved from a..b onto c..d",
            "x moved from the range a to b onto c to d, not clamped.",
            "/x {scale(pick(0..127), 0, 127, 0, 1)}";
        "round(", "round(x)", "Int", "the nearest whole number",
            "The nearest whole number, a half going away from 0.",
            "/vel {round(scale(rand(0, 1.0), 0, 1, 40, 127))}";
        "floor(", "floor(x)", "Int", "the whole number at or below",
            "The whole number at or below x: floor(-2.5) is −3.",
            "/x {floor(rand(0, 8.0))}";
        "ceil(", "ceil(x)", "Int", "the whole number at or above",
            "The whole number at or above x: ceil(-2.5) is −2.",
            "/x {ceil(rand(0, 8.0))}";
        "int(", "int(x)", "Int", "the whole number towards 0",
            "The whole number towards 0: int(-2.7) is −2.",
            "/x {int(rand(-8.0, 8.0))}";
        "float(", "float(x)", "Float", "the same number as a Float",
            "The same number as a Float.",
            "/x {float(pick(1..4))}";
        "abs(", "abs(x)", "x's", "x without its sign",
            "The same number without its sign: abs(-2.5) is 2.5.",
            "/x {abs(pick(-3..3))}";
    }
    Maths {
        "sin(", "sin(x)", "Float", "sine; x counts cycles",
            "The sine of x, which counts cycles: sin(0.25) is 1.",
            "/pos {sin(pick(0..7) / 8)}";
        "cos(", "cos(x)", "Float", "cosine; x counts cycles",
            "The cosine of x, which counts cycles: cos(0.5) is −1.",
            "/pos {cos(pick(0..7) / 8)}";
        "tan(", "tan(x)", "Float", "tangent; x counts cycles",
            "The tangent of x, which counts cycles: tan(0.125) is 1. It has no value at an odd quarter.",
            "/x {tan(clip.phase / 8)}";
        "sqrt(", "sqrt(x)", "Float", "the square root",
            "The square root of x: sqrt(16) is 4.0. It has no value below 0.",
            "/x {sqrt(rand(0, 1.0))}";
        "pow(", "pow(x, y)", "Float", "x to the y",
            "x to the y: pow(2, 3) is 8.0.",
            "/gain {pow(rand(0, 1.0), 2)}";
        "exp(", "exp(x)", "Float", "e to the x",
            "e to the x: exp(1) is 2.7182817.",
            "/x {exp(rand(0, 1.0))}";
        "log(", "log(x), log(x, base)", "Float", "the natural log, or to a base",
            "The natural log of x, or to a base: log(8, 2) is 3.0. It has no value at 0 or below.",
            "/x {log(pick(1..8), 2)}";
        "pi()", "pi()", "Float", "3.1415927",
            "3.1415927. It takes its brackets: a bare pi is text.",
            "/angle {clip.phase * 2 * pi()}";
        "mix(", "mix(a, b, t)", "Float", "from a at t = 0 to b at t = 1",
            "From a at t = 0 to b at t = 1, not clamped: mix(0.2, 0.8, 0.5) is 0.5.",
            "/level {mix(0.2, 0.8, rand(0, 1.0))}";
        "sign(", "sign(x)", "Int", "−1, 0 or 1",
            "−1, 0 or 1, as x is below 0, 0 or above it: sign(-3) is −1.",
            "/x {sign(pick(-3..3))}";
        "not(", "not(x)", "Bool", "true where x is false or 0",
            "true where x is false or 0, else false.",
            "surface.strobe = not(surface.strobe)";
    }
    Time {
        "ms(", "ms(beats)", "Float", "that many beats, in milliseconds",
            "How long that many beats last, in milliseconds, at the tempo of the send.",
            "/delay/time {ms(0.75)}";
        "sec(", "sec(beats)", "Float", "that many beats, in seconds",
            "How long that many beats last, in seconds, at the tempo of the send.",
            "/fade {sec(8)}";
        "beats(", "beats(ms)", "Float", "that many milliseconds, in beats",
            "How many beats that many milliseconds last, at the tempo of the send.",
            "/fade/beats {beats(1500)}";
    }
    Draws {
        "truepick(", "truepick(set)", "the set's", "pick, different every session",
            "As pick, drawing differently every session.",
            "/preset/load {truepick(intro, verse)}";
        "trueshuffle(", "trueshuffle(set)", "the set's", "shuffle, different every session",
            "As shuffle, drawing differently every session.",
            "/{trueshuffle(0..48)}/debug/id";
        "truerand(", "truerand(a, b)", "Int or Float", "rand, different every session",
            "As rand, drawing differently every session.",
            "/level {truerand(0.2, 0.8)}";
        "truechance(", "truechance(percent)", "Bool", "chance, different every session",
            "As chance, drawing differently every session.",
            "/strobe {truechance(25)}";
    }
};

/// What a script's row lends its messages ([`super::RowRead`]), on offer beside `hit.n` in a script and nowhere
/// else: in a clip's own message they mean nothing, and the parser refuses them.
pub const ROW_NAMES: &[Name] = names! { Reads {
    "hit.note", "hit.note", "Int", "the note of this mark",
        "The note this mark sends, from 0 to 127. In a script's rows only.",
        "c3 e3 g3 /synth {hit.note}";
    "hit.value", "hit.value", "the row's", "the number of this mark",
        "The number in the row, or where a ramp has got to at this hit. In a script's rows only.",
        "1 2 3 4 /scene {hit.value}";
    "hit.length", "hit.length", "Float", "beats to the end of the step",
        "How long this hit's step lasts, in beats. In a script's rows only.",
        "x.x. /gate {ms(hit.length)}";
    "hit.level", "hit.level", "Float", "how loud, from 0 to 1",
        "How loud this mark is, from 0 to 1. In a script's rows only.",
        "x.X. /kick {hit.level}";
} };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MessageBlock, RowRead, TimeRead, parse_message};

    #[test]
    fn a_rows_names_are_those_its_messages_take_and_no_other_message_does() {
        let named: Vec<_> = ROW_NAMES.iter().map(|name| name.inserts).collect();
        assert_eq!(named, RowRead::ALL.map(RowRead::text));
        for name in ROW_NAMES {
            let marks = &name.example[..name.example.find('/').unwrap()];
            for message in [
                format!("/a {{{}}}", name.inserts),
                format!("/{{round({})}}/on", name.inserts),
            ] {
                let row = format!("{marks}{message}");
                assert_eq!(crate::clip_script::unplayable(&row), None, "{row}");
                assert!(MessageBlock::parse(&message).is_err(), "{message}");
            }
        }
    }

    #[test]
    fn the_table_holds_the_names_the_parser_takes_in_the_order_it_lists_them() {
        let functions: Vec<_> = NAMES
            .iter()
            .filter(|name| name.is_function())
            .map(Name::name)
            .collect();
        assert_eq!(functions.join(", "), super::super::grammar::functions());
        let reads: Vec<_> = NAMES
            .iter()
            .filter(|name| !name.is_function())
            .map(|name| name.inserts)
            .collect();
        let times = TimeRead::ALL.map(TimeRead::text);
        assert_eq!(reads[..3], ["surface.", "var.", "hit.n"]);
        assert_eq!(reads[3..], times);
        // Every scope word is on offer, an older word for one that is, or kept with no reads.
        for scope in super::super::grammar::SCOPES {
            let offered = reads
                .iter()
                .any(|read| read.split('.').next() == Some(scope));
            let left_out = ["target", "path", "track", "mixer"].contains(&scope);
            assert!(offered != left_out, "{scope}");
        }
    }

    #[test]
    fn each_name_says_what_it_is_in_few_words_with_an_example_that_can_be_typed() {
        for name in NAMES.iter().chain(ROW_NAMES) {
            assert!(name.word.chars().count() <= 40, "{}", name.word);
            assert!(name.form.starts_with(name.name()), "{}", name.form);
            assert!(name.example.contains(name.inserts), "{}", name.example);
            assert!(name.line.ends_with('.'), "{}", name.line);
            if ROW_NAMES.contains(name) {
                let wrong = crate::clip_script::unplayable(name.example);
                assert_eq!(wrong, None, "{}", name.example);
            } else if name.example.starts_with('/') {
                parse_message(name.example).unwrap_or_else(|e| panic!("{}: {e}", name.example));
            } else {
                MessageBlock::parse(name.example)
                    .unwrap_or_else(|e| panic!("{}: {e}", name.example));
            }
        }
    }
}
