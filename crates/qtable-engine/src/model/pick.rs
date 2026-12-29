//! Which passing messages a processor acts on: the text of its Messages field (decided 2026-12-29).
//!
//! An address picks itself and every address beneath it: `/pad` picks `/pad`, `/pad/xy` and `/pad/z`,
//! and not `/pads`. OSC's own wildcards work inside a part: `*` (any run), `?` (any one), `[0-3]` and
//! `[!0-3]` (one of these, one but these) and `{a,b}` (one of these words). None of them crosses a
//! slash. Nothing at all picks everything. The address matched is the one that reaches the device, so
//! after whatever the devices before it did to it.
//!
//! The scheduler asks for each message, so matching allocates nothing and its work is bounded by the
//! lengths of the pick and the address, whatever the wildcards: a part with some is a set of places in
//! the pattern (`Glob`), all followed at once, never tried one after another.
use super::{ModelError, ModelResult, require};

/// The longest text a pick may have.
pub const MAX_PICK: usize = 255;

/// The places a part with wildcards may have: a bit each, and the last bit for its end.
const PLACES: usize = 127;
const END: u128 = 1 << PLACES;

/// A pick, read once from its text and asked for every message.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pick {
    parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Plain(String),
    Glob(Glob),
}

impl Pick {
    /// Reads the text of a Messages field; empty picks everything.
    pub fn parse(text: &str) -> ModelResult<Self> {
        if text.is_empty() {
            return Ok(Self::default());
        }
        require(
            text.len() <= MAX_PICK,
            "messages: the path is too long (255 characters at most)",
        )?;
        let Some(parts) = text.strip_prefix('/') else {
            return Err(refused("the path must start with a slash".into()));
        };
        let parts = parts.split('/').map(Part::parse);
        Ok(Self {
            parts: parts.collect::<ModelResult<_>>()?,
        })
    }

    /// `typed` as the field stores it: with the leading slash it may lack, without the slashes and
    /// spaces it may end in. A lone slash is everything, as nothing is.
    pub fn tidy(typed: &str) -> String {
        let path = typed.trim().trim_end_matches('/');
        super::lead_with_slash(path.to_owned())
    }

    /// Whether it picks every message.
    pub fn is_everything(&self) -> bool {
        self.parts.is_empty()
    }

    /// Whether it picks a message sent to `address`.
    pub fn picks(&self, address: &str) -> bool {
        self.picked(address).is_some()
    }

    /// How much of `address` it names, in bytes: what is left lies beneath. None where it doesn't pick
    /// it. `/pad` names the first four of `/pad/xy`.
    pub fn picked(&self, address: &str) -> Option<usize> {
        let mut at = 0;
        for part in &self.parts {
            let rest = address[at..].strip_prefix('/')?;
            let name = rest.split('/').next().unwrap_or(rest);
            if !part.matches(name) {
                return None;
            }
            at += 1 + name.len();
        }
        Some(at)
    }
}

fn refused(reason: String) -> ModelError {
    ModelError(format!("messages: {reason}"))
}

impl Part {
    fn parse(text: &str) -> ModelResult<Self> {
        if text.is_empty() {
            return Err(refused("the path has an empty part".into()));
        }
        let tokens = tokens(text)?;
        let plain = tokens.iter().map(|token| match token {
            Token::One(One::Is(c)) => Some(*c),
            _ => None,
        });
        match plain.collect::<Option<String>>() {
            Some(name) => Ok(Self::Plain(name)),
            None => Glob::of(&tokens).map(Self::Glob),
        }
    }

    fn matches(&self, name: &str) -> bool {
        match self {
            Self::Plain(plain) => plain == name,
            Self::Glob(glob) => glob.matches(name),
        }
    }
}

/// What one place of a pattern takes.
#[derive(Clone, Debug, PartialEq)]
enum One {
    Is(char),
    Any,
    /// Any in these ranges, ends included; or, `but`, any that is in none.
    In {
        ranges: Vec<(char, char)>,
        but: bool,
    },
}

impl One {
    fn takes(&self, c: char) -> bool {
        match self {
            Self::Is(own) => *own == c,
            Self::Any => true,
            Self::In { ranges, but } => {
                ranges.iter().any(|&(from, to)| (from..=to).contains(&c)) != *but
            }
        }
    }
}

enum Token {
    One(One),
    /// `*`: any run of characters, none included.
    Run,
    /// `{a,b}`: one of these words.
    Words(Vec<String>),
}

