//! What the reference says of each thing rows are written with. Each list is an enum of the reader's, and its words
//! stand here in a match of every variant: a word, a mark or a kind of line that has no entry doesn't build.
use super::line::{LineForm, MessageForm};
use super::mark::{Drum, Form};

use super::words::{Kept, Keyword};
use crate::script::reference::{Entry, Group, Places};

/// The entries of the rows, in the order they are listed.
pub(in crate::script) fn entries() -> impl Iterator<Item = Entry> {
    let lines = LineForm::ALL.iter().map(|line| line.entry());
    let drums = Drum::ALL.iter().map(|drum| drum.entry());
    let marks = Form::ALL.iter().map(|form| form.entry());
    let words = Keyword::ALL.iter().map(|word| word.entry());
    let kept = Kept::ALL.iter().map(|word| word.entry());
    let messages = MessageForm::ALL.iter().map(|form| form.entry());
    let rows = lines.chain(drums).chain(marks).chain(words).chain(kept);
    rows.chain(messages)
}

const fn entry(group: Group, [form, word, line, example]: [&'static str; 4]) -> Entry {
    Entry {
        group,
        form,
        word,
        line,
        example,
        inserts: None,
        places: Places::SCRIPT,
    }
}

impl LineForm {
    pub(super) const fn entry(self) -> Entry {
        let told = match self {
            Self::Row => [
                "marks  words  /message",
                "a row: what plays, then what it sends",
                "One line for each thing that plays: its marks, its words, then the message each hit sends. A row lasts one bar unless in says otherwise, so more steps make each one shorter.",
                "x... x... x... x...   /kick 1\n.... x... .... x...   /snare 1\nx.x. x.x. x.x. xxxx   /hat 0.5",
            ],
            Self::SetIn => [
                "  /message",
                "set in: one more message for the row",
                "A line set in by a space or two is one more message for the row above it. They go from the top on each hit, 16 at most.",
                "x . x .\n  /light 1\n  /smoke 0.2",
            ],
            Self::Setter => [
                "surface.key = value",
                "a row that moves a control",
                "In place of a message, what a control becomes at each hit. The track needs the control first: Add controls makes it. What a script sets counts as its clip's automation.",
                "control busy 20 0..100\n\n10~100   in 16   surface.busy = hit.value\nxxxx xxxx xxxx xxxx   chance {surface.busy}   /hat 0.5",
            ],
            Self::Named => [
                "name = marks",
                "a row to use as one step",
                "Names a row, so that a row below can use it as one step. It brings its marks and nothing else, and plays by itself only with a message of its own. Not a, b or a word that reads as a mark.",
                "beat = .... x... .... x...\nfill = .... x... ..x. xxxx\nbeat beat beat fill   in 16   /snare 1",
            ],
            Self::Number => [
                "control tone 0.5",
                "a number from 0 to 1",
                "Read as {surface.tone}. The script plays at once on the value written here. Add controls makes the control where the track lacks it.",
                "control tone 0.5\nx . x .   /hat {surface.tone}",
            ],
            Self::Range => [
                "control busy 70 0..100",
                "a number in a range",
                "Read as {surface.busy}: whole if all three numbers are. The script plays at once on the value written here. Add controls makes the control where the track lacks it.",
                "control busy 70 0..100\nxxxx xxxx xxxx xxxx   chance {surface.busy}   /hat 0.5",
            ],
            Self::Switch => [
                "control double off",
                "a switch",
                "A switch, on or off, read as {surface.double}. The script plays at once on the value written here. Add controls makes the control where the track lacks it.",
                "control double off\nx . x .   /strobe {surface.double}",
            ],
            Self::List => [
                "control shape saw, sine",
                "a list, which starts at the first",
                "A list to choose from, read as {surface.shape}. The script plays at once on the value written here. Add controls makes the control where the track lacks it.",
                "control shape saw, sine, square\nx . . .   /wave {surface.shape}",
            ],
            Self::Pad => [
                "control pos 0.5 0.5",
                "a pad, read as .x and .y",
                "A pad of two numbers, read as {surface.pos.x} and {surface.pos.y}. The script plays at once on the value written here. Add controls makes the control where the track lacks it.",
                "control pos 0.5 0.5\nx . . .   /pos {surface.pos.x} {surface.pos.y}",
            ],
            Self::Comment => [
                "-- words",
                "a comment, to the end of the line",
                "From -- at the start of a word to the end of the line, nothing is read. ⌘/ turns the selected lines into comments and back: a quick way to mute a row.",
                "-- a first beat\nx... x... x... x...   /kick 1",
            ],
            Self::Lua => [
                "lua",
                "first line: the script is Lua",
                "A script whose first line is lua is Lua, for scripts that remember and decide. This version keeps the text and saves it with the set, but doesn't play it.",
                "",
            ],
        };
        let mut entry = entry(Group::Lines, told);
        match self {
            Self::Lua => entry.places = Places::NONE,
            Self::Comment => entry.places = Places::BOTH,
            _ => {}
        }
        entry
    }
}

impl MessageForm {
    pub(super) const fn entry(self) -> Entry {
        let told = match self {
            Self::Path => [
                "/path values",
                "what a hit sends",
                "An address, then its values. It goes under the Paths of the track and its output. What follows the address is sent: in a row, x /fade in 4 sends in and 4.",
                "x . . .   /light 1",
            ],
            Self::Values => [
                "1  1.0  true  #FF8800",
                "Int, Float, Bool, colour, or text",
                "1 is an Int, 1.0 a Float, true a Bool, #FF8800 a colour, and anything else a String.",
                "x . . .   /light 1 0.5 true #FF8800 on",
            ],
            Self::Quoted => [
                "\"two words\"",
                "text kept whole",
                "Quotes keep text whole: a space, a number that should stay text, or a word that would read as something else.",
                "x . . .   /say \"two words\" \"007\"",
            ],
            Self::Absolute => [
                "abs /path",
                "skips the Paths above",
                "abs before the address sends it as written, without the Paths of the track and its output.",
                "x . . .   abs /all/off 1",
            ],
            Self::Braces => [
                "{ }",
                "worked out at each hit",
                "Braces hold an expression: a read, a function, arithmetic. They go in a message, as a value or in its address, or after chance. One pair holds the whole of it.",
                "xxxx xxxx   /{hit.n % 8}/on",
            ],
            Self::Arithmetic => [
                "+  -  *  /  %",
                "arithmetic",
                "* / and % bind tighter than + and -, and brackets group. A hyphen straight after a key belongs to the key: write surface.gain - 2.",
                "x . x .   /level {0.5 + 0.5 * sin(clip.beat / 16)}",
            ],
            Self::Set => [
                "a, b, 0..8",
                "what pick, shuffle and step take",
                "Values by commas, and ranges with both ends: 0..48 is 0 to 48. A bare word is text.",
                "x x x x   /cue/go {step(1..8)}",
            ],
            Self::Steps => [
                "+=  -=  *=",
                "a setter that steps",
                "+= adds to what the control holds, -= takes away and *= multiplies. Put a row that sets a control above the rows that read it.",
                "control count 0 0..100\n\nx   in 1   surface.count += 1\nx   in 1   /after {surface.count}",
            ],
        };
        let mut entry = entry(Group::Message, told);
        entry.places = Places::BOTH;
        entry
    }
}

impl Drum {
    pub(super) const fn entry(self) -> Entry {
        let told = match self {
            Self::Hit => [
                "x",
                "a hit",
                "A hit. {hit.level} reads 0.7. Drum marks run together, and spaces between them are only for the eye.",
                "x... x... x... x...   /kick 1",
            ],
            Self::Loud => [
                "X",
                "a loud hit",
                "A loud hit: {hit.level} reads 1.",
                "Xoxo   in 2   /hat {hit.level}",
            ],
            Self::Soft => [
                "o",
                "a soft hit",
                "A soft hit: {hit.level} reads 0.3.",
                "Xoxo   in 2   /hat {hit.level}",
            ],
            Self::Maybe => [
                "?",
                "a hit, half the time",
                "A hit that plays half the time, drawn again every time round and at every launch.",
                ".... x..? .... x.??   /snare 1",
            ],
            Self::Rest => [
                ".",
                "a rest",
                "A rest: one step in which nothing is sent.",
                "x . . .   /bell 1",
            ],
            Self::Hold => [
                "_",
                "the step before, held longer",
                "The step before it, held one step longer. {hit.length} counts the holds, and a ramp goes on through them.",
                "d f a _ g f e _   in 4   /note {hit.note} {ms(hit.length)}",
            ],
        };
        entry(Group::Marks, told)
    }
}

impl Form {
    pub(super) const fn entry(self) -> Entry {
        let told = match self {
            Self::Note => [
                "d  f#  bb3",
                "a note, in small letters",
                "A letter from a to g, then # or b, then its octave if it says one. c3 is note 60. Without an octave it has the row's: 3 unless octave says. {hit.note} reads its number.",
                "d f a _ g f e _   in 4   /note {hit.note} {ms(hit.length)}",
            ],
            Self::Chord => [
                "Dm7  Bb",
                "a chord, with a capital",
                "Sends the row's messages once for each of its notes, lowest first. A capital alone is major; or m 7 m7 maj7 6 m6 9 m9 maj9 add9 sus2 sus4 dim dim7 m7b5 aug.",
                "Dm7 Bb F A7   in 16   /chord {hit.note} {ms(hit.length)}",
            ],
            Self::Voicing => [
                "c.754",
                "a chord spelled out",
                "A note, a point, then a digit for each further note: that many semitones above the note before, not above the root. c.754 is C, G, C, E. For any chord no name covers.",
                "c.754 f.435 e.534 d.543   in 16   /chord {hit.note} {ms(hit.length)}",
            ],
            Self::Number => [
                "1  0.25",
                "a number",
                "{hit.value} sends it as it is. {hit.note} counts it up the scale of key, or from the chord sounding in the row that over names.",
                "key d minor\n1 3 5 8   in 4   /note {hit.note}",
            ],
            Self::Ramp => [
                "0>1",
                "a straight ramp",
                "One hit that goes on sending, from its first number to its last, until its step ends. {hit.value} reads where it has got to. Both ends are always sent.",
                "0>1   in 4   /fade {hit.value}",
            ],
            Self::Smooth => [
                "0~1",
                "a smooth ramp",
                "As 0>1, along a smooth curve. _ makes it longer. In between it sends at the output's Frame Rate, 30 times a second unless you have changed it.",
                "0~1 _ _ 1~0   in 16   /filter {hit.value}",
            ],
            Self::Bracket => [
                "(x x)",
                "several marks in one step",
                "Brackets put several marks into one step, in even shares. They go inside each other, 16 deep at most.",
                "x (x x) x (x x x)   in 4   /wood 1",
            ],
            Self::Count => [
                "x*5",
                "five of one mark in one step",
                "That many of one mark, sharing one step evenly. Two rows with different counts over the same beats are one rhythm against another.",
                "x*5   in 4   /wood 1\nx*7   in 4   /bell 1",
            ],
            Self::Name => [
                "beat",
                "a row named above, as one step",
                "A name given on a line above stands for that row's marks, all in one step. Give the row an in to make room: four names in 16 beats are a bar each.",
                "beat = .... x... .... x...\nfill = .... x... ..x. xxxx\nbeat beat beat fill   in 16   /snare 1",
            ],
        };
        entry(Group::Marks, told)
    }
}

impl Keyword {
    pub(super) const fn entry(self) -> Entry {
        let told = match self {
            Self::In => [
                "in 8",
                "the row lasts 8 beats",
                "How many beats the whole row takes: in 8, in 1/2, in 2.5. Without it a row lasts one bar, so more steps make each one shorter. Alone on a line, it holds for every row below.",
                "x... x... x... x...   /kick 1\nx . .   in 3          /bell 1",
            ],
            Self::Swing => [
                "swing 1/3",
                "every second step starts late",
                "Every second step starts late, by that share of a step. It counts steps, not hits: x.x. has no hit on a second step. For swung eighths, write eight steps in four beats.",
                "xxxxxxxx   in 4   swing 1/3   /hat 1",
            ],
            Self::Chance => [
                "chance 70",
                "each hit plays 70 % of the time",
                "Each hit plays that often, drawn again every time round. Braces after it hold an expression that gives a number, chance {surface.busy}: the one place outside a message that takes one.",
                "xxxx xxxx xxxx xxxx   chance 70     /hat 0.5",
            ],
            Self::Key => [
                "key d minor",
                "what numbers count in",
                "The scale a row's numbers count up: 1 is d, 3 is f, 8 is d again. major, minor, dorian, phrygian, lydian, mixolydian or locrian. Alone on a line, it holds for every row below.",
                "key d minor\n1 3 5 8   in 4   /note {hit.note}",
            ],
            Self::Over => [
                "over changes",
                "numbers count from that row's chords",
                "Numbers count from the chord sounding in the row named: 1 is its root and 5 its fifth, so a bass follows the chords. A number the chord lacks comes from the key.",
                "key d minor\nchanges = Dm7 Bb F A7   in 16   /chord {hit.note} {ms(hit.length)}\n1 . 1 5   in 4   over changes   octave 1   /bass {hit.note} {ms(hit.length)}",
            ],
            Self::Octave => [
                "octave 2",
                "the octave of notes that don't say",
                "The octave of notes and chords that don't say theirs, from -2 to 8. It is 3 if you leave it out. Alone on a line, it holds for every row below.",
                "d d d d d d d d   in 4   octave 2   /note {hit.note} {ms(hit.length)}",
            ],
        };
        entry(Group::Words, told)
    }
}

impl Kept {
    pub(super) const fn entry(self) -> Entry {
        let line = "Kept for later, and does nothing yet. It can't name a row.";
        let form = match self {
            Self::On | Self::After | Self::Voice => self.text(),
        };
        Entry {
            places: Places::NONE,
            ..entry(Group::Words, [form, "kept for later", line, ""])
        }
    }
}
