//! Measured text: how wide a string draws, and the longest piece of it that fits. One home for
//! the paragraph plumbing that the grid's clip names, the Events header strip and the path
//! field each used to carry, so a label clips by what it measures, never by a character count.
use iced::advanced::text::{self, Paragraph as _};
use iced::{Font, Pixels, Size, alignment};

pub(crate) type Para = <iced::Renderer as text::Renderer>::Paragraph;

/// What a string is drawn in: the three things that decide its width.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Face {
    pub size: Pixels,
    pub font: Font,
    pub shaping: text::Shaping,
}

impl Face {
    /// Canvas text in the default font: the grid's labels and the lane headers.
    pub(crate) fn canvas(size: f32) -> Self {
        Self {
            size: Pixels(size),
            font: Font::default(),
            shaping: text::Shaping::default(),
        }
    }

    /// A field's value typography (`style::VALUE_FONT`), with the path field's basic shaping.
    pub(crate) fn value(size: Pixels) -> Self {
        Self {
            size,
            font: crate::style::VALUE_FONT,
            shaping: text::Shaping::Basic,
        }
    }
}

impl Face {
    /// A chooser's closed face and list rows: the value font, shaped as the pick list shapes
    /// its text, so a label with glyphs the font lacks measures as wide as it draws.
    pub(crate) fn picker(size: Pixels) -> Self {
        Self {
            size,
            font: crate::style::VALUE_FONT,
            shaping: text::Shaping::default(),
        }
    }
}

/// The ellipsis a clipped label ends in.
pub(crate) const ELLIPSIS: char = '…';