/// The tokens of one part, which holds no slash.
fn tokens(part: &str) -> ModelResult<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut rest = part.chars();
    while let Some(c) = rest.next() {
        let token = match c {
            '*' => Token::Run,
            '?' => Token::One(One::Any),
            '[' => {
                let inside = up_to(&mut rest, ']')
                    .ok_or_else(|| refused(format!("'[' in \"{part}\" has no ']'")))?;
                Token::One(class(inside, part)?)
            }
            '{' => {
                let inside = up_to(&mut rest, '}')
                    .ok_or_else(|| refused(format!("'{{' in \"{part}\" has no '}}'")))?;
                let words = inside.split(',').map(|word| match word {
                    "" => Err(refused(format!(
                        "\"{{{inside}}}\" wants a word between its commas"
                    ))),
                    _ => plain(word).map(str::to_owned),
                });
                Token::Words(words.collect::<ModelResult<_>>()?)
            }
            c => {
                plain(c.encode_utf8(&mut [0; 4]))?;
                Token::One(One::Is(c))
            }
        };
        tokens.push(token);
    }
    Ok(tokens)
}

/// What stands before `close`, which goes too; None where there is none.
fn up_to<'a>(rest: &mut std::str::Chars<'a>, close: char) -> Option<&'a str> {
    let (inside, after) = rest.as_str().split_once(close)?;
    *rest = after.chars();
    Some(inside)
}

/// `text`, where all of it may stand in an address.
fn plain(text: &str) -> ModelResult<&str> {
    super::validate_address_part(text).map_err(|error| refused(error.0))?;
    Ok(text)
}

/// The inside of `[…]`: characters and `a-z` ranges, after a `!` all but those.
fn class(inside: &str, part: &str) -> ModelResult<One> {
    let (listed, but) = match inside.strip_prefix('!') {
        Some(listed) => (listed, true),
        None => (inside, false),
    };
    if listed.is_empty() {
        return Err(refused(format!(
            "\"[{inside}]\" in \"{part}\" lists nothing"
        )));
    }
    let mut ranges = Vec::new();
    let mut rest = plain(listed)?.chars();
    while let Some(from) = rest.next() {
        // A dash at the end stands for itself.
        let mut ahead = rest.clone();
        let to = match (ahead.next(), ahead.next()) {
            (Some('-'), Some(to)) => {
                rest = ahead;
                to
            }
            _ => from,
        };
        // OSC doesn't say what a range the wrong way round is; read as meant.
        ranges.push((from.min(to), from.max(to)));
    }
    Ok(One::In { ranges, but })
}

/// A part with wildcards. A place takes one character and leads on to others.
#[derive(Clone, Debug, PartialEq)]
struct Glob {
    /// What each place takes, and where a match may stand after it.
    places: Vec<(One, u128)>,
    /// Where a match may stand before the first character.
    start: u128,
}

impl Glob {
    fn of(tokens: &[Token]) -> ModelResult<Self> {
        let mut glob = Self {
            places: Vec::new(),
            start: END,
        };
        // From the end, so what comes after a token is known when it is placed.
        for token in tokens.iter().rev() {
            let after = glob.start;
            glob.start = match token {
                Token::One(one) => glob.place(one.clone(), after)?,
                Token::Run => {
                    let place = glob.place(One::Any, after)?;
                    glob.places.last_mut().expect("just placed").1 |= place;
                    after | place
                }
                Token::Words(words) => {
                    let mut starts = 0;
                    for word in words {
                        let mut start = after;
                        for c in word.chars().rev() {
                            start = glob.place(One::Is(c), start)?;
                        }
                        starts |= start;
                    }
                    starts
                }
            };
        }
        Ok(glob)
    }

    /// Adds a place that leads on to `after`; its own bit.
    fn place(&mut self, takes: One, after: u128) -> ModelResult<u128> {
        let at = self.places.len();
        if at == PLACES {
            return Err(refused(
                "a part with wildcards is too long (127 characters at most)".into(),
            ));
        }
        self.places.push((takes, after));
        Ok(1 << at)
    }

