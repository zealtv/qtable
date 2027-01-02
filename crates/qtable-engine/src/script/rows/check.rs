//! What needs the whole text: each row's messages, read for what its marks are, the controls they
//! name held against the `control` lines, and the marks held against what the messages read.
use super::super::{Mistake, Named as Control, Spot};
use super::control::{Controls, field_type};
use super::lay::{Laid, Timeline, lay};
use super::mark::{Mark, Sound, counted, out_of_range};
use super::play::{Chance, Hits, Row, Rows};
use super::text::{self, Line};
use super::words::{Share, gives_number};
use super::{Draft, Mistakes, Named, Read};
use crate::model::{
    Expression, MessageBlock, PlacedRead, Reference, RowLine, RowRead, RowReads, read_row_line,
    row_key,
};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// The program the rows make, or every mistake.
pub(super) fn finish(
    lines: &[Line],
    drafts: Vec<Draft>,
    controls: Controls,
    mistakes: Mistakes,
) -> Result<Rows, Vec<Mistake>> {
    let mut check = Check {
        lines,
        controls,
        mistakes,
        notices: Vec::new(),
        names: Vec::new(),
        known: HashMap::new(),
        timelines: HashMap::new(),
        alike: HashMap::new(),
    };
    let mut rows = Vec::new();
    for draft in drafts {
        rows.extend(check.row(draft));
    }
    let Mistakes(mistakes) = check.mistakes;
    if !mistakes.is_empty() {
        return Err(mistakes.into_values().collect());
    }
    check
        .notices
        .sort_by_key(|notice| (notice.at.line, notice.at.from));
    Ok(Rows::new(
        rows,
        check.names,
        check.controls.all,
        check.notices,
    ))
}

struct Check<'r, 'a> {
    lines: &'r [Line<'a>],
    controls: Controls,
    mistakes: Mistakes,
    notices: Vec<Mistake>,
    /// Every control the text names, and where each stands among them.
    names: Vec<Control>,
    known: HashMap<Reference, usize>,
    /// The chords of each row others count over, by the line that names it.
    timelines: HashMap<*const Named, Option<Arc<Timeline>>>,
    /// How many rows so far are spelled the same.
    alike: HashMap<String, u64>,
}

impl Check<'_, '_> {
    /// What plays of one row; None where nothing does, or something in it was refused.
    fn row(&mut self, draft: Draft) -> Option<Row> {
        let index = |number: u16| self.lines.partition_point(|line| line.number < number);
        let own = &self.lines[index(draft.line)];
        if let Some(read) = &draft.read
            && draft.typed == 0
            && draft.name.is_none()
        {
            let said =
                "this row sends nothing: give it a message after its marks, or a name before them";
            self.mistakes.keep(own.refuse(read.marks.clone(), said));
            return None;
        }
        // A refused row's messages are read all the same, for mistakes of their own.
        let reads = draft
            .read
            .as_ref()
            .map_or(RowReads::UNKNOWN, |read| read.seq.reads());
        let text = self.spelled(own, &draft.messages);
        let alike = self.alike.entry(text.clone()).or_default();
        let key = row_key(&text, *alike);
        *alike += 1;
        // The row's key goes into every draw in it as it is read: its chance's and its messages'.
        let reads = RowReads {
            draws: key,
            ..reads
        };
        let chance = match draft.read.as_ref().and_then(|read| read.chance.as_ref()) {
            None => Some(Chance::Always),
            Some(Share::Percent(percent)) => Some(Chance::Percent(*percent)),
            Some(Share::Worked {
                expression,
                at,
                controls,
            }) => self.chance(own, expression, at, controls, reads),
        };
        let mut said: Vec<RowLine> = Vec::with_capacity(draft.messages.len());
        for (index, start) in &draft.messages {
            said.extend(self.message(&self.lines[*index], *start, reads));
        }
        let (read, chance) = (draft.read?, chance?);
        if said.len() < draft.messages.len() || said.is_empty() {
            return None;
        }
        let hits = match self.hits(own, &read, &said, &chance) {
            Ok(hits) => hits,
            Err(mistake) => {
                self.mistakes.keep(mistake);
                return None;
            }
        };
        let over = read.over.as_ref().and_then(|over| self.timeline(over));
        let lines = said.into_iter().map(|said| said.line).collect();
        let place = |(index, start): &(usize, usize)| {
            let line = &self.lines[*index];
            line.spot(*start..line.text.len())
        };
        Some(Row {
            line: draft.line,
            length: read.length,
            octave: read.octave,
            chance,
            key: read.key,
            over,
            draws: key,
            block: MessageBlock { lines },
            hits,
            steps: read.seq,
            swing: read.swing,
            places: draft.messages.iter().map(place).collect(),
        })
    }

    /// A row's own text, which its draws are keyed on: its line and its indented messages, each without
    /// its comment and the space round it, and with each run of space outside quotes made one.
    fn spelled(&self, own: &Line, messages: &[(usize, usize)]) -> String {
        let mut text = String::new();
        text::spaced(own.head(), &mut text);
        for (index, start) in messages {
            let line = &self.lines[*index];
            if line.number != own.number {
                text.push('\n');
                text::spaced(&line.text[*start..], &mut text);
            }
        }
        text
    }