/// How many texts this thread has shaped here and in `path_field::paragraph`, for a test that a line which
/// stays the same shapes none.
#[cfg(test)]
pub(crate) mod shaped {
    thread_local!(static TEXTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

    pub(crate) fn add() {
        TEXTS.set(TEXTS.get() + 1);
    }

    pub(crate) fn count() -> usize {
        TEXTS.get()
    }
}

/// How far below the top of its line text in `face` stands on its baseline. The value weight may come
/// from another font than the plain one (it does on macOS, where the system font has no such weight
/// to pick), and centred on one line the two stand on different baselines.
pub(crate) fn baseline(face: Face) -> f32 {
    use std::collections::HashMap;
    type Baselines = HashMap<(u32, Font, text::Shaping), f32>;
    thread_local!(static KEPT: std::cell::RefCell<Baselines> = std::cell::RefCell::default());
    let key = (face.size.0.to_bits(), face.font, face.shaping);
    KEPT.with_borrow_mut(|kept| {
        *kept.entry(key).or_insert_with(|| {
            let line = paragraph("x", face);
            let run = line.buffer().layout_runs().next();
            run.map_or(0.0, |run| run.line_y)
        })
    })
}

/// Rendered width of `content` on one line.
pub(crate) fn width(content: &str, face: Face) -> f32 {
    #[cfg(test)]
    shaped::add();
    paragraph(content, face).min_bounds().width
}

fn paragraph(content: &str, face: Face) -> Para {
    Para::with_text(text::Text {
        content,
        bounds: Size::INFINITE,
        size: face.size,
        line_height: text::LineHeight::default(),
        font: face.font,
        align_x: text::Alignment::Default,
        align_y: alignment::Vertical::Center,
        shaping: face.shaping,
        wrapping: text::Wrapping::None,
    })
}

/// `width`, remembered: for short texts that stay the same from frame to frame, such as names, which a
/// view measures each time it is built.
pub(crate) fn width_kept(content: &str, face: Face) -> f32 {
    use std::collections::HashMap;
    /// Far more names than a window shows; past it the memory starts again.
    const MOST: usize = 4096;
    type Widths = HashMap<(u32, Font, text::Shaping), HashMap<String, f32>>;
    thread_local!(static WIDTHS: std::cell::RefCell<Widths> = std::cell::RefCell::default());
    WIDTHS.with_borrow_mut(|faces| {
        let face_key = (face.size.0.to_bits(), face.font, face.shaping);
        let widths = faces.entry(face_key).or_default();
        if let Some(kept) = widths.get(content) {
            return *kept;
        }
        if widths.len() >= MOST {
            widths.clear();
        }
        let measured = width(content, face);
        widths.insert(content.to_owned(), measured);
        measured
    })
}

type Texts = std::collections::HashMap<(u32, Font, text::Shaping, String), Para>;
thread_local!(static TEXTS: std::cell::RefCell<Texts> = std::cell::RefCell::default());
/// Several times what the lines in a window show at once; past it the memory starts again.
const MOST_TEXTS: usize = 512;

#[cfg(test)]
fn kept_texts() -> usize {
    TEXTS.with_borrow(Texts::len)
}

/// `content` shaped on one line, remembered. A line that holds live values is laid out on every frame, with its
/// texts, their places and their inks worked out anew each time; only the shaping of a text, which costs far more
/// than all of that, is kept. It is found by the text itself and its face, which decide all of it, so a line can't
/// show words it no longer holds.
pub(crate) fn shaped_kept(content: &str, face: Face) -> Para {
    TEXTS.with_borrow_mut(|texts| {
        let key = (
            face.size.0.to_bits(),
            face.font,
            face.shaping,
            content.to_owned(),
        );
        if let Some(kept) = texts.get(&key) {
            return kept.clone();
        }
        if texts.len() >= MOST_TEXTS {
            texts.clear();
        }
        #[cfg(test)]
        shaped::add();
        let shaped = paragraph(content, face);
        texts.insert(key, shaped.clone());
        shaped
    })
}

/// The longest prefix of `content` whose measured width fits in `room` (at least one
/// character, so a very narrow label still shows where it begins).
pub(crate) fn fit(content: &str, room: f32, face: Face) -> String {
    if width(content, face) <= room {
        return content.to_owned();
    }
    longest_prefix(content, |piece| width(piece, face) <= room).to_owned()
}

/// `content` whole if it fits `room`; otherwise its longest prefix that fits together with a
/// closing `…` (at least one character).
pub(crate) fn fit_ellipsis(content: &str, room: f32, face: Face) -> String {
    if width(content, face) <= room {
        return content.to_owned();
    }
    let prefix = longest_prefix(content, |piece| {
        let mut shown = String::with_capacity(piece.len() + ELLIPSIS.len_utf8());
        shown.push_str(piece);
        shown.push(ELLIPSIS);
        width(&shown, face) <= room
    });
    format!("{prefix}{ELLIPSIS}")
}

/// `fit_ellipsis`, remembered: for the short texts `width_kept` is for, in a room that stays the same.
pub(crate) fn fit_ellipsis_kept(content: &str, room: f32, face: Face) -> String {
    use std::collections::HashMap;
    /// More cut texts than a window shows; past it the memory starts again.
    const MOST: usize = 1024;
    type Cuts = HashMap<(u32, Font, text::Shaping, u32), HashMap<String, String>>;
    thread_local!(static CUTS: std::cell::RefCell<Cuts> = std::cell::RefCell::default());
    if width_kept(content, face) <= room {
        return content.to_owned();
    }
    CUTS.with_borrow_mut(|cuts| {
        let key = (
            face.size.0.to_bits(),
            face.font,
            face.shaping,
            room.to_bits(),
        );
        if let Some(kept) = cuts.get(&key).and_then(|cuts| cuts.get(content)) {
            return kept.clone();
        }
        if cuts.values().map(HashMap::len).sum::<usize>() >= MOST {
            cuts.clear();
        }
        let cut = fit_ellipsis(content, room, face);
        let kept = cuts.entry(key).or_default();
        kept.insert(content.to_owned(), cut.clone());
        cut
    })
}

/// `content` whole if it fits `room`; otherwise a `…` and the longest tail that fits after it (the
/// `…` alone where not even one character does): for addresses in one place, which share how they
/// begin and differ in how they end.
pub(crate) fn fit_ellipsis_start(content: &str, room: f32, face: Face) -> String {
    if width(content, face) <= room {
        return content.to_owned();
    }
    let starts: Vec<usize> = content.char_indices().map(|(at, _)| at).collect();
    let shown = |from: usize| format!("{ELLIPSIS}{}", &content[from..]);
    // The first start whose tail fits, by bisection: a later start is a shorter tail.
    let first = starts.partition_point(|&from| width(&shown(from), face) > room);
    shown(starts.get(first).copied().unwrap_or(content.len()))
}

/// `content` whole if it fits `room`; otherwise as many of its first and last characters as fit
/// either side of a `…` (the head takes the odd one), so a name keeps both how it begins and how
/// it ends, as a lane name keeps its first and last segments. At least the `…` alone. The count
/// kept is found by bisection, as `longest_prefix` finds its length (widths grow with it).
pub(crate) fn fit_middle(content: &str, room: f32, face: Face) -> String {
    middle_cut(content, |shown| width(shown, face) <= room)
}

fn middle_cut(content: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(content) {
        return content.to_owned();
    }
    let chars: Vec<char> = content.chars().collect();
    let shown = |kept: usize| -> String {
        let head = &chars[..kept.div_ceil(2)];
        let tail = &chars[chars.len() - kept / 2..];
        head.iter()
            .chain(std::iter::once(&ELLIPSIS))
            .chain(tail)
            .collect()
    };
    // The most characters kept (fewer than all) whose cut fits; 0 is the `…` alone.
    let (mut lo, mut hi) = (0, chars.len().saturating_sub(1));
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(&shown(mid)) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    shown(lo)
}

/// The longest prefix of `content` for which `fits` holds, found by bisection (widths grow
/// with length). Never shorter than one character.
fn longest_prefix(content: &str, fits: impl Fn(&str) -> bool) -> &str {
    let ends: Vec<usize> = content
        .char_indices()
        .map(|(i, c)| i + c.len_utf8())
        .collect();
    let (mut lo, mut hi) = (1, ends.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(&content[..ends[mid - 1]]) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    &content[..ends.get(lo - 1).copied().unwrap_or(0)]
}

/// An OSC address cut in the middle so its last segment, the part that names what it
/// drives, stays: whole if it fits `room`; else the first segment, `…` and as many trailing
/// segments as fit (`/synth/voice/3/filter/cutoff` → `/synth/…/filter/cutoff` →
/// `/synth/…/cutoff`); else `…/cutoff`; else `…` and the longest tail of the last segment.
pub(crate) fn fit_address(address: &str, room: f32, face: Face) -> String {
    middle_address(address, |shown| width(shown, face) <= room)
}

fn middle_address(address: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(address) {
        return address.to_owned();
    }
    // Segment starts, each at its '/'; the first segment is kept whole when anything is.
    let starts: Vec<usize> = address.match_indices('/').map(|(i, _)| i).collect();
    if starts.len() >= 3 && starts[0] == 0 {
        let head = &address[..starts[1]];
        for &from in &starts[2..] {
            let shown = format!("{head}/{ELLIPSIS}{}", &address[from..]);
            if fits(&shown) {
                return shown;
            }
        }
    }
    let last = starts.last().map_or(0, |&i| i);
    if last > 0 {
        let shown = format!("{ELLIPSIS}{}", &address[last..]);
        if fits(&shown) {
            return shown;
        }
    }
    // Even the last segment is too long: keep its end, where an index or name usually sits.
    let tail = &address[last..];
    let ends: Vec<usize> = tail.char_indices().map(|(i, _)| i).collect();
    for &from in &ends[1..] {
        let shown = format!("{ELLIPSIS}{}", &tail[from..]);
        if fits(&shown) {
            return shown;
        }
    }
    ELLIPSIS.to_string()
}

/// A message line, an OSC address and its arguments, cut in the middle as a lane-name column
/// shows it (design of 2026-12-16): whole if it fits `room`; else the arguments go first, as
/// ` …`; then the address loses its middle segments, keeping its first and its last
/// (`/{shuffle(0..49)}/…/hp/freq`), with the arguments whole and then as ` …`; then `…/freq`;
/// then the address alone, cut as `fit_address` cuts it. Returns the address and the arguments to
/// show; the arguments are empty when none show.
pub(crate) fn fit_message(
    address: &str,
    arguments: &str,
    room: f32,
    face: Face,
) -> (String, String) {
    middle_message(address, arguments, |shown| width(shown, face) <= room)
}

/// An address and its arguments as one line: the address, a space, the arguments.
fn message_line(address: &str, arguments: &str) -> String {
    if arguments.is_empty() {
        address.to_owned()
    } else {
        format!("{address} {arguments}")
    }
}

fn middle_message(address: &str, arguments: &str, fits: impl Fn(&str) -> bool) -> (String, String) {
    let cut = ELLIPSIS.to_string();
    let mut candidates = vec![(address.to_owned(), arguments.to_owned())];
    if !arguments.is_empty() {
        candidates.push((address.to_owned(), cut.clone()));
    }
    for shown in address_cuts(address) {
        if arguments.is_empty() {
            candidates.push((shown, String::new()));
        } else {
            candidates.push((shown.clone(), arguments.to_owned()));
            candidates.push((shown, cut.clone()));
        }
    }
    candidates
        .into_iter()
        .find(|(shown, arguments)| fits(&message_line(shown, arguments)))
        .unwrap_or_else(|| (middle_address(address, &fits), String::new()))
}

/// The characters of `text` outside double quotes, each with its place. Inside quotes, where a
/// message or a setter names a Surface (`surface("A/B").gain`), a backslash escapes the next.
pub(crate) fn unquoted(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let (mut quoted, mut escaped) = (false, false);
    text.char_indices().filter(move |&(_, c)| {
        let inside = quoted;
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
        !inside && c != '"'
    })
}

/// An address's middle cuts, longest first: the first segment, `…` and each shorter run of
/// trailing segments, then `…` and the last segment. A `/` inside an expression's braces
/// (`{n/2}`) or a quoted name (`surface("A/B").gain`) divides no segment.
fn address_cuts(address: &str) -> Vec<String> {
    let mut depth = 0_usize;
    let mut starts = Vec::new();
    for (i, c) in unquoted(address) {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '/' if depth == 0 => starts.push(i),
            _ => {}
        }
    }
    let mut cuts = Vec::new();
    if starts.len() >= 3 && starts[0] == 0 {
        let head = &address[..starts[1]];
        for &from in &starts[2..] {
            cuts.push(format!("{head}/{ELLIPSIS}{}", &address[from..]));
        }
    }
    if let Some(&last) = starts.last().filter(|&&last| last > 0) {
        cuts.push(format!("{ELLIPSIS}{}", &address[last..]));
    }
    cuts
}

/// The width that, as the most any of `widths` may take, brings their sum down to `room`.
pub(crate) fn level(widths: &[f32], room: f32) -> f32 {
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = room.max(0.0);
    for (at, width) in sorted.iter().enumerate() {
        let each = left / (sorted.len() - at) as f32;
        if *width >= each {
            return each.floor();
        }
        left -= width;
    }
    sorted.last().copied().unwrap_or(0.0)
}

#[cfg(test)]
mod tests;