    fn matches(&self, name: &str) -> bool {
        let mut at = self.start;
        for c in name.chars() {
            let mut standing = at & !END;
            at = 0;
            while standing != 0 {
                let (takes, after) = &self.places[standing.trailing_zeros() as usize];
                if takes.takes(c) {
                    at |= after;
                }
                standing &= standing - 1;
            }
            if at == 0 {
                return false;
            }
        }
        at & END != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(text: &str) -> Pick {
        Pick::parse(text).unwrap_or_else(|error| panic!("{text}: {error}"))
    }

    #[test]
    fn an_address_picks_itself_and_everything_beneath_it() {
        let pad = pick("/pad");
        for address in ["/pad", "/pad/xy", "/pad/z/fine"] {
            assert!(pad.picks(address), "{address}");
        }
        for address in ["/pads", "/pa", "/other/pad", "/", "pad", ""] {
            assert!(!pad.picks(address), "{address}");
        }
        assert!(pick("/pad/xy").picks("/pad/xy"));
        assert!(!pick("/pad/xy").picks("/pad"));
    }

    #[test]
    fn nothing_picks_everything() {
        let all = pick("");
        assert!(all.is_everything() && all.picks("/a/b") && all.picks("/"));
        assert!(!pick("/a").is_everything());
    }

    #[test]
    fn a_pick_says_how_much_of_the_address_it_names() {
        assert_eq!(pick("/pad").picked("/pad/xy"), Some(4));
        assert_eq!(pick("/p*").picked("/päd/xy"), Some("/päd".len()));
        assert_eq!(pick("/pad/xy").picked("/pad/xy"), Some(7));
        assert_eq!(pick("").picked("/pad"), Some(0));
        assert_eq!(pick("/x").picked("/pad"), None);
    }

    #[test]
    fn wildcards_work_inside_a_part_and_never_cross_a_slash() {
        for (text, picks, passes_by) in [
            (
                "/p/*/pos",
                &["/p/1/pos", "/p/12/pos/x"][..],
                &["/p/pos", "/p/1/2/pos"][..],
            ),
            ("/*", &["/a", "/a/b", "/"], &["a"]),
            ("/a*c", &["/ac", "/abc", "/abcc"], &["/ab", "/ab/c"]),
            ("/*a*b*", &["/ab", "/xaxbx", "/aab"], &["/ba", "/a"]),
            ("/?", &["/a", "/é"], &["/ab", "/"]),
            ("/t[0-3]", &["/t0", "/t3"], &["/t4", "/t", "/t01"]),
            ("/t[3-0]", &["/t0", "/t3"], &["/t4"]),
            ("/t[!0-3x]", &["/t4", "/ty"], &["/t0", "/tx", "/t"]),
            ("/t[a-]", &["/ta", "/t-"], &["/tb"]),
            (
                "/{kick,snare}",
                &["/kick", "/snare/x"],
                &["/kic", "/kicksnare"],
            ),
            ("/{a,ab}c", &["/ac", "/abc"], &["/ab", "/c"]),
            ("/x{1,2}*", &["/x1", "/x2go"], &["/x3", "/x"]),
        ] {
            let pick = pick(text);
            for address in picks {
                assert!(pick.picks(address), "{text} picks {address}");
            }
            for address in passes_by {
                assert!(!pick.picks(address), "{text} leaves {address}");
            }
        }
    }

    #[test]
    fn many_wildcards_cost_no_more_than_their_length() {
        let text = format!("/{}b", "*a".repeat(60));
        let started = std::time::Instant::now();
        assert!(!pick(&text).picks(&format!("/{}", "a".repeat(20_000))));
        // Tried one after another, these would never end.
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn a_pick_that_could_match_nothing_is_refused_with_its_reason() {
        for (text, reason) in [
            ("pad", "start with a slash"),
            ("/", "empty part"),
            ("/pad/", "empty part"),
            ("//pad", "empty part"),
            ("/t[0-3", "has no ']'"),
            ("/t[]", "lists nothing"),
            ("/t[!]", "lists nothing"),
            ("/{a,b", "has no '}'"),
            ("/{a,,b}", "between its commas"),
            ("/{}", "between its commas"),
            ("/a b", "space"),
            ("/a]", "']'"),
            ("/{a*,b}", "'*'"),
            ("/#", "'#'"),
        ] {
            let error = Pick::parse(text).expect_err(text).0;
            assert!(error.contains(reason), "{text}: {error}");
            assert!(error.starts_with("messages: "), "{error}");
        }
        let long = format!("/{}", "a".repeat(MAX_PICK));
        assert!(Pick::parse(&long).is_err());
        let places = format!("/{}*", "a".repeat(PLACES));
        assert!(Pick::parse(&places).is_err());
        assert!(pick(&places[..PLACES + 1]).picks(&places[..PLACES + 1]));
    }

    #[test]
    fn what_is_typed_gains_its_first_slash_and_loses_its_last() {
        for (typed, stored) in [
            ("pad", "/pad"),
            (" /pad/ ", "/pad"),
            ("/pad//", "/pad"),
            ("/", ""),
            ("", ""),
            ("  ", ""),
        ] {
            assert_eq!(Pick::tidy(typed), stored, "{typed:?}");
        }
    }
}