    /// A `chance {…}`, its controls noted, its type settled and its draws made the row's: it was read
    /// before the rest of the row, which its key needs.
    fn chance(
        &mut self,
        line: &Line,
        expression: &Expression,
        at: &Range<usize>,
        controls: &[PlacedRead],
        reads: RowReads,
    ) -> Option<Chance> {
        let checked = self.controls_fit(line, 0, controls).and_then(|()| {
            let ty = self.types_fit(line, at.clone(), expression)?;
            if !ty {
                let said = "chance wants a number from 0 to 100, and this gives none";
                return Err(line.refuse(at.clone(), said));
            }
            let again = expression.again_in_row(reads);
            again.map_err(|error| line.refuse(at.clone(), error.0))
        });
        let expression = match checked {
            Ok(expression) => expression,
            Err(mistake) => {
                self.mistakes.keep(mistake);
                return None;
            }
        };
        let reads = expression.references().iter();
        let reads = reads.map(|read| self.note(read, false)).collect();
        Some(Chance::Worked { expression, reads })
    }

    /// The message or setter that starts at `start` in `line`.
    fn message(&mut self, line: &Line, start: usize, reads: RowReads) -> Option<RowLine> {
        let text = &line.text[start..];
        let moved = |at: &Range<usize>| start + at.start..start + at.end;
        let said = match read_row_line(text, reads) {
            Ok(said) => said,
            Err(misread) => {
                let mistake = line.refuse(moved(&misread.at), misread.said);
                self.mistakes.keep(mistake);
                return None;
            }
        };
        for (at, is_read) in &said.bare {
            let word = &text[at.clone()];
            let notice = if *is_read {
                format!("{word} outside braces sends as text; {{{word}}} reads the value")
            } else if super::words::Keyword::of(word).is_some() {
                format!(
                    "{word} after the message is sent as part of it; a row's words go before its message"
                )
            } else {
                continue;
            };
            self.notices.push(line.refuse(moved(at), notice));
        }
        if let Some((_, target)) = &said.target {
            self.note(target, true);
        }
        for (_, read) in &said.controls {
            self.note(read, false);
        }
        let mut checked = match &said.target {
            Some(target) => self.controls_fit(line, start, std::slice::from_ref(target)),
            None => Ok(()),
        };
        checked = checked.and_then(|()| self.controls_fit(line, start, &said.controls));
        for (at, expression) in &said.expressions {
            checked = checked.and_then(|()| {
                self.types_fit(line, moved(at), expression)?;
                Ok(())
            });
        }
        if let Err(mistake) = checked {
            self.mistakes.keep(mistake);
            return None;
        }
        Some(said)
    }

    /// Where a control stands among those the text names, which it joins if it is new.
    fn note(&mut self, reference: &Reference, set: bool) -> usize {
        let index = *self.known.entry(reference.clone()).or_insert_with(|| {
            let control = self.controls.index(reference);
            self.names.push(Control {
                name: reference.clone(),
                control: control.and_then(|index| index.try_into().ok()),
                read: false,
                set: false,
            });
            self.names.len() - 1
        });
        let name = &mut self.names[index];
        name.set |= set;
        name.read |= !set;
        index
    }

    /// Whether each of `controls`, which stand in `line` from `start` on, is read as its `control`
    /// line has it.
    fn controls_fit(
        &self,
        line: &Line,
        start: usize,
        controls: &[PlacedRead],
    ) -> Result<(), Mistake> {
        for (at, reference) in controls {
            let at = start + at.start..start + at.end;
            if reference.is_variable() || reference.surface.is_some() {
                continue;
            }
            let key = &reference.parameter.0;
            let typed = format!("{}.{key}", reference.scope);
            let field = reference.field.as_ref().map(|field| field.0.as_str());
            let Some(control) = self.controls.of(reference) else {
                if let Some((cut, number)) = key.rsplit_once('-')
                    && super::mark::is_digits(number)
                    && self.controls.has(cut)
                {
                    let said = format!(
                        "there is no {typed} here; to subtract, write {}.{cut} - {number}",
                        reference.scope
                    );
                    return Err(line.refuse(at, said));
                }
                continue;
            };
            if control.default(field).is_some() {
                continue;
            }
            let said = if control.default(None).is_some() {
                format!("{key} is one value: read {typed}")
            } else {
                format!("{key} is a pad: read {typed}.x or {typed}.y")
            };
            return Err(line.refuse(at, said));
        }
        Ok(())
    }

    /// Whether `expression`, at `at`, makes sense with the kinds the `control` lines give, as far as
    /// they give them, and then whether it may be a number.
    fn types_fit(
        &self,
        line: &Line,
        at: Range<usize>,
        expression: &Expression,
    ) -> Result<bool, Mistake> {
        let types = expression.references().iter().map(|reference| {
            let field = reference.field.as_ref().map(|field| field.0.as_str());
            field_type(self.controls.of(reference)?, field)
        });
        let Some(types) = types.collect::<Option<Vec<_>>>() else {
            return Ok(gives_number(expression.field_type()));
        };
        match expression.typed_on(&types) {
            Ok(ty) => Ok(gives_number(Some(ty))),
            Err(error) => Err(line.refuse(at, error.0)),
        }
    }

    /// The chords of a row, when they are; None for one cut too fine, which its own line is told.
    fn timeline(&mut self, over: &Arc<Named>) -> Option<Arc<Timeline>> {
        let known = self.timelines.entry(Arc::as_ptr(over));
        let new = || Timeline::new(&over.seq, over.swing, over.length).map(Arc::new);
        known.or_insert_with(new).clone()
    }

    /// One pass of a row, each mark held against what the row's messages read.
    fn hits(
        &mut self,
        line: &Line,
        read: &Read,
        said: &[RowLine],
        chance: &Chance,
    ) -> Result<Hits, Mistake> {
        let fine = "these marks cut a beat too fine to time: put fewer steps inside each other";
        let too_fine = || line.refuse(read.marks.clone(), fine);
        let laid = lay(&read.seq, read.swing).ok_or_else(too_fine)?;
        if let Some(over) = &read.over
            && self.timeline(over).is_none()
        {
            return Err(too_fine());
        }
        let reads = |wanted: RowRead| {
            let in_chance = match chance {
                Chance::Worked { expression, .. } => expression.reads_row(wanted),
                _ => false,
            };
            in_chance
                || said
                    .iter()
                    .flat_map(|said| &said.expressions)
                    .any(|(_, expression)| expression.reads_row(wanted))
        };
        let (note, value) = (reads(RowRead::Note), reads(RowRead::Value));
        let mut counted = HashSet::new();
        let mut last: Option<&Arc<Mark>> = None;
        for hit in &laid {
            if last.is_some_and(|last| Arc::ptr_eq(last, &hit.mark)) {
                continue;
            }
            last = Some(&hit.mark);
            fits(hit, read, note, value, &mut counted)?;
        }
        Ok(Hits::new(laid, read.octave))
    }
}

/// Whether the mark of `hit` has what the row's messages read of it.
fn fits(
    hit: &Laid,
    read: &Read,
    note: bool,
    value: bool,
    known: &mut HashSet<i64>,
) -> Result<(), Mistake> {
    let word = &hit.mark.word;
    let mut outer = hit.via.as_ref();
    while let Some(next) = outer.and_then(|via| via.outer.as_ref()) {
        outer = Some(next);
    }
    let at: Spot = outer.map_or(hit.mark.spot, |via| via.spot);
    let direct = |said: String| Err(Mistake { at, said });
    let has = |what: &str, lacks: &str| {
        direct(match outer {
            Some(via) => format!("{} holds {what}, which {lacks}", via.name),
            None => format!("{what} {lacks}"),
        })
    };
    let octave = read.octave;
    let in_octave = || format!("{word} in octave {octave}");
    let sound = &hit.mark.sound;
    let own = match sound {
        Sound::Notes { pitch, .. } => pitch.octave.is_none(),
        Sound::Chord(_) => true,
        _ => false,
    };
    if own
        && let Some(notes) = sound.notes(octave)
        && let Some(said) = out_of_range(&notes, &in_octave())
    {
        return direct(said);
    }
    if note {
        match sound {
            Sound::Drum { .. } => {
                let lacks = "has no note for hit.note: write a note, a chord, or a number in a key";
                return has(word, lacks);
            }
            Sound::Ramp(..) => {
                let lacks = "has no note for hit.note: a ramp's value is hit.value";
                return has(&format!("the ramp {word}"), lacks);
            }
            Sound::Number { value, whole } if !read.unsure => {
                if !whole {
                    return has(word, "can't be a note: only whole numbers count in a key");
                }
                if read.key.is_none() && read.over.is_none() {
                    let lacks = "has no note without a key or over: say a key on a line above, as in key d minor";
                    return has(word, lacks);
                }
                let number = *value as i64;
                if known.insert(number) {
                    let key = read.key.as_ref();
                    let count = |chord| {
                        counted(number, octave, key, chord).and_then(|note| {
                            out_of_range(&[note], &in_octave()).map_or(Ok(()), Err)
                        })
                    };
                    let checked = match &read.over {
                        None => count(None),
                        Some(over) => over.chords.iter().try_for_each(|mark| match &mark.sound {
                            Sound::Chord(chord) => count(Some((chord, &mark.word))),
                            _ => Ok(()),
                        }),
                    };
                    checked.or_else(direct)?;
                }
            }
            _ => {}
        }
    }
    if value {
        match sound {
            Sound::Drum { .. } => {
                return has(
                    word,
                    "has no value for hit.value: a hit's loudness is hit.level",
                );
            }
            Sound::Notes { .. } | Sound::Chord(_) => {
                return has(word, "has no value for hit.value: its note is hit.note");
            }
            _ => {}
        }
    }
    Ok(())
}
