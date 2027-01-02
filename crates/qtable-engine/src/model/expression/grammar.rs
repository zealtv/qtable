//! The grammar of an expression (widened 2026-12-21): arithmetic over values and calls, with
//! brackets, calls inside calls and set items that are expressions.
//!
//! ```text
//! expression = sum
//! sum        = product { ( "+" | "-" ) product }
//! product    = primary { ( "*" | "/" | "%" ) primary }
//! primary    = integer | float | "true" | "false" | name | quoted | call | "(" expression ")"
//! call       = function "(" [ item { "," item } [ ";" drawname ] ] ")"
//! item       = range | expression
//! ```
//!
//! **How the text is read** (decided 2026-12-21: an operator splits beside a number, a call or a
//! read). Spaces are free. A run of text with no space, bracket, comma, quote or brace in it is
//! split at its operators only when every piece beside them is a number, a read (`scope.key`) or,
//! last, a function name before its bracket: `1/4`, `2*pick(0..3)`, `pick(0..3)+1`. Anything
//! else is one bare name, taken whole with its hyphens and slashes (`kick-1`, `a/b`, `4x4`), and so
//! is a run of numbers that ends on an operator before a comma or a bracket (`50%`). A read is
//! taken as far as its key goes, and a key may hold a hyphen, so `surface.gain-2` names the key
//! `gain-2`. `surface("Layer B").opacity` is a read as well: the scope, a Surface's name in quotes
//! between brackets, then the key, with no space outside the quotes. Where a value is expected a number carries its own sign (`pick(-1, 1)`, `3 - -4`);
//! after a value a `-` subtracts (`5 -1`).
//!
//! **Types.** Every expression has one type, worked out when it is typed: Int with Int gives an
//! Int, any Float gives a Float, `/` always gives a Float, a Bool counts as 1 or 0, and text in
//! arithmetic is refused. A set's type is what its items share, so `pick(true, false)` sends a
//! Bool. An Int result stops at the ends of the Int range; a result with no value (a division or
//! remainder by zero, a Float that isn't finite) sends nothing. `%` takes the sign of its right
//! side, so `x % 8` lands in 0 to 7.
//!
//! **Ranges.** Each number an expression can give is bounded when it is typed (`pick(0..3) + 1`
//! reaches 1 to 4, `x % 8` 0 to 7), which is how an address takes arithmetic safely and how Info
//! View says what an expression gives.
//!
//! **Reads of the track's Surface** (`surface.key`, built 2026-12-22) may stand wherever a number
//! may. Their types are the track's to say, and an expression is also read with no track (a set
//! opening). Then a read's type is open ([`Type::Open`]), which suits any place, what hangs on it
//! is open too, and an address isn't yet held to its range: whatever some track would take is
//! taken. The track's own check reads the same text again with the real types, so each refusal is
//! worded here once, and what stays open in the tree is settled by the values read at the send.
use super::*;
use std::borrow::Cow;

/// The functions that ship, and the name of each as typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Function {
    Pick,
    Shuffle,
    Step,
    Rand,
    /// `chance(percent)` (decided 2026-12-21): a Bool, `true` that often, the percentage held
    /// between 0 and 100.
    Chance,
}

impl Function {
    /// Every one by the name it is typed with, in the order a refusal lists them.
    const ALL: [(&'static str, Self); 5] = [
        ("pick", Self::Pick),
        ("shuffle", Self::Shuffle),
        ("step", Self::Step),
        ("rand", Self::Rand),
        ("chance", Self::Chance),
    ];

    fn of(name: &str) -> Option<Self> {
        named(&Self::ALL, name)
    }

    /// Whether it draws, so has a `true` form; `step` follows its lane's count of hits.
    fn draws(self) -> bool {
        self != Self::Step
    }
}

/// What `all` holds under `name`.
fn named<T: Copy>(all: &[(&str, T)], name: &str) -> Option<T> {
    all.iter().find(|(own, _)| *own == name).map(|(_, it)| *it)
}

/// Every function's name, from the lists the reader looks them up in, as a refusal lists them.
pub(super) fn functions() -> String {
    let drawing = Function::ALL
        .iter()
        .filter(|(_, function)| function.draws());
    let names: Vec<_> = (Function::ALL.iter().map(|(name, _)| (*name).to_owned()))
        .chain(Maths::ALL.iter().map(|(name, _)| (*name).to_owned()))
        .chain(drawing.map(|(name, _)| format!("true{name}")))
        .collect();
    names.join(", ")
}

/// The functions that draw nothing and work a number out of numbers (decided 2026-12-14, built
/// 2026-12-22): each takes numbers, a Bool counting as 1 or 0, and refuses text when typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Maths {
    /// The smallest of two numbers or more: an Int if all are Ints.
    Min,
    /// The largest of two numbers or more: an Int if all are Ints.
    Max,
    /// `clamp(x, low, high)`: `x` held between the bounds, typed in either order.
    Clamp,
    /// `scale(x, a, b, c, d)`: a Float, `x` moved from the range a to b onto c to d, not clamped.
    Scale,
    /// An Int: the nearest whole number, a half going away from 0.
    Round,
    /// An Int: the whole number at or below.
    Floor,
    /// An Int: the whole number at or above.
    Ceil,
    /// An Int: the whole number towards 0.
    Int,
    /// A Float.
    Float,
    /// The same type, without its sign.
    Abs,
    /// A Float: the sine of `x` counted in cycles (decided 2026-12-21), so `sin(0.25)` is 1.
    Sin,
    /// A Float: the cosine of `x` in cycles.
    Cos,
    /// A Float: the tangent of `x` in cycles; none at an odd quarter (`tan(0.25)`).
    Tan,
    /// A Float; none below 0.
    Sqrt,
    /// `pow(x, y)`, a Float: `x` to the `y`; none where that isn't a finite number.
    Pow,
    /// A Float: e to the `x`.
    Exp,
    /// `log(x)` or `log(x, base)`, a Float: the natural log, or to a base; none at 0 or below.
    Log,
    /// `pi()`, a Float: 3.14159…
    Pi,
    /// `mix(a, b, t)`, a Float: from `a` at `t` = 0 to `b` at `t` = 1, not clamped.
    Mix,
    /// An Int: −1, 0 or 1.
    Sign,
    /// A Bool: true where `x` is false or 0.
    Not,
    /// `ms(beats)`, a Float: that many beats in milliseconds at the send's tempo (`set.tempo`);
    /// none below 0 (decided 2026-12-21: musical time compiled to clock time as it is sent).
    Ms,
    /// `sec(beats)`, a Float: that many beats in seconds at the send's tempo; none below 0.
    Sec,
    /// `beats(ms)`, a Float: that many milliseconds in beats at the send's tempo; none below 0.
    Beats,
}

impl Maths {
    /// Every one by the name it is typed with, in the order a refusal lists them.
    const ALL: [(&'static str, Self); 24] = [
        ("min", Self::Min),
        ("max", Self::Max),
        ("clamp", Self::Clamp),
        ("scale", Self::Scale),
        ("round", Self::Round),
        ("floor", Self::Floor),
        ("ceil", Self::Ceil),
        ("int", Self::Int),
        ("float", Self::Float),
        ("abs", Self::Abs),
        ("sin", Self::Sin),
        ("cos", Self::Cos),
        ("tan", Self::Tan),
        ("sqrt", Self::Sqrt),
        ("pow", Self::Pow),
        ("exp", Self::Exp),
        ("log", Self::Log),
        ("pi", Self::Pi),
        ("mix", Self::Mix),
        ("sign", Self::Sign),
        ("not", Self::Not),
        ("ms", Self::Ms),
        ("sec", Self::Sec),
        ("beats", Self::Beats),
    ];

    fn of(name: &str) -> Option<Self> {
        named(&Self::ALL, name)
    }

    /// How many numbers it takes, as said when it is given another count.
    fn usage(self, name: &str) -> String {
        match self {
            Self::Min | Self::Max => format!("{name} takes two numbers or more: {name}(0, x)"),
            Self::Clamp => format!("{name} takes three numbers: {name}(x, 0, 1)"),
            Self::Scale => format!("{name} takes five numbers: {name}(x, 0, 1, 0, 127)"),
            Self::Pow => format!("{name} takes two numbers: {name}(x, 2)"),
            Self::Log => format!("{name} takes one number or two: {name}(x) or {name}(x, 10)"),
            Self::Pi => format!("{name} takes nothing: {name}()"),
            Self::Mix => format!("{name} takes three numbers: {name}(a, b, 0.5)"),
            Self::Ms | Self::Sec => {
                format!("{name} takes one number, a count of beats: {name}(0.75)")
            }
            Self::Beats => format!("{name} takes one number, milliseconds: {name}(250)"),
            Self::Not => format!("{name} takes true, false or a number: {name}(x)"),
            _ => format!("{name} takes one number: {name}(x)"),
        }
    }

    fn takes(self, count: usize) -> bool {
        match self {
            Self::Min | Self::Max => count >= 2,
            Self::Clamp => count == 3,
            Self::Scale => count == 5,
            Self::Pow => count == 2,
            Self::Log => count == 1 || count == 2,
            Self::Pi => count == 0,
            Self::Mix => count == 3,
            _ => count == 1,
        }
    }

    /// What it gives from arguments that are `numbers` together ([`number_type`]).
    fn ty(self, numbers: Type) -> Type {
        match self {
            Self::Min | Self::Max | Self::Clamp | Self::Abs => numbers,
            Self::Scale | Self::Float | Self::Mix | Self::Pi => Type::Float,
            Self::Ms | Self::Sec | Self::Beats => Type::Float,
            Self::Sin | Self::Cos | Self::Tan | Self::Sqrt | Self::Pow | Self::Exp | Self::Log => {
                Type::Float
            }
            Self::Round | Self::Floor | Self::Ceil | Self::Int | Self::Sign => Type::Int,
            Self::Not => Type::Bool,
        }
    }

    /// A Float made whole, for `round`, `floor`, `ceil` and `int`: stops at the ends of the Int
    /// range, as an Int result does.
    fn whole(self, value: f64) -> f64 {
        match self {
            Self::Round => value.round(),
            Self::Floor => value.floor(),
            Self::Ceil => value.ceil(),
            _ => value.trunc(),
        }
    }

    /// Whether it reads the send's tempo, so is worked out at each send whatever its argument.
    fn reads_tempo(self) -> bool {
        matches!(self, Self::Ms | Self::Sec | Self::Beats)
    }

    /// For `ms`, `sec` and `beats`: what a count is multiplied by at `tempo` beats per minute.
    fn per_unit(self, tempo: f64) -> f64 {
        match self {
            Self::Ms => 60_000.0 / tempo,
            Self::Sec => 60.0 / tempo,
            _ => tempo / 60_000.0,
        }
    }
}

/// The scope words, the first word of a read: in use (`surface`, `target`, and those the later
/// reads take: `hit`, `var` and `path`, `clip`, `set`) and held back (`track`, `mixer`) (decided
/// 2026-12-21). A bare name that starts with one and a dot must be quoted to stay text.
pub(super) const SCOPES: [&str; 9] = [
    "surface", "target", "hit", "path", "clip", "set", "track", "mixer", "var",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl Op {
    fn symbol(self) -> char {
        match self {
            Self::Add => '+',
            Self::Sub => '-',
            Self::Mul => '*',
            Self::Div => '/',
            Self::Rem => '%',
        }
    }

    pub(super) fn of(c: u8) -> Option<Self> {
        Some(match c {
            b'+' => Self::Add,
            b'-' => Self::Sub,
            b'*' => Self::Mul,
            b'/' => Self::Div,
            b'%' => Self::Rem,
            _ => return None,
        })
    }
}

/// What a node gives, fixed when it is typed. In an address numbers and names mix as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Type {
    Int,
    Float,
    Bool,
    String,
    Text,
    /// It hangs on a read of the track's Surface: settled by the values read at the send
    /// ([`Node::type_with`]).
    Open,
}

impl Type {
    /// The type of a Surface argument.
    pub(super) fn of(field: FieldType) -> Self {
        match field {
            FieldType::Int => Self::Int,
            FieldType::Float => Self::Float,
            FieldType::Bool => Self::Bool,
            // Only a read alone sends a colour as one: worked with, it is its hex text
            // (`ReadValue::worked`).
            FieldType::String | FieldType::Colour => Self::String,
        }
    }

    /// The Surface argument type it sends as. Not asked of an open type.
    pub(super) fn field(self) -> FieldType {
        match self {
            Self::Int => FieldType::Int,
            Self::Float | Self::Open => FieldType::Float,
            Self::Bool => FieldType::Bool,
            Self::String | Self::Text => FieldType::String,
        }
    }

    fn is_text(self) -> bool {
        matches!(self, Self::String | Self::Text)
    }
}

/// The type arithmetic over numbers gives: a Float where any is one, a Bool counting as a whole
/// number, open where that hangs on a read. None where one is text, or has no type itself.
fn number_type(types: impl IntoIterator<Item = Option<Type>>) -> Option<Type> {
    let mut number = Type::Int;
    for ty in types {
        match ty? {
            Type::String | Type::Text => return None,
            Type::Float => number = Type::Float,
            Type::Open if number == Type::Int => number = Type::Open,
            Type::Open | Type::Int | Type::Bool => {}
        }
    }
    Some(number)
}

/// The type an operator gives over its two sides: `/` always a Float.
fn binary_type(op: Op, left: Type, right: Type) -> Option<Type> {
    let ty = number_type([Some(left), Some(right)])?;
    Some(if op == Op::Div { Type::Float } else { ty })
}

/// The one type a set's items share: all text, all Bools, or all numbers, a Float where any is
/// one. An open item suits any, and leaves the set open unless the others settle it
/// (`pick(0.5, surface.x)` is a Float). None where they mix, or one has no type itself.
fn set_type(types: impl IntoIterator<Item = Option<Type>>) -> Option<Type> {
    let (mut text, mut bools, mut wholes, mut floats) = (false, false, false, false);
    let mut open = false;
    for ty in types {
        match ty? {
            Type::String | Type::Text => text = true,
            Type::Bool => bools = true,
            Type::Int => wholes = true,
            Type::Float => floats = true,
            Type::Open => open = true,
        }
    }
    match (text, bools, wholes || floats) {
        (true, false, false) => Some(Type::String),
        (false, true, false) => Some(Type::Bool),
        (false, false, true) if floats => Some(Type::Float),
        (false, false, true) if !open => Some(Type::Int),
        (false, false, _) => Some(Type::Open),
        _ => None,
    }
}

/// What a read of the track's Surface is, as the reader is told: None with no track, which leaves
/// it [`Type::Open`], else the track's own.
pub(super) type ReadTypes<'a> = &'a dyn Fn(&Reference) -> Option<ReadType>;

/// What one send works an expression out from: its draw, and each value it reads from the track's
/// Surface, in the order of [`Expression::references`].
#[derive(Clone, Copy)]
pub(super) struct Reading<'a> {
    pub(super) draw: &'a Draw,
    pub(super) reads: &'a [ReadValue],
}

impl<'a> Reading<'a> {
    /// For an expression that reads no Surface value.
    pub(super) fn drawing(draw: &'a Draw) -> Self {
        Self { draw, reads: &[] }
    }

    fn type_of(&self, node: &Node) -> Type {
        // Checked against the track before it is worked out, so it has one.
        node.type_with(&|index| self.reads.get(index).map_or(Type::Int, |r| Type::of(r.ty)))
            .unwrap_or(Type::Int)
    }

    fn value(&self, index: usize) -> Option<Value<'a>> {
        Some(match self.reads.get(index)?.value.as_ref()? {
            OscArgument::Int(value) => Value::Int(*value),
            OscArgument::Float(value) => finite(f64::from(*value))?,
            OscArgument::Bool(value) => Value::Bool(*value),
            OscArgument::String(value) => Value::Name(value),
            // `ReadValue::worked` has made text of it.
            OscArgument::Colour(_) => return None,
        })
    }
}

/// One checked node of an expression.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Node {
    Int(i32),
    Float(f32),
    Bool(bool),
    Name(String),
    Call(Box<Call>),
    Binary(Box<Binary>),
    Apply(Box<Apply>),
    /// `hit.n` (decided 2026-12-21): the count of its lane's hits since the launch, from 0, or of a
    /// fired row's fires, as `shuffle` and `step` count ([`Draw::count`]).
    HitCount,
    /// A read only a script's row has (decided 2027-01-01): `hit.note`, `hit.value`, `hit.length` or
    /// `hit.level`, from [`Draw::row`], with what the row's marks say of it.
    Row(RowRead, RowValue),
    /// A time read (decided 2026-12-21): `clip.phase`, `clip.beat`, `set.beat` or `set.tempo`,
    /// from where the send falls ([`Draw::time`]).
    Time(TimeRead),
    /// A read of the track's Surface: its place in [`Expression::references`].
    Read {
        index: usize,
        ty: Type,
        /// The numbers it can give, for a path variable whose values are all numbers.
        whole: Option<(i32, i32)>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Binary {
    op: Op,
    left: Node,
    right: Node,
    ty: Type,
}

/// A function of [`Maths`] over its arguments, in the order typed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Apply {
    maths: Maths,
    args: Vec<Node>,
    ty: Type,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Call {
    pub(super) function: Function,
    /// Drawn from the session's seed as well as the set's: different every engine start.
    pub(super) fresh: bool,
    /// What its draws are keyed on: its draw name, or else its own spelling ([`expression_key`]), and in a
    /// script its row with that ([`RowReads::draw_key`]).
    pub(super) key: u64,
    pub(super) body: Body,
    ty: Type,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Body {
    /// `pick`, `shuffle` or `step`: the items in the order typed, and how many values they hold.
    Set { items: Vec<Item>, count: u64 },
    /// `rand` of two whole numbers: both ends included.
    WholeRange(i32, i32),
    /// `rand` with either end a Float: low ≤ x < high.
    FloatRange(f32, f32),
    /// `rand` with a bound worked out at each send (`rand(0, pick(1..4))`), in either order:
    /// whole numbers both ends included, or a Float from the lower up to just under the higher.
    /// Float bounds that come out equal give that number (decided 2026-12-22, so a control pulled
    /// to 0 in `rand(0, surface.depth)` sends 0.0).
    Between(Box<Between>),
    /// `chance` of the percentage its node works out, held between 0 and 100: `true` that often.
    Chance(Box<Node>),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    /// Whole numbers from the first typed to the second, both included, listed in that
    /// order: `0..48` counts up and `48..0` counts down over the same values; one number is
    /// `n..n`.
    Whole(i32, i32),
    Float(f32),
    Name(String),
    Bool(bool),
    /// An item that is worked out at each send (it holds a call): one value of the set.
    Expr(Node),
}

impl Item {
    fn count(&self) -> u64 {
        match self {
            Self::Whole(first, last) => (i64::from(*last) - i64::from(*first)).unsigned_abs() + 1,
            _ => 1,
        }
    }

    fn ty(&self) -> Type {
        match self {
            Self::Whole(..) => Type::Int,
            Self::Float(_) => Type::Float,
            Self::Name(_) => Type::String,
            Self::Bool(_) => Type::Bool,
            Self::Expr(node) => node.ty(),
        }
    }
}

/// `rand`'s bounds where either is worked out at each send: kept in a box so a call that has none
/// stays the size it was.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Between {
    low: Node,
    high: Node,
    /// Int where both bounds are whole numbers, Float where either is one, or open.
    pub(super) ty: Type,
}

/// One value as it is worked out. A Float is carried as an f64 and stored as an f32 when sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Value<'a> {
    Int(i32),
    Float(f64),
    Bool(bool),
    Name(&'a str),
}

impl Value<'_> {
    fn int(self) -> i64 {
        match self {
            Self::Int(value) => i64::from(value),
            Self::Bool(value) => i64::from(value),
            Self::Float(value) => value as i64,
            Self::Name(_) => 0,
        }
    }

    fn float(self) -> f64 {
        match self {
            Self::Int(value) => f64::from(value),
            Self::Bool(value) => f64::from(u8::from(value)),
            Self::Float(value) => value,
            Self::Name(_) => 0.0,
        }
    }
}

/// What an expression takes from the send that works it out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Needs {
    /// Anything at all: it draws, or reads the hit or the time (the tempo `ms`, `sec` and `beats`
    /// work from included), so it is worked out at each send rather than once when typed.
    pub(super) send: bool,
    /// The session's seed: a `true` function.
    pub(super) fresh: bool,
    /// Its lane's count of hits: `shuffle`, `step` or `hit.n`.
    pub(super) count: bool,
    /// The clip that plays the hit: `clip.phase` or `clip.beat`.
    pub(super) clip: bool,
    /// The track's Surface: `surface.key`.
    pub(super) surface: bool,
}

impl Needs {
    fn with(self, other: Self) -> Self {
        Self {
            send: self.send || other.send,
            fresh: self.fresh || other.fresh,
            count: self.count || other.count,
            clip: self.clip || other.clip,
            surface: self.surface || other.surface,
        }
    }
}

impl Node {
    /// The value one send gives; None where it has no value (÷ 0, a Float that isn't finite, a
    /// Surface value that is nothing then). Its kind is the node's type.
    pub(super) fn eval<'a>(&'a self, at: &Reading<'a>) -> Option<Value<'a>> {
        match self {
            Self::Int(value) => Some(Value::Int(*value)),
            Self::Float(value) => Some(Value::Float(f64::from(*value))),
            Self::Bool(value) => Some(Value::Bool(*value)),
            Self::Name(name) => Some(Value::Name(name)),
            Self::Call(call) => call.eval(at),
            Self::Binary(binary) => {
                let left = binary.left.eval(at)?;
                let right = binary.right.eval(at)?;
                arithmetic(binary.op, binary.ty, left, right)
            }
            Self::Apply(apply) => apply.eval(at),
            Self::HitCount => Some(Value::Int(i32::try_from(at.draw.count).unwrap_or(i32::MAX))),
            Self::Row(read, value) => Some(read.value(*value, &at.draw.row)),
            Self::Time(read) => finite(read.value(&at.draw.time)?),
            Self::Read { index, .. } => at.value(*index),
        }
    }

    /// The type it has where `read` says what each Surface value is; None where that doesn't type
    /// (text in arithmetic, a set that mixes). The same rules the reader checks by, asked of the
    /// tree, so a send costs no reading of the text.
    pub(super) fn type_with(&self, read: &dyn Fn(usize) -> Type) -> Option<Type> {
        match self {
            Self::Read { index, .. } => Some(read(*index)),
            Self::Binary(binary) => binary_type(
                binary.op,
                binary.left.type_with(read)?,
                binary.right.type_with(read)?,
            ),
            Self::Apply(apply) => {
                let args = number_type(apply.args.iter().map(|arg| arg.type_with(read)))?;
                Some(apply.maths.ty(args))
            }
            Self::Call(call) => call.type_with(read),
            Self::Int(_)
            | Self::Float(_)
            | Self::Bool(_)
            | Self::Name(_)
            | Self::HitCount
            | Self::Row(..)
            | Self::Time(_) => Some(self.ty()),
        }
    }

    /// Whether nothing in it draws, counts hits or reads the time.
    pub(super) fn reads_alone(&self) -> bool {
        let mut alone = match self {
            Self::Call(_) | Self::HitCount | Self::Row(..) | Self::Time(_) => false,
            Self::Apply(apply) => !apply.maths.reads_tempo(),
            _ => true,
        };
        self.each_child(&mut |child| alone &= child.reads_alone());
        alone
    }

    /// The nodes straight inside it, in the order they are worked out. Every question asked of a
    /// whole tree goes through here, and the matches name every kind of node, body and item, so a
    /// new one can't be left out of an answer unnoticed.
    fn each_child<'a>(&'a self, visit: &mut dyn FnMut(&'a Node)) {
        match self {
            Self::Int(_)
            | Self::Float(_)
            | Self::Bool(_)
            | Self::Name(_)
            | Self::HitCount
            | Self::Row(..)
            | Self::Time(_)
            | Self::Read { .. } => {}
            Self::Call(call) => call.each_child(visit),
            Self::Binary(binary) => {
                visit(&binary.left);
                visit(&binary.right);
            }
            Self::Apply(apply) => apply.args.iter().for_each(visit),
        }
    }

    /// What it takes from the send, everything inside it included.
    pub(super) fn needs(&self) -> Needs {
        let mut needs = self.own_needs();
        self.each_child(&mut |child| needs = needs.with(child.needs()));
        needs
    }

    /// Whether `read` stands anywhere in it.
    pub(super) fn reads_row(&self, read: RowRead) -> bool {
        let mut found = matches!(self, Self::Row(own, _) if *own == read);
        self.each_child(&mut |child| found |= child.reads_row(read));
        found
    }

    /// What it takes from the send itself, whatever its parts take.
    fn own_needs(&self) -> Needs {
        let none = Needs::default();
        match self {
            Self::Int(_) | Self::Float(_) | Self::Bool(_) | Self::Name(_) | Self::Binary(_) => none,
            Self::Call(call) => Needs {
                send: true,
                fresh: call.fresh,
                count: match call.function {
                    Function::Shuffle | Function::Step => true,
                    Function::Pick | Function::Rand | Function::Chance => false,
                },
                ..none
            },
            Self::Apply(apply) => Needs {
                send: apply.maths.reads_tempo(),
                ..none
            },
            Self::HitCount => Needs {
                send: true,
                count: true,
                ..none
            },
            Self::Row(..) => Needs { send: true, ..none },
            Self::Time(read) => Needs {
                send: true,
                clip: read.reads_clip(),
                ..none
            },
            Self::Read { .. } => Needs {
                send: true,
                surface: true,
                ..none
            },
        }
    }

    /// Whether every send gives it a value, as an address needs: no division or remainder by
    /// something that can be 0, no `scale` from a range that can have no width, and no Float
    /// that can grow past what a number holds. A clip read counts as having one: only a fired row
    /// with no clip playing lacks it, and that row sends nothing and says why. So does a Surface
    /// value: one that is nothing (an Enum past its options) skips its send the same way.
    fn always_has_value(&self) -> bool {
        let finite = || match self.span() {
            Span::Float(low, high) => low.is_finite() && high.is_finite(),
            Span::Int(..) | Span::None => true,
        };
        let own = match self {
            Self::Int(_)
            | Self::Float(_)
            | Self::Bool(_)
            | Self::Name(_)
            | Self::HitCount
            | Self::Row(..)
            | Self::Time(_)
            | Self::Read { .. } => true,
            Self::Call(call) => match &call.body {
                // Its bounds go into an f32, which holds less than the Floats they are worked in.
                Body::Between(_) => match call.body_span() {
                    Span::Float(low, high) => (low as f32).is_finite() && (high as f32).is_finite(),
                    Span::Int(..) | Span::None => true,
                },
                Body::Set { .. }
                | Body::Chance(_)
                | Body::WholeRange(..)
                | Body::FloatRange(..) => true,
            },
            Self::Binary(binary) => {
                !(matches!(binary.op, Op::Div | Op::Rem) && binary.right.span().holds_zero())
                    && finite()
            }
            Self::Apply(apply) => finite() && apply.always_has_value(),
        };
        let mut always = own;
        self.each_child(&mut |child| always = always && child.always_has_value());
        always
    }

    /// Whether it is worked out at each send rather than once when typed ([`Needs::send`]).
    fn has_call(&self) -> bool {
        self.needs().send
    }

    /// The numbers it can give, worked out from its parts.
    pub(super) fn span(&self) -> Span {
        match self {
            Self::Int(value) => Span::Int(i64::from(*value), i64::from(*value)),
            Self::Float(value) => Span::Float(f64::from(*value), f64::from(*value)),
            Self::Bool(value) => Span::Int(i64::from(*value), i64::from(*value)),
            Self::Name(_) => Span::None,
            Self::Call(call) => call.span(),
            Self::Binary(binary) => binary_span(
                binary.op,
                binary.ty,
                binary.left.span(),
                binary.right.span(),
            ),
            Self::Apply(apply) => apply.span(),
            Self::HitCount => Span::Int(0, i64::from(i32::MAX)),
            Self::Row(read, value) => read.span(*value),
            Self::Time(read) => time_span(*read),
            // Nothing bounds a parameter's value but its type (decided 2026-12-22): its own range
            // may be edited later, under a message already typed. A path variable's values bound
            // it: an edit to them that breaks a message leaves it dangling.
            Self::Read {
                whole: Some((low, high)),
                ..
            } => Span::Int(i64::from(*low), i64::from(*high)),
            Self::Read { ty, .. } => match ty {
                Type::Int | Type::Bool => Span::Int(i64::from(i32::MIN), i64::from(i32::MAX)),
                Type::String | Type::Text => Span::None,
                // A Float goes out as an f32, so arithmetic on one stays a number in the f64 it is
                // worked out in.
                Type::Float | Type::Open => Span::Float(f64::from(f32::MIN), f64::from(f32::MAX)),
            },
        }
    }

    pub(super) fn ty(&self) -> Type {
        match self {
            Self::Int(_) => Type::Int,
            Self::Float(_) => Type::Float,
            Self::Bool(_) => Type::Bool,
            Self::Name(_) => Type::String,
            Self::Call(call) => call.ty,
            Self::Binary(binary) => binary.ty,
            Self::Apply(apply) => apply.ty,
            Self::HitCount => Type::Int,
            Self::Row(read, value) => read.ty(*value),
            Self::Time(_) => Type::Float,
            Self::Read { ty, .. } => *ty,
        }
    }
}

/// The numbers a time read can give. A phase runs from 0 up to 1; a beat from 0 up, with no top
/// worth saying (the largest Float stands for it, as the largest Int does for `hit.n`); and a
/// tempo is above 0 (a set's tempo is positive and finite), so dividing by it always has a value.
fn time_span(read: TimeRead) -> Span {
    match read {
        TimeRead::ClipPhase => Span::Float(0.0, 1.0),
        TimeRead::ClipBeat | TimeRead::SetBeat => Span::Float(0.0, f64::from(f32::MAX)),
        TimeRead::SetTempo => Span::Float(f64::MIN_POSITIVE, f64::MAX),
    }
}

/// A Float that has a value: None where it isn't a finite number. A −0 goes out as 0.
fn finite(value: f64) -> Option<Value<'static>> {
    value.is_finite().then_some(Value::Float(value + 0.0))
}

/// The natural log; None at 0 or below.
fn ln(x: f64) -> Option<f64> {
    (x > 0.0).then(|| libm::log(x))
}

/// The sine of `x` cycles. Worked from `x`'s place in its cycle, so a quarter is exact
/// (`sin(0.25)` is 1, `sin(0.5)` is 0), and through `libm`, so it gives the same bits on every
/// platform (decided 2026-12-21, as the particle simulation's maths does).
fn sin_cycles(x: f64) -> f64 {
    let place = x - libm::floor(x);
    let quarter = libm::round(place * 4.0);
    let angle = (place - quarter / 4.0) * std::f64::consts::TAU;
    // `+ 0.0` turns a −0 into 0.
    (match quarter as u8 % 4 {
        0 => libm::sin(angle),
        1 => libm::cos(angle),
        2 => -libm::sin(angle),
        _ => -libm::cos(angle),
    }) + 0.0
}

fn cos_cycles(x: f64) -> f64 {
    sin_cycles(x + 0.25)
}

impl Maths {
    /// A function of one number; None where it has no value.
    fn of_one(self, x: f64) -> Option<f64> {
        Some(match self {
            Self::Sin => sin_cycles(x),
            Self::Cos => cos_cycles(x),
            Self::Tan => {
                let cos = cos_cycles(x);
                if cos == 0.0 {
                    return None;
                }
                sin_cycles(x) / cos
            }
            Self::Sqrt if x < 0.0 => return None,
            Self::Sqrt => libm::sqrt(x),
            Self::Exp => libm::exp(x),
            _ => unreachable!("a function of one number"),
        })
    }
}

impl Apply {
    fn eval<'a>(&'a self, at: &Reading<'a>) -> Option<Value<'a>> {
        let args = &self.args;
        let float = match self.ty {
            Type::Open => args.iter().any(|arg| at.type_of(arg) == Type::Float),
            ty => ty == Type::Float,
        };
        Some(match self.maths {
            Maths::Min | Maths::Max => {
                let min = self.maths == Maths::Min;
                let mut values = args.iter().map(|arg| arg.eval(at));
                let first = values.next()??;
                if float {
                    let mut best = first.float();
                    for value in values {
                        let value = value?.float();
                        best = if min {
                            best.min(value)
                        } else {
                            best.max(value)
                        };
                    }
                    Value::Float(best)
                } else {
                    let mut best = first.int();
                    for value in values {
                        let value = value?.int();
                        best = if min {
                            best.min(value)
                        } else {
                            best.max(value)
                        };
                    }
                    Value::Int(saturate(best))
                }
            }
            Maths::Clamp => {
                let x = args[0].eval(at)?;
                let (a, b) = (args[1].eval(at)?, args[2].eval(at)?);
                if float {
                    let (a, b) = (a.float(), b.float());
                    Value::Float(x.float().clamp(a.min(b), a.max(b)))
                } else {
                    let (a, b) = (a.int(), b.int());
                    Value::Int(saturate(x.int().clamp(a.min(b), a.max(b))))
                }
            }
            Maths::Scale => {
                let mut values = [0.0; 5];
                for (value, arg) in values.iter_mut().zip(args) {
                    *value = arg.eval(at)?.float();
                }
                let [x, a, b, c, d] = values;
                let value = (x - a) / (b - a) * (d - c) + c;
                return value.is_finite().then_some(Value::Float(value));
            }
            Maths::Round | Maths::Floor | Maths::Ceil | Maths::Int => match args[0].eval(at)? {
                Value::Float(value) => Value::Int(saturate(self.maths.whole(value) as i64)),
                value => Value::Int(saturate(value.int())),
            },
            Maths::Float => Value::Float(args[0].eval(at)?.float()),
            Maths::Abs => match args[0].eval(at)? {
                Value::Float(value) => Value::Float(value.abs()),
                value => Value::Int(saturate(value.int().abs())),
            },
            Maths::Sign => {
                let value = args[0].eval(at)?.float();
                Value::Int(i32::from(value > 0.0) - i32::from(value < 0.0))
            }
            Maths::Not => Value::Bool(args[0].eval(at)?.float() == 0.0),
            Maths::Pi => Value::Float(std::f64::consts::PI),
            Maths::Sin | Maths::Cos | Maths::Tan | Maths::Sqrt | Maths::Exp => {
                let x = args[0].eval(at)?.float();
                finite(self.maths.of_one(x)?)?
            }
            Maths::Pow => {
                let (x, y) = (args[0].eval(at)?.float(), args[1].eval(at)?.float());
                finite(libm::pow(x, y))?
            }
            Maths::Log => {
                let x = args[0].eval(at)?.float();
                let value = match args.get(1) {
                    None => ln(x)?,
                    Some(base) => ln(x)? / ln(base.eval(at)?.float())?,
                };
                finite(value)?
            }
            Maths::Mix => {
                let (a, b) = (args[0].eval(at)?.float(), args[1].eval(at)?.float());
                let t = args[2].eval(at)?.float();
                finite(a + (b - a) * t)?
            }
            Maths::Ms | Maths::Sec | Maths::Beats => {
                let x = args[0].eval(at)?.float();
                let tempo = at.draw.time.tempo;
                if x < 0.0 || tempo <= 0.0 {
                    return None;
                }
                finite(x * self.maths.per_unit(tempo))?
            }
        })
    }

    /// The numbers it can give, from the numbers its arguments can.
    fn span(&self) -> Span {
        let spans = || self.args.iter().map(Node::span);
        let float = self.ty == Type::Float;
        match self.maths {
            Maths::Min | Maths::Max => {
                let min = self.maths == Maths::Min;
                if float {
                    let (low, high) = spans()
                        .map(Span::floats)
                        .reduce(|(a, b), (c, d)| {
                            if min {
                                (a.min(c), b.min(d))
                            } else {
                                (a.max(c), b.max(d))
                            }
                        })
                        .unwrap_or((0.0, 0.0));
                    Span::Float(low, high)
                } else {
                    let (low, high) = spans()
                        .map(Span::ints)
                        .reduce(|(a, b), (c, d)| {
                            if min {
                                (a.min(c), b.min(d))
                            } else {
                                (a.max(c), b.max(d))
                            }
                        })
                        .unwrap_or((0, 0));
                    Span::Int(low, high)
                }
            }
            Maths::Clamp => {
                // With L the lower bound and U the higher, clamp(x, L, U) ≥ max(L, min(x, U))
                // and ≤ min(U, max(x, L)).
                let x = self.args[0].span();
                let (a, b) = (self.args[1].span(), self.args[2].span());
                if float {
                    let ((x0, x1), (a0, a1), (b0, b1)) = (x.floats(), a.floats(), b.floats());
                    let (l0, l1, u0, u1) = (a0.min(b0), a1.min(b1), a0.max(b0), a1.max(b1));
                    Span::Float(l0.max(x0.min(u0)), u1.min(x1.max(l1)))
                } else {
                    let ((x0, x1), (a0, a1), (b0, b1)) = (x.ints(), a.ints(), b.ints());
                    let (l0, l1, u0, u1) = (a0.min(b0), a1.min(b1), a0.max(b0), a1.max(b1));
                    Span::Int(l0.max(x0.min(u0)), u1.min(x1.max(l1)))
                }
            }
            Maths::Scale => {
                let [x, a, b, c, d] = [0, 1, 2, 3, 4].map(|i| self.args[i].span());
                let sub = |l, r| binary_span(Op::Sub, Type::Float, l, r);
                let along = binary_span(Op::Div, Type::Float, sub(x, a), sub(b, a));
                let moved = binary_span(Op::Mul, Type::Float, along, sub(d, c));
                binary_span(Op::Add, Type::Float, moved, c)
            }
            Maths::Round | Maths::Floor | Maths::Ceil | Maths::Int => match self.args[0].span() {
                Span::Float(low, high) => {
                    let whole = |value: f64| {
                        (self.maths.whole(value) as i64)
                            .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                    };
                    Span::Int(whole(low), whole(high))
                }
                span => Span::Int(span.ints().0, span.ints().1),
            },
            Maths::Float => {
                let (low, high) = self.args[0].span().floats();
                Span::Float(low, high)
            }
            Maths::Abs => {
                let span = self.args[0].span();
                if float {
                    let (low, high) = span.floats();
                    match (low, high) {
                        _ if low >= 0.0 => Span::Float(low, high),
                        _ if high <= 0.0 => Span::Float(-high, -low),
                        _ => Span::Float(0.0, high.max(-low)),
                    }
                } else {
                    let (low, high) = span.ints();
                    let top = i64::from(i32::MAX);
                    match (low, high) {
                        _ if low >= 0 => Span::Int(low, high),
                        _ if high <= 0 => Span::Int((-high).min(top), (-low).min(top)),
                        _ => Span::Int(0, high.max(-low).min(top)),
                    }
                }
            }
            Maths::Sign => {
                let (low, high) = self.args[0].span().floats();
                let sign = |v: f64| i64::from(v > 0.0) - i64::from(v < 0.0);
                Span::Int(sign(low), sign(high))
            }
            // `false` only where the argument can't be 0, `true` only where it can't be anything else.
            Maths::Not => {
                let (low, high) = self.args[0].span().floats();
                let only_0 = low == 0.0 && high == 0.0;
                Span::Int(i64::from(only_0), i64::from(low <= 0.0 && high >= 0.0))
            }
            Maths::Pi => Span::Float(std::f64::consts::PI, std::f64::consts::PI),
            Maths::Sin | Maths::Cos => Span::Float(-1.0, 1.0),
            Maths::Tan => match tan_branch(self.args[0].span()) {
                Some((low, high)) => Span::Float(low, high),
                None => ANY,
            },
            Maths::Sqrt => {
                let (low, high) = self.args[0].span().floats();
                Span::Float(libm::sqrt(low.max(0.0)), libm::sqrt(high.max(0.0)))
            }
            Maths::Exp => {
                let (low, high) = self.args[0].span().floats();
                Span::Float(libm::exp(low), libm::exp(high))
            }
            Maths::Log => {
                let ln_span = |span: Span| {
                    let (low, high) = span.floats();
                    let ln = |v: f64| {
                        if v > 0.0 {
                            libm::log(v)
                        } else {
                            f64::NEG_INFINITY
                        }
                    };
                    Span::Float(ln(low), ln(high))
                };
                let x = ln_span(self.args[0].span());
                match self.args.get(1) {
                    None => x,
                    Some(base) => binary_span(Op::Div, Type::Float, x, ln_span(base.span())),
                }
            }
            Maths::Pow => {
                let ((a, b), (c, d)) = (self.args[0].span().floats(), self.args[1].span().floats());
                if a > 0.0 {
                    // For x above 0, x to the y is monotone in each: its ends are at the corners.
                    let corners = [
                        libm::pow(a, c),
                        libm::pow(a, d),
                        libm::pow(b, c),
                        libm::pow(b, d),
                    ];
                    Span::Float(
                        corners.iter().copied().fold(f64::INFINITY, f64::min),
                        corners.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    )
                } else {
                    ANY
                }
            }
            Maths::Mix => {
                let [a, b, t] = [0, 1, 2].map(|i| self.args[i].span());
                let along = binary_span(
                    Op::Mul,
                    Type::Float,
                    binary_span(Op::Sub, Type::Float, b, a),
                    t,
                );
                binary_span(Op::Add, Type::Float, a, along)
            }
            // From 0 (a negative count has no value) to the top count at the tempo that makes it
            // longest: a set's tempo is any above 0, so `ms` and `sec` of more than 0 have no top.
            Maths::Ms | Maths::Sec | Maths::Beats => {
                let high = self.args[0].span().floats().1.max(0.0);
                let tempo = time_span(TimeRead::SetTempo).floats();
                let longest = match self.maths {
                    Maths::Beats => tempo.1,
                    _ => tempo.0,
                };
                Span::Float(
                    0.0,
                    if high > 0.0 {
                        high * self.maths.per_unit(longest)
                    } else {
                        0.0
                    },
                )
            }
        }
    }

    /// Whether every send gives it a value, as far as its own function goes; its arguments are
    /// asked in turn by [`Node::always_has_value`].
    fn always_has_value(&self) -> bool {
        let span = |i: usize| self.args[i].span().floats();
        match self.maths {
            Maths::Scale => !binary_span(
                Op::Sub,
                Type::Float,
                self.args[2].span(),
                self.args[1].span(),
            )
            .holds_zero(),
            Maths::Tan => tan_branch(self.args[0].span()).is_some(),
            Maths::Sqrt => span(0).0 >= 0.0,
            Maths::Log => {
                span(0).0 > 0.0
                    && self.args.get(1).is_none_or(|_| {
                        let (low, high) = span(1);
                        low > 0.0 && (high < 1.0 || low > 1.0)
                    })
            }
            // Below 0, a power has a value only for some exponents: shown only above 0.
            Maths::Pow => span(0).0 > 0.0,
            Maths::Ms | Maths::Sec | Maths::Beats => span(0).0 >= 0.0,
            _ => true,
        }
    }
}

/// Any Float, where nothing bounds it.
const ANY: Span = Span::Float(f64::NEG_INFINITY, f64::INFINITY);

/// The values `tan` reaches over `span` cycles, where it lies within one branch, between two of
/// the odd quarters at which it has no value; None where it crosses one.
fn tan_branch(span: Span) -> Option<(f64, f64)> {
    let (low, high) = span.floats();
    if !(low.is_finite() && high.is_finite()) {
        return None;
    }
    // The poles sit where (x - 0.25) / 0.5 is whole.
    let pole = |x: f64| (x - 0.25) * 2.0;
    let (from, to) = (pole(low), pole(high));
    if libm::floor(to) >= from {
        return None;
    }
    let tan = |x: f64| sin_cycles(x) / cos_cycles(x);
    Some((tan(low), tan(high)))
}

impl Call {
    /// The nodes straight inside it ([`Node::each_child`]).
    fn each_child<'a>(&'a self, visit: &mut dyn FnMut(&'a Node)) {
        match &self.body {
            Body::Set { items, .. } => {
                for item in items {
                    match item {
                        Item::Expr(node) => visit(node),
                        Item::Whole(..) | Item::Float(_) | Item::Name(_) | Item::Bool(_) => {}
                    }
                }
            }
            Body::Between(between) => {
                visit(&between.low);
                visit(&between.high);
            }
            Body::Chance(percent) => visit(percent),
            Body::WholeRange(..) | Body::FloatRange(..) => {}
        }
    }

    /// Whether `read` stands anywhere in it.
    pub(super) fn reads_row(&self, read: RowRead) -> bool {
        let mut found = false;
        self.each_child(&mut |child| found |= child.reads_row(read));
        found
    }

    pub(super) fn eval<'a>(&'a self, at: &Reading<'a>) -> Option<Value<'a>> {
        let draw = at.draw;
        Some(match &self.body {
            Body::WholeRange(low, high) => {
                Value::Int(whole_in(draw.raw(self.key, self.fresh), *low, *high))
            }
            Body::FloatRange(low, high) => Value::Float(f64::from(float_in(
                draw.raw(self.key, self.fresh),
                *low,
                *high,
            ))),
            Body::Between(between) => {
                let (low, high) = (between.low.eval(at)?, between.high.eval(at)?);
                let raw = draw.raw(self.key, self.fresh);
                let float = |value: &Value| matches!(value, Value::Float(_));
                if between.ty == Type::Float || float(&low) || float(&high) {
                    let (low, high) = (low.float() as f32, high.float() as f32);
                    if !low.is_finite() || !high.is_finite() {
                        return None;
                    }
                    // Equal bounds give that number: `float_in` never falls below the lower.
                    Value::Float(f64::from(float_in(raw, low.min(high), low.max(high))))
                } else {
                    let (low, high) = (saturate(low.int()), saturate(high.int()));
                    Value::Int(whole_in(raw, low.min(high), low.max(high)))
                }
            }
            Body::Chance(percent) => {
                let percent = percent.eval(at)?.float();
                Value::Bool(chance_in(draw.raw(self.key, self.fresh), percent))
            }
            Body::Set { items, count } => {
                let value = nth(items, self.place(draw, *count), at)?;
                match value {
                    // The set is a Float where any of its items is one, drawn or not.
                    Value::Int(whole) if self.is_float(items, at) => Value::Float(f64::from(whole)),
                    value => value,
                }
            }
        })
    }

    fn is_float(&self, items: &[Item], at: &Reading) -> bool {
        match self.ty {
            Type::Open => items
                .iter()
                .any(|item| matches!(item, Item::Expr(node) if at.type_of(node) == Type::Float)),
            ty => ty == Type::Float,
        }
    }

    pub(super) fn type_with(&self, read: &dyn Fn(usize) -> Type) -> Option<Type> {
        match &self.body {
            Body::Set { items, .. } => set_type(items.iter().map(|item| match item {
                Item::Expr(node) => node.type_with(read),
                item => Some(item.ty()),
            })),
            Body::Between(between) => {
                number_type([between.low.type_with(read), between.high.type_with(read)])
            }
            Body::Chance(percent) => number_type([percent.type_with(read)]).map(|_| Type::Bool),
            Body::WholeRange(..) | Body::FloatRange(..) => Some(self.ty),
        }
    }

    /// Which of a set's `count` values one send takes: `pick` any, evenly; `shuffle` the
    /// value its lane's count of hits reaches in the round's order; `step` the value its
    /// lane's count of hits reaches in the order typed, wrapping at the end.
    fn place(&self, draw: &Draw, count: u64) -> u64 {
        match self.function {
            Function::Shuffle => draw.shuffled(self.key, self.fresh, count),
            Function::Step => draw.count % count.max(1),
            Function::Pick | Function::Rand | Function::Chance => {
                scale(draw.raw(self.key, self.fresh), count)
            }
        }
    }

    fn span(&self) -> Span {
        match (self.ty, self.body_span()) {
            (Type::Float, Span::Int(low, high)) => Span::Float(low as f64, high as f64),
            (Type::Int | Type::Float | Type::Bool | Type::Open, span) => span,
            _ => Span::None,
        }
    }

    /// The numbers its body can give, whatever its place makes of them.
    pub(super) fn body_span(&self) -> Span {
        match &self.body {
            Body::WholeRange(low, high) => Span::Int(i64::from(*low), i64::from(*high)),
            Body::FloatRange(low, high) => Span::Float(f64::from(*low), f64::from(*high)),
            Body::Between(between) => {
                let Between { low, high, ty } = between.as_ref();
                let (low, high) = (low.span(), high.span());
                if *ty == Type::Int {
                    let ((a, b), (c, d)) = (low.ints(), high.ints());
                    Span::Int(a.min(c), b.max(d))
                } else {
                    let ((a, b), (c, d)) = (low.floats(), high.floats());
                    Span::Float(a.min(c), b.max(d))
                }
            }
            // `false` only where the percentage can't rise above 0, `true` only where it can't
            // fall below 100.
            Body::Chance(percent) => {
                let (low, high) = percent.span().floats();
                Span::Int(i64::from(low >= 100.0), i64::from(high > 0.0))
            }
            Body::Set { items, .. } => items
                .iter()
                .map(|item| match item {
                    Item::Whole(first, last) => {
                        Span::Int(i64::from(*first.min(last)), i64::from(*first.max(last)))
                    }
                    Item::Float(value) => Span::Float(f64::from(*value), f64::from(*value)),
                    Item::Bool(value) => Span::Int(i64::from(*value), i64::from(*value)),
                    Item::Name(_) => Span::None,
                    Item::Expr(node) => node.span(),
                })
                .reduce(Span::hull)
                .unwrap_or(Span::None),
        }
    }
}

/// The `index`-th value of a set, counting through its items in the order typed.
pub(super) fn nth<'a>(items: &'a [Item], index: u64, at: &Reading<'a>) -> Option<Value<'a>> {
    match item_at(items, index) {
        Ok(value) => Some(value),
        Err(node) => node.eval(at),
    }
}

/// The `index`-th value of a set, or the item to work out where it is an expression. Apart from
/// the evaluator's recursion, so a set of plain values costs what it did before items could be
/// expressions.
#[inline]
fn item_at(items: &[Item], mut index: u64) -> Result<Value<'_>, &Node> {
    for item in items {
        let count = item.count();
        if index < count {
            return match item {
                Item::Whole(first, last) => {
                    let offset = index as i64;
                    let offset = if last < first { -offset } else { offset };
                    Ok(Value::Int((i64::from(*first) + offset) as i32))
                }
                Item::Float(value) => Ok(Value::Float(f64::from(*value))),
                Item::Name(name) => Ok(Value::Name(name)),
                Item::Bool(value) => Ok(Value::Bool(*value)),
                Item::Expr(node) => Err(node),
            };
        }
        index -= count;
    }
    unreachable!("a draw is scaled below the set's count")
}

/// One operator over two values of the types its node was checked for: an Int result stops at
/// the ends of the Int range, and a Float one with no value (÷ 0, not finite) gives None.
/// An open node's type is its two values'.
fn arithmetic<'a>(op: Op, ty: Type, left: Value<'a>, right: Value<'a>) -> Option<Value<'a>> {
    let float = |value: &Value| matches!(value, Value::Float(_));
    let ty = match ty {
        Type::Open if float(&left) || float(&right) => Type::Float,
        Type::Open => Type::Int,
        ty => ty,
    };
    if ty == Type::Int {
        let (a, b) = (left.int(), right.int());
        let value = match op {
            Op::Add => a + b,
            Op::Sub => a - b,
            Op::Mul => a * b,
            Op::Rem if b == 0 => return None,
            // The remainder takes the sign of the right side, as Lua's and Python's do.
            Op::Rem => match a.rem_euclid(b) {
                r if b < 0 && r != 0 => r + b,
                r => r,
            },
            Op::Div => unreachable!("a division gives a Float"),
        };
        return Some(Value::Int(saturate(value)));
    }
    let (a, b) = (left.float(), right.float());
    let value = match op {
        Op::Add => a + b,
        Op::Sub => a - b,
        Op::Mul => a * b,
        Op::Div => a / b,
        Op::Rem if b == 0.0 => return None,
        Op::Rem => {
            let r = a % b;
            if r != 0.0 && (r < 0.0) != (b < 0.0) {
                r + b
            } else {
                r
            }
        }
    };
    value.is_finite().then_some(Value::Float(value))
}

fn saturate(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// The numbers a node can give: whole numbers from the first to the second, both included, or
/// Floats between two bounds (either may be infinite where nothing bounds it). None for text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Span {
    Int(i64, i64),
    Float(f64, f64),
    None,
}

impl Span {
    fn hull(self, other: Self) -> Self {
        match (self, other) {
            (Self::Int(a, b), Self::Int(c, d)) => Self::Int(a.min(c), b.max(d)),
            (Self::None, span) | (span, Self::None) => span,
            (a, b) => {
                let ((a, b), (c, d)) = (a.floats(), b.floats());
                Self::Float(a.min(c), b.max(d))
            }
        }
    }

    fn ints(self) -> (i64, i64) {
        match self {
            Self::Int(low, high) => (low, high),
            _ => (i64::from(i32::MIN), i64::from(i32::MAX)),
        }
    }

    fn floats(self) -> (f64, f64) {
        match self {
            Self::Int(low, high) => (low as f64, high as f64),
            Self::Float(low, high) => (low, high),
            Self::None => (f64::NEG_INFINITY, f64::INFINITY),
        }
    }

    /// Whether 0 is one of the values.
    fn holds_zero(self) -> bool {
        match self {
            Self::Int(low, high) => low <= 0 && 0 <= high,
            span => {
                let (low, high) = span.floats();
                low <= 0.0 && 0.0 <= high
            }
        }
    }
}

fn binary_span(op: Op, ty: Type, left: Span, right: Span) -> Span {
    if ty == Type::Int {
        let ((a, b), (c, d)) = (left.ints(), right.ints());
        let (low, high) = match op {
            Op::Add => (a + c, b + d),
            Op::Sub => (a - d, b - c),
            Op::Mul => {
                let products = [a * c, a * d, b * c, b * d];
                (
                    *products.iter().min().unwrap_or(&0),
                    *products.iter().max().unwrap_or(&0),
                )
            }
            Op::Rem if c > 0 => {
                if a >= 0 && b < c {
                    (a, b)
                } else {
                    (0, d - 1)
                }
            }
            Op::Rem if d < 0 => {
                if b <= 0 && a > d {
                    (a, b)
                } else {
                    (c + 1, 0)
                }
            }
            Op::Rem => ((c + 1).min(0), (d - 1).max(0)),
            Op::Div => unreachable!("a division gives a Float"),
        };
        let bound = |value: i64| value.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
        return Span::Int(bound(low), bound(high));
    }
    let ((a, b), (c, d)) = (left.floats(), right.floats());
    let corners = |f: fn(f64, f64) -> f64| {
        let values = [f(a, c), f(a, d), f(b, c), f(b, d)];
        if values.iter().any(|v| v.is_nan()) {
            Span::Float(f64::NEG_INFINITY, f64::INFINITY)
        } else {
            Span::Float(
                values.iter().copied().fold(f64::INFINITY, f64::min),
                values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            )
        }
    };
    match op {
        Op::Add => Span::Float(a + c, b + d),
        Op::Sub => Span::Float(a - d, b - c),
        Op::Mul => corners(|x, y| x * y),
        Op::Div if right.holds_zero() => Span::Float(f64::NEG_INFINITY, f64::INFINITY),
        Op::Div => corners(|x, y| x / y),
        Op::Rem if c > 0.0 => Span::Float(0.0, d),
        Op::Rem if d < 0.0 => Span::Float(c, 0.0),
        Op::Rem => Span::Float(c.min(0.0), d.max(0.0)),
    }
}

/// Whether a raw draw falls in the lower `percent` of its range. The draw's unit lies in 0 to just
/// under 1, so the percentage is held between 0 and 100 by the comparison itself: 0 and below is
/// never, 100 and above always. Two calls sharing a draw name nest (where `chance(25; a)` is true,
/// `chance(50; a)` is too).
fn chance_in(raw: u64, percent: f64) -> bool {
    let unit = (raw >> 11) as f64 / (1u64 << 53) as f64;
    unit * 100.0 < percent
}

/// Maps a raw draw onto `0..bound` (multiply-shift, as follow actions scale theirs).
pub(super) fn scale(raw: u64, bound: u64) -> u64 {
    ((u128::from(raw) * u128::from(bound)) >> 64) as u64
}

fn whole_in(raw: u64, low: i32, high: i32) -> i32 {
    let span = (i64::from(high) - i64::from(low) + 1) as u64;
    (i64::from(low) + scale(raw, span) as i64) as i32
}

/// A Float with low ≤ x < high, from the draw's top 53 bits.
pub(super) fn float_in(raw: u64, low: f32, high: f32) -> f32 {
    let unit = (raw >> 11) as f64 / (1u64 << 53) as f64;
    let value = (f64::from(low) + (f64::from(high) - f64::from(low)) * unit) as f32;
    if value >= high {
        high.next_down().max(low)
    } else {
        value.max(low)
    }
}

// ---------------------------------------------------------------------------------------------
// Reading the text.

/// One piece of an expression as read, before it is checked: what it is, and its text as typed.
#[derive(Debug)]
struct Raw<'a> {
    text: &'a str,
    kind: Kind<'a>,
}

#[derive(Debug)]
enum Kind<'a> {
    Int(i32),
    Float(f32),
    Bool(bool),
    Name {
        value: Cow<'a, str>,
        quoted: bool,
    },
    /// A set's range, with its ends as typed.
    Range(i32, i32, &'a str, &'a str),
    /// `scope.key` of any scope but the Surface's.
    Read,
    /// A read of the track's Surface: its place in [`Reader::reads`].
    Surface(usize),
    Call {
        name: &'a str,
        function: Function,
        fresh: bool,
        /// None for an item left empty (`pick(1, , 2)`).
        items: Vec<Option<Raw<'a>>>,
        /// The draw name after a `;`, if any (`pick(0..48; box)`).
        named: Option<&'a str>,
    },
    /// A function of [`Maths`], with its arguments as read.
    Apply {
        name: &'a str,
        maths: Maths,
        items: Vec<Option<Raw<'a>>>,
    },
    Group(Box<Raw<'a>>),
    Binary(Op, Box<Raw<'a>>, Box<Raw<'a>>),
}

impl Raw<'_> {
    /// Itself, without the brackets round it.
    fn inner(&self) -> &Self {
        match &self.kind {
            Kind::Group(inner) => inner.inner(),
            _ => self,
        }
    }
}

type Read<T> = ModelResult<T>;

fn refuse<T>(message: impl Into<String>) -> Read<T> {
    Err(ModelError(message.into()))
}

/// Whether `c` ends a run of text: a space, a bracket, a comma, a quote or a brace.
pub(super) fn ends_run(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | ')' | ',' | ';' | '"' | '{' | '}')
}

/// The length of the read `text` opens with, `scope.key…`, as far as its key goes: letters,
/// digits, `_`, `-` and the dots between keys.
pub(super) fn read_len(text: &str) -> Option<usize> {
    let scope = SCOPES.into_iter().find(|scope| {
        text.strip_prefix(scope)
            .is_some_and(|rest| rest.starts_with('.'))
    })?;
    Some(scope.len() + 1 + key_len(&text[scope.len() + 1..]))
}

/// How far a read's keys go in `text`, which opens after the scope's dot: letters, digits, `_`,
/// `-` and the dots between keys.
pub(super) fn key_len(text: &str) -> usize {
    text.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
        .unwrap_or(text.len())
}

/// The scope, the Surface's name and the text after the dot, where `text` opens with a read that
/// names its Surface (`surface("Layer B").Cut Off`), whatever follows the dot.
pub(super) fn named_scope(text: &str) -> Option<(&'static str, String, &str)> {
    let len = ident_len(text);
    let scope =
        Reference::scope_of(&text[..len]).filter(|scope| !Reference::names_variable(scope))?;
    text[len..].strip_prefix('(')?;
    let mut reader = Reader::new(text, Place::Argument);
    reader.at = len + 1;
    if reader.peek() != Some('"') {
        return None;
    }
    let Kind::Name { value, .. } = reader.quoted().ok()?.kind else {
        return None;
    };
    let rest = reader.rest().strip_prefix(").")?;
    Some((scope, value.into_owned(), rest))
}

/// The length of the number `text` opens with: an optional sign, digits with an optional point
/// (not the first of a range's two) or a point and digits, then an optional exponent.
pub(super) fn number_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let digits = |at: &mut usize| {
        let start = *at;
        while bytes.get(*at).is_some_and(u8::is_ascii_digit) {
            *at += 1;
        }
        *at - start
    };
    let mut mantissa = digits(&mut at);
    if bytes.get(at) == Some(&b'.') && bytes.get(at + 1) != Some(&b'.') {
        at += 1;
        mantissa += digits(&mut at);
    }
    if mantissa == 0 {
        return None;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        let mut exponent = at + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        if digits(&mut exponent) > 0 {
            at = exponent;
        }
    }
    Some(at)
}

pub(super) fn ident_len(text: &str) -> usize {
    text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len())
}

/// A number as a message infers one: digits an Int, digits with a point or exponent a Float.
fn number(text: &str) -> Read<Kind<'static>> {
    if !text.contains(['.', 'e', 'E']) {
        return text.parse::<i32>().map(Kind::Int).map_err(|_| {
            let size = if text.starts_with('-') {
                "small"
            } else {
                "large"
            };
            ModelError(format!("{text} is too {size} for an Int"))
        });
    }
    match text.parse::<f32>() {
        Ok(value) if value.is_finite() => Ok(Kind::Float(value)),
        _ => refuse(format!("{text} is too large for a Float")),
    }
}

/// The byte index of the bracket that closes the one opened just before `from`, skipping
/// quoted text and the brackets inside.
fn closing_bracket(text: &str, from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, c) in super::super::message::unquoted(&text[from..]) {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(from + index),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// How deep brackets (a group's or a call's) may nest in one expression, and how many operators it
/// may hold (decided 2026-12-22). Far past anything typed by hand, and they keep the reader, the
/// checks and the evaluator, which recurse along the tree, well inside the stack.
pub(super) const MAX_DEPTH: usize = 32;
pub(super) const MAX_OPERATORS: usize = 256;

pub(super) struct Reader<'a> {
    text: &'a str,
    at: usize,
    place: Place,
    /// Operators read so far, against [`MAX_OPERATORS`].
    operators: usize,
    /// Where the unspaced run being read ends, once it is known to split at its operators, so each
    /// piece of `1+2*3` is read without scanning the run again.
    split_end: usize,
    /// Each Surface value read so far, once each, in the order met.
    reads: Vec<Reference>,
    types: ReadTypes<'a>,
    /// No track says what the reads are: what an address needs of them is left to its check.
    lenient: bool,
    /// What the row it stands in says of its hits, in a script: what opens the reads only a row has.
    row: Option<RowReads>,
}

/// Where a node's value goes: straight out (to the place the expression is parsed for, as the
/// whole expression or a set's item), or into arithmetic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ctx {
    Out,
    Arithmetic,
}

impl<'a> Reader<'a> {
    /// A reader with no track: what reads the Surface stays open.
    pub(super) fn new(text: &'a str, place: Place) -> Self {
        Self {
            lenient: true,
            ..Self::typed(text, place, &|_| None)
        }
    }

    /// A reader told what each Surface value read is on its track.
    pub(super) fn typed(text: &'a str, place: Place, types: ReadTypes<'a>) -> Self {
        Self {
            text,
            at: 0,
            place,
            operators: 0,
            split_end: 0,
            reads: Vec::new(),
            types,
            lenient: false,
            row: None,
        }
    }

    /// The same reader, for a message the row `row` sends where it is one's.
    pub(super) fn in_row(self, row: Option<RowReads>) -> Self {
        Self { row, ..self }
    }

    /// The read `text` is, where its message may take it: [`hit_read`], or in a script one of its
    /// row's.
    fn read(&self, text: &str) -> Option<Node> {
        let of_row = |row: RowReads| {
            let read = RowRead::ALL.into_iter().find(|read| read.text() == text)?;
            Some(Node::Row(read, row.value))
        };
        hit_read(text).or_else(|| self.row.and_then(of_row))
    }

    /// Whether what an address needs of `node` waits for the track that says what it reads.
    fn waits(&self, node: &Node) -> bool {
        self.lenient && node.needs().surface
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn skip_spaces(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn span(&self, start: usize) -> &'a str {
        self.text[start..self.at].trim()
    }

    /// The whole expression: what its braces hold, checked for `place`.
    /// Its Surface reads come with it, in the order its nodes number them.
    pub(super) fn expression(mut self) -> Read<(Node, Type, Vec<Reference>)> {
        let mut depth = 0usize;
        for (_, c) in super::super::message::unquoted(self.text) {
            match c {
                '(' => {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return refuse(format!(
                            "an expression can nest brackets {MAX_DEPTH} deep at most"
                        ));
                    }
                }
                ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        let raw = self.sum()?;
        self.skip_spaces();
        if !self.rest().is_empty() {
            let rest = self.rest().trim();
            return refuse(match &raw.kind {
                _ if rest.starts_with(';') => {
                    "a draw name ends the call that draws, inside its brackets: pick(0..48; box)"
                        .to_owned()
                }
                Kind::Call { name, .. } | Kind::Apply { name, .. } => {
                    format!("nothing may follow {name}(…) inside its braces: {rest}")
                }
                _ if rest.starts_with(')') => {
                    format!("a bracket closes that never opened: {}", self.text.trim())
                }
                _ => format!("nothing may follow {} inside its braces: {rest}", raw.text),
            });
        }
        if let Kind::Int(_) | Kind::Float(_) | Kind::Bool(_) | Kind::Name { .. } | Kind::Range(..) =
            raw.inner().kind
        {
            return refuse(format!(
                "a plain value needs no braces: {}",
                raw.inner().text
            ));
        }
        let (node, ty) = self.check(&raw, Ctx::Out)?;
        reaches_a_value(&node, raw.text)?;
        if self.place == Place::Address && !self.waits(&node) && !node.always_has_value() {
            return refuse(format!(
                "an address needs a value at every send, and {} may have none",
                raw.text
            ));
        }
        if self.place == Place::Address && !matches!(raw.inner().kind, Kind::Call { .. }) {
            self.address_reach(&node, ty, raw.text)?;
        }
        if !node.has_call() {
            // Worked out once, here: arithmetic of numbers alone is one value.
            return Ok((constant(&node, raw.text)?, ty, self.reads));
        }
        Ok((node, ty, self.reads))
    }

    /// Where each read of the Surface sits in the text, in the order typed.
    pub(super) fn read_spots(mut self) -> Read<Vec<std::ops::Range<usize>>> {
        let raw = self.sum()?;
        let mut found = Vec::new();
        surface_reads(&raw, &mut found);
        let start = self.text.as_ptr() as usize;
        Ok(found
            .into_iter()
            .map(|read| {
                let at = read.as_ptr() as usize - start;
                at..at + read.len()
            })
            .collect())
    }

    fn sum(&mut self) -> Read<Raw<'a>> {
        self.skip_spaces();
        let start = self.at;
        let mut left = self.product()?;
        loop {
            self.skip_spaces();
            let op = match self.rest().as_bytes().first() {
                Some(b'+') => Op::Add,
                Some(b'-') => Op::Sub,
                _ => return Ok(left),
            };
            self.at += 1;
            self.count_operator()?;
            self.value_after(&left, op)?;
            let right = self.product()?;
            left = Raw {
                text: self.span(start),
                kind: Kind::Binary(op, Box::new(left), Box::new(right)),
            };
        }
    }

    fn product(&mut self) -> Read<Raw<'a>> {
        self.skip_spaces();
        let start = self.at;
        let mut left = self.operand()?;
        loop {
            self.skip_spaces();
            let op = match self.rest().as_bytes().first() {
                Some(b'*') => Op::Mul,
                Some(b'/') => Op::Div,
                Some(b'%') => Op::Rem,
                _ => return Ok(left),
            };
            self.at += 1;
            self.count_operator()?;
            self.value_after(&left, op)?;
            let right = self.operand()?;
            left = Raw {
                text: self.span(start),
                kind: Kind::Binary(op, Box::new(left), Box::new(right)),
            };
        }
    }

    /// Refuses an operator with nothing after it (`1 +`).
    fn value_after(&mut self, left: &Raw<'a>, op: Op) -> Read<()> {
        self.skip_spaces();
        if matches!(self.peek(), None | Some(')' | ',')) {
            return refuse(format!(
                "{} {} needs a value after it",
                left.text,
                op.symbol()
            ));
        }
        Ok(())
    }

    fn count_operator(&mut self) -> Read<()> {
        self.operators += 1;
        if self.operators > MAX_OPERATORS {
            return refuse(format!(
                "an expression can hold {MAX_OPERATORS} operators at most"
            ));
        }
        Ok(())
    }

    fn operand(&mut self) -> Read<Raw<'a>> {
        self.skip_spaces();
        let start = self.at;
        match self.peek() {
            None | Some(')' | ',') => refuse("a bracket needs a value inside it: (1 + 2)"),
            Some('(') => {
                self.at += 1;
                let inner = self.sum()?;
                self.skip_spaces();
                match self.peek() {
                    Some(')') => self.at += 1,
                    // A bracket of values is a set: offered back inside pick.
                    Some(',') => return refuse(bare("0..48")),
                    _ if self.rest().starts_with("..") => {
                        let inner = closing_bracket(self.text, start + 1)
                            .map_or(&self.text[start + 1..], |close| {
                                &self.text[start + 1..close]
                            });
                        return refuse(format!(
                            "a range takes no brackets: write {} without them",
                            inner.trim()
                        ));
                    }
                    _ => {
                        return refuse(format!(
                            "the bracket before {} is never closed",
                            self.text[start + 1..].trim()
                        ));
                    }
                }
                Ok(Raw {
                    text: self.span(start),
                    kind: Kind::Group(Box::new(inner)),
                })
            }
            Some('"') => self.quoted(),
            Some(_) => self.run(),
        }
    }

    fn quoted(&mut self) -> Read<Raw<'a>> {
        let start = self.at;
        let mut value = String::new();
        let mut chars = self.text[start + 1..].char_indices();
        let end = loop {
            match chars.next() {
                Some((index, '"')) => break start + 1 + index + 1,
                Some((_, '\\')) => match chars.next() {
                    Some((_, c @ ('"' | '\\'))) => value.push(c),
                    _ => return refuse("inside quotes, escape only a quote or a backslash"),
                },
                Some((_, c)) => value.push(c),
                None => {
                    return refuse(format!(
                        "the quote in {} is never closed",
                        self.text[start..].trim()
                    ));
                }
            }
        };
        if value.contains('\0') {
            return refuse("OSC string must not contain NUL");
        }
        self.at = end;
        Ok(Raw {
            text: &self.text[start..end],
            kind: Kind::Name {
                value: Cow::Owned(value),
                quoted: true,
            },
        })
    }

    /// A run of text with no space, bracket, comma, quote or brace in it: a read, a number, a
    /// call's name, `true` or `false`, or a bare name taken whole.
    fn run(&mut self) -> Read<Raw<'a>> {
        let rest = self.rest();
        if let Some(negated) = negated(rest) {
            return refuse(format!(
                "a minus goes between two values; to negate, write 0 - {negated}"
            ));
        }
        let known = self.at < self.split_end;
        let end = if known {
            self.split_end - self.at
        } else {
            rest.find(ends_run).unwrap_or(rest.len())
        };
        let run = &rest[..end];
        let bracket = rest[end..].trim_start().starts_with('(');
        if bracket && let Some(scope) = Reference::scope_of(run) {
            return self.named_surface(scope);
        }
        if let Some(len) = read_len(run) {
            let kind = match Reference::after_scope(&rest[..len]) {
                Some((scope, key)) => {
                    Kind::Surface(self.surface(scope, None, key, &rest[len..])?)
                }
                None => Kind::Read,
            };
            self.at += len;
            return Ok(Raw {
                text: &rest[..len],
                kind,
            });
        }
        if known || splits(run, bracket, rest[end..].trim_start()) {
            self.split_end = self.at + end;
            if let Some(len) = number_len(run) {
                self.at += len;
                return Ok(Raw {
                    text: &run[..len],
                    kind: number(&run[..len])?,
                });
            }
            let len = ident_len(run);
            if len == run.len() && bracket {
                return self.call(&run[..len]);
            }
        }
        self.at += end;
        Ok(Raw {
            text: run,
            kind: match run {
                "true" => Kind::Bool(true),
                "false" => Kind::Bool(false),
                _ => Kind::Name {
                    value: Cow::Borrowed(run),
                    quoted: false,
                },
            },
        })
    }

    /// A read that names its Surface, `surface("Layer B").opacity`, with the reader at `scope`.
    fn named_surface(&mut self, scope: &'static str) -> Read<Raw<'a>> {
        if Reference::names_variable(scope) {
            return refuse(super::VARIABLE_USAGE);
        }
        let start = self.at;
        self.at += scope.len();
        self.skip_spaces();
        self.at += 1; // the bracket
        let close = closing_bracket(self.text, self.at)
            .ok_or_else(|| ModelError(format!("the bracket after {scope} is never closed")))?;
        let typed = self.text[self.at..close].trim();
        if !typed.starts_with('"') {
            let name = if typed.is_empty() || typed.contains('"') {
                "Layer B"
            } else {
                typed
            };
            return refuse(format!(
                "{scope}(…) takes a Surface's name in quotes: {}.opacity",
                super::opening(scope, Some(name))
            ));
        }
        self.skip_spaces();
        let Kind::Name { value: name, .. } = self.quoted()?.kind else {
            unreachable!("a quoted name reads as a name");
        };
        self.skip_spaces();
        if self.at != close || name.is_empty() {
            return refuse(format!(
                "{scope}(…) takes one Surface's name in quotes: {}.opacity",
                super::opening(scope, Some("Layer B"))
            ));
        }
        self.at = close + 1;
        let opening = super::opening(scope, Some(&name));
        let rest = self.rest();
        let Some(key) = rest.trim_start().strip_prefix('.') else {
            return refuse(format!(
                "{opening} needs a parameter's key: {{{opening}.opacity}}"
            ));
        };
        let len = key_len(key);
        // Quoted text has one spelling, so a different length is a space.
        if close + 1 - start != opening.len() || !rest.starts_with('.') {
            return Err(spaces_in_a_read(&opening, &key[..len]));
        }
        let index = self.surface(scope, Some(&name), &key[..len], &key[len..])?;
        self.at += 1 + len;
        Ok(Raw {
            text: &self.text[start..self.at],
            kind: Kind::Surface(index),
        })
    }

    /// The place among the reads of the one spelled `key` after `scope`, on the Surface it names
    /// (`named`) where it names one, with `after` the text that follows it: refused as a read that
    /// stands alone is, where it names no parameter.
    fn surface(
        &mut self,
        scope: &'static str,
        named: Option<&str>,
        key: &str,
        after: &str,
    ) -> Read<usize> {
        let next = after.trim_start();
        if next.len() < after.len()
            && (key.is_empty() || key.ends_with('.') || next.starts_with('.'))
        {
            let word = next
                .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
                .unwrap_or(next.len());
            return Err(spaces_in_a_read(
                &super::opening(scope, named),
                &format!("{key}{}", &next[..word]),
            ));
        }
        let stray = after.chars().next().filter(|c| matches!(c, '[' | '('));
        let reference = match stray {
            Some(c) => Reference::parse(scope, named, &format!("{key}{c}"))?,
            None => Reference::parse(scope, named, key)?,
        };
        Ok(
            match self.reads.iter().position(|read| *read == reference) {
                Some(index) => index,
                None => {
                    self.reads.push(reference);
                    self.reads.len() - 1
                }
            },
        )
    }

    fn call(&mut self, name: &'a str) -> Read<Raw<'a>> {
        let start = self.at;
        // Every function that draws has a `true` form, made by the prefix (decided 2026-12-21:
        // a rule in place of a list).
        let draws = match name.strip_prefix("true").filter(|base| !base.is_empty()) {
            Some(base) => match (Function::of(base), Maths::of(base)) {
                (Some(function), _) if function.draws() => Some((function, true)),
                (Some(_), _) | (None, Some(_)) => {
                    return refuse(format!("{base} draws nothing, so it has no true form"));
                }
                (None, None) => None,
            },
            None => Function::of(name).map(|function| (function, false)),
        };
        let maths = Maths::of(name);
        if draws.is_none() && maths.is_none() {
            return refuse(format!("no function '{name}': {}", functions()));
        }
        self.at += name.len();
        self.skip_spaces();
        self.at += 1; // the bracket
        let close = closing_bracket(self.text, self.at)
            .ok_or_else(|| ModelError(format!("the bracket after {name} is never closed")))?;
        let mut items = Vec::new();
        let mut named = None;
        if !self.text[self.at..close].trim().is_empty() {
            loop {
                items.push(self.item(close)?);
                self.skip_spaces();
                match self.peek() {
                    Some(',') => self.at += 1,
                    Some(';') => {
                        let before = items.last().and_then(Option::as_ref).map(|raw| raw.text);
                        named = Some(self.draw_name(name, close, before)?);
                        break;
                    }
                    _ if self.at == close => break,
                    _ => {
                        let item = items.last().and_then(Option::as_ref);
                        let text =
                            self.item_text(item.map_or(self.at, |i| self.start_of(i)), close);
                        return refuse(match item.map(|i| &i.kind) {
                            Some(Kind::Name { quoted: true, .. }) => {
                                format!("put a comma after a quoted value: {text}")
                            }
                            Some(Kind::Range(..)) => {
                                format!("{text}: a range takes whole numbers, as in 0..48")
                            }
                            _ => format!("quote a name with a space: \"{text}\""),
                        });
                    }
                }
            }
        }
        self.at = close + 1;
        Ok(Raw {
            text: self.span(start),
            kind: match (draws, maths) {
                (Some((function, fresh)), _) => {
                    if function == Function::Step && named.is_some() {
                        return refuse(format!("{name} draws nothing, so it takes no draw name"));
                    }
                    Kind::Call {
                        name,
                        function,
                        fresh,
                        items,
                        named,
                    }
                }
                (None, Some(_)) if named.is_some() => {
                    return refuse(format!("{name} draws nothing, so it takes no draw name"));
                }
                (None, Some(maths)) => Kind::Apply { name, maths, items },
                (None, None) => unreachable!("an unknown function is refused above"),
            },
        })
    }

    /// The draw name after a call's last item, with the reader at its `;`: one word of letters,
    /// digits and `_`, and nothing after it before the call's closing bracket at `close`.
    /// `before` is the item the `;` follows, offered back quoted where more items come after the
    /// name, since then the `;` most likely belongs to a name (`pick(a;b, c)`).
    fn draw_name(&mut self, call: &str, close: usize, before: Option<&str>) -> Read<&'a str> {
        self.at += 1; // the `;`
        self.skip_spaces();
        let rest = &self.text[self.at..close];
        let len = ident_len(rest);
        let word = &rest[..len];
        self.at += len;
        self.skip_spaces();
        if word.is_empty() || self.at != close {
            let typed = rest.trim();
            let example = match call {
                "rand" | "truerand" => format!("{call}(0, 1.0; box)"),
                "chance" | "truechance" => format!("{call}(25; box)"),
                _ => format!("{call}(0..48; box)"),
            };
            return refuse(if typed.is_empty() {
                format!("a draw name follows the ;, as in {example}")
            } else if let Some(before) = before
                && self.peek() == Some(',')
            {
                format!(
                    "a ; ends the items, before a draw name; quote a name that holds one: \
                     \"{before};{word}\""
                )
            } else {
                format!(
                    "{typed} isn't a draw name: one word of letters, digits and _, as in {example}"
                )
            });
        }
        Ok(word)
    }

    fn start_of(&self, raw: &Raw<'a>) -> usize {
        raw.text.as_ptr() as usize - self.text.as_ptr() as usize
    }

    /// An item's text as typed, from `start` to the next comma outside quotes and brackets, or
    /// the call's closing bracket at `close`.
    fn item_text(&self, start: usize, close: usize) -> &'a str {
        let mut depth = 0usize;
        let mut end = close;
        for (index, c) in super::super::message::unquoted(&self.text[start..close]) {
            match c {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ',' | ';' if depth == 0 => {
                    end = start + index;
                    break;
                }
                _ => {}
            }
        }
        self.text[start..end].trim()
    }

    /// One item of a call that closes at `close`: a range or an expression; None where it is
    /// left empty.
    fn item(&mut self, close: usize) -> Read<Option<Raw<'a>>> {
        self.skip_spaces();
        let start = self.at;
        if self.at == close || matches!(self.peek(), Some(',' | ';')) {
            return Ok(None);
        }
        let first = self.sum()?;
        self.skip_spaces();
        let text = self.item_text(start, close);
        let range_error =
            || ModelError(format!("{text}: a range takes whole numbers, as in 0..48"));
        if let Kind::Name {
            quoted: false,
            value,
        } = &first.kind
            && value.contains("..")
        {
            return Err(range_error());
        }
        if !self.rest().starts_with("..") {
            return Ok(Some(first));
        }
        let Kind::Int(low) = first.kind else {
            return Err(range_error());
        };
        self.at += 2;
        self.skip_spaces();
        let rest = self.rest();
        let len = number_len(rest).unwrap_or(0);
        let high = match number(&rest[..len]) {
            Ok(Kind::Int(high)) if len > 0 => high,
            Err(error) if len > 0 && !rest[..len].contains(['.', 'e', 'E']) => {
                return Err(error);
            }
            _ => return Err(range_error()),
        };
        let high_text = &rest[..len];
        self.at += len;
        self.skip_spaces();
        if self.at != close && !matches!(self.peek(), Some(',' | ';')) {
            return Err(range_error());
        }
        Ok(Some(Raw {
            text: self.span(start),
            kind: Kind::Range(low, high, first.text, high_text),
        }))
    }

    // -----------------------------------------------------------------------------------------
    // Checking what was read.

    fn check(&self, raw: &Raw<'a>, ctx: Ctx) -> Read<(Node, Type)> {
        Ok(match &raw.kind {
            Kind::Int(value) => (Node::Int(*value), Type::Int),
            Kind::Float(value) => (Node::Float(*value), Type::Float),
            Kind::Bool(value) => (Node::Bool(*value), Type::Bool),
            Kind::Name { value, .. } => (Node::Name(value.clone().into_owned()), Type::String),
            Kind::Range(..) => return refuse(format!("a range sits in a set: pick({})", raw.text)),
            Kind::Read => match self.read(raw.text) {
                Some(node) => {
                    let ty = node.ty();
                    (node, ty)
                }
                None => return refuse(read_here(raw.text, ctx, true, self.row.is_some())),
            },
            Kind::Surface(index) => {
                let (ty, whole) = match (self.types)(&self.reads[*index]) {
                    Some(read) => self.read_as(read, ctx, raw.text)?,
                    None => (Type::Open, None),
                };
                let index = *index;
                (Node::Read { index, ty, whole }, ty)
            }
            Kind::Group(inner) => self.check(inner, ctx)?,
            Kind::Binary(op, left, right) => {
                let (left_node, left_ty) = self.check(left, Ctx::Arithmetic)?;
                let (right_node, right_ty) = self.check(right, Ctx::Arithmetic)?;
                let Some(ty) = binary_type(*op, left_ty, right_ty) else {
                    let side = if left_ty.is_text() { left } else { right };
                    return refuse(format!("text can't take part in arithmetic: {}", side.text));
                };
                // A Float may be made whole (`round(1 / x)`), so `/` counts here as `%` does.
                if self.place == Place::Address
                    && matches!(op, Op::Rem | Op::Div)
                    && !self.waits(&right_node)
                    && right_node.span().holds_zero()
                {
                    return refuse(format!(
                        "an address needs a value at every send, and {} can be 0: {} 0 has none",
                        right.text,
                        op.symbol()
                    ));
                }
                let node = Node::Binary(Box::new(Binary {
                    op: *op,
                    left: left_node,
                    right: right_node,
                    ty,
                }));
                (node, ty)
            }
            Kind::Call { .. } => self.check_call(raw, ctx)?,
            Kind::Apply { name, maths, items } => {
                self.check_apply(raw.text, name, *maths, items)?
            }
        })
    }

    /// The type a read of `read` has where the expression sits, and the numbers it can give where
    /// its path variable bounds them.
    fn read_as(&self, read: ReadType, ctx: Ctx, text: &str) -> Read<(Type, Option<(i32, i32)>)> {
        let address = self.place == Place::Address;
        let whole = match read {
            // Its parts can't be shown to suit an address, as a written name's are, or a path
            // variable's, which are checked when its values are typed.
            ReadType::Argument(FieldType::String) if address && ctx == Ctx::Out => {
                return refuse(format!(
                    "an address can't take text read from the Surface: {text}"
                ));
            }
            ReadType::Mixed if !address => return refuse(super::mixed_refusal(text)),
            // An argument stops at the largest Int; an address that did would name another place.
            ReadType::Whole(_, high) if address && i32::try_from(high).is_err() => {
                return refuse(format!(
                    "an address can't take {text}: its values reach {high}, past the largest Int"
                ));
            }
            ReadType::Whole(low, high) => {
                let int = |number: u32| i32::try_from(number).unwrap_or(i32::MAX);
                Some((int(low), int(high)))
            }
            ReadType::Argument(_) | ReadType::Names | ReadType::Mixed => None,
        };
        Ok((Type::of(read.field_type()), whole))
    }

    /// A function of [`Maths`]: its arguments are numbers, checked as arithmetic is, and its type
    /// follows from theirs.
    fn check_apply(
        &self,
        text: &str,
        name: &str,
        maths: Maths,
        items: &[Option<Raw<'a>>],
    ) -> Read<(Node, Type)> {
        let usage = maths.usage(name);
        let Some(items) = items.iter().map(Option::as_ref).collect::<Option<Vec<_>>>() else {
            return refuse(usage);
        };
        if !maths.takes(items.len()) {
            return refuse(usage);
        }
        let mut args = Vec::with_capacity(items.len());
        let mut types = Vec::with_capacity(items.len());
        for raw in &items {
            let (node, ty) = self.check(raw, Ctx::Arithmetic)?;
            if ty.is_text() {
                return refuse(format!("{name} takes numbers, and {} is text", raw.text));
            }
            args.push(node);
            types.push(Some(ty));
        }
        if maths == Maths::Scale
            && let (from, to) = (args[1].span().floats(), args[2].span().floats())
            && from.0 == from.1
            && from == to
        {
            return refuse(format!(
                "{text} has no value: it scales from {} to {}, a range with no width",
                items[1].text, items[2].text
            ));
        }
        // Never worked out when typed, so a count that can only be below 0 is caught here.
        if maths.reads_tempo() && args[0].span().floats().1 < 0.0 {
            return refuse(format!("{text} has no value: a length can't be below 0"));
        }
        let ty = maths.ty(number_type(types).unwrap_or(Type::Int));
        Ok((Node::Apply(Box::new(Apply { maths, args, ty })), ty))
    }

    /// A call that draws, `raw` being its [`Kind::Call`].
    fn check_call(&self, raw: &Raw<'a>, ctx: Ctx) -> Read<(Node, Type)> {
        let Kind::Call {
            name,
            function,
            fresh,
            items,
            named,
        } = &raw.kind
        else {
            unreachable!("checked as a call")
        };
        let (text, function, fresh, named) = (raw.text, *function, *fresh, *named);
        let usage = match function {
            Function::Rand => format!("{name} takes two numbers: {name}(0.2, 0.8)"),
            Function::Chance => format!("{name} takes one number, a percentage: {name}(25)"),
            _ => format!("{name} takes a set: {name}(0..48)"),
        };
        let Some(items) = items.iter().map(Option::as_ref).collect::<Option<Vec<_>>>() else {
            return refuse(usage);
        };
        if items.is_empty() {
            return refuse(usage);
        }
        let out = ctx == Ctx::Out && self.place == Place::Address;
        let (body, ty) = match function {
            Function::Rand => self.rand_body(name, &items, out, &usage)?,
            Function::Chance => self.chance_body(&items, &usage)?,
            _ => self.set_body(text, name, function, &items, ctx)?,
        };
        let ty = match (out, ty) {
            (true, _) => Type::Text,
            (false, ty) => ty,
        };
        Ok((
            Node::Call(Box::new(Call {
                function,
                fresh,
                // A draw name keys the call in place of its spelling (decided 2026-12-16), and in a script
                // in place of its row too: an unnamed draw belongs to its row (decided 2027-01-02).
                key: match (named, self.row) {
                    (Some(name), _) => name_key(name),
                    (None, Some(row)) => row.draw_key(call_key(raw)),
                    (None, None) => call_key(raw),
                },
                body,
                ty,
            })),
            ty,
        ))
    }

    fn set_body(
        &self,
        text: &str,
        name: &str,
        function: Function,
        items: &[&Raw<'a>],
        ctx: Ctx,
    ) -> Read<(Body, Type)> {
        let out = ctx == Ctx::Out && self.place == Place::Address;
        let mut parsed = Vec::with_capacity(items.len());
        let mut texts = Vec::with_capacity(items.len());
        for raw in items {
            let raw = raw.inner();
            let shown = raw.text;
            let address = |message: String| ModelError(message);
            let item = match &raw.kind {
                Kind::Range(first, last, first_text, last_text) => {
                    if out && (*first).min(*last) < 0 {
                        // The end that is negative: the first typed when both are.
                        let shown = if *first >= 0 { last_text } else { first_text };
                        return Err(address(format!("an address can't take {shown}")));
                    }
                    Item::Whole(*first, *last)
                }
                Kind::Int(value) => {
                    if out && *value < 0 {
                        return Err(address(format!("an address can't take {shown}")));
                    }
                    Item::Whole(*value, *value)
                }
                Kind::Float(value) => {
                    if out {
                        return Err(address(format!("an address can't take {shown}")));
                    }
                    Item::Float(*value)
                }
                Kind::Bool(value) if out => Item::Name(value.to_string()),
                Kind::Bool(value) => Item::Bool(*value),
                Kind::Name { value, .. } => {
                    if out {
                        address_name(value).map_err(|e| {
                            ModelError(format!("an address can't take {shown}: {e}"))
                        })?;
                    }
                    Item::Name(value.clone().into_owned())
                }
                Kind::Read => match self.read(shown) {
                    Some(node) => {
                        if out {
                            self.item_reach(&node, node.ty(), shown)?;
                        }
                        Item::Expr(node)
                    }
                    None => {
                        return refuse(read_here(shown, Ctx::Out, false, self.row.is_some()));
                    }
                },
                Kind::Group(_) => unreachable!("an item is taken without its brackets"),
                Kind::Call { .. } | Kind::Apply { .. } | Kind::Binary(..) | Kind::Surface(_) => {
                    let (node, ty) = self.check(raw, ctx)?;
                    if node.has_call() {
                        reaches_a_value(&node, shown)?;
                        if out {
                            self.item_reach(&node, ty, shown)?;
                        }
                        Item::Expr(node)
                    } else {
                        // Numbers alone are one value, worked out here.
                        match constant(&node, shown)? {
                            Node::Int(value) if out && value < 0 => {
                                return Err(address(format!("an address can't take {shown}")));
                            }
                            Node::Int(value) => Item::Whole(value, value),
                            Node::Float(_) if out => {
                                return Err(address(format!("an address can't take {shown}")));
                            }
                            Node::Float(value) => Item::Float(value),
                            node => Item::Expr(node),
                        }
                    }
                }
            };
            parsed.push(item);
            texts.push(shown);
        }
        let ty = if out {
            Type::Text
        } else {
            let Some(ty) = set_type(parsed.iter().map(|item| Some(item.ty()))) else {
                let place = match (ctx, self.place) {
                    (Ctx::Arithmetic, _) | (_, Place::Address) => "in arithmetic",
                    (Ctx::Out, Place::Argument) => "in an argument",
                };
                return refuse(format!("{name} from one type of value {place}"));
            };
            ty
        };
        if function != Function::Step
            && let Some(twice) = repeated(&parsed, &texts)
        {
            return refuse(format!("{text}: {twice} is there twice"));
        }
        let count = parsed.iter().map(Item::count).sum();
        if function == Function::Shuffle && count > SHUFFLE_MAX {
            return refuse(format!("{name} takes up to {SHUFFLE_MAX} values; use pick"));
        }
        Ok((
            Body::Set {
                items: parsed,
                count,
            },
            ty,
        ))
    }
}

/// A read that is one (decided 2026-12-21): `hit.n`, the count, and the time reads. Any other is
/// refused by [`read_here`].
pub(super) fn hit_read(text: &str) -> Option<Node> {
    if text == "hit.n" {
        return Some(Node::HitCount);
    }
    TimeRead::ALL
        .into_iter()
        .find(|read| read.text() == text)
        .map(Node::Time)
}

/// The reads a scope word has, as a refusal lists them.
fn reads_of(scope: &str) -> Option<&'static str> {
    match scope {
        "hit" => Some("hit has one, hit.n"),
        "clip" => Some("clip has two, clip.phase and clip.beat"),
        "set" => Some("set has two, set.beat and set.tempo"),
        _ => None,
    }
}

/// What a read that isn't one is told: the reads its scope has, or that the scope is kept for reads
/// to come.
/// `whole` where the read is all its braces hold, outside arithmetic. The hint offers only a
/// spelling that works there: in a set a quoted name, alone the text without braces, and in
/// arithmetic none, since text takes no part in it.
/// In a script's row (`in_row`) `hit` has the row's reads too, and a slip in one is told without a
/// way to send it as text, which nobody types there.
fn read_here(text: &str, ctx: Ctx, whole: bool, in_row: bool) -> String {
    let scope = &text[..text.find('.').unwrap_or(text.len())];
    let of_row = RowRead::ALL.map(RowRead::text);
    if let Some((read, rest)) = std::iter::once("hit.n")
        .chain(TimeRead::ALL.map(TimeRead::text))
        .chain(of_row.into_iter().filter(|_| in_row))
        .find_map(|read| Some((read, text.strip_prefix(read)?.strip_prefix('-')?)))
        .filter(|(_, rest)| !rest.is_empty())
    {
        format!("{text} isn't a read; to subtract, write {read} - {rest}")
    } else if in_row && scope == "hit" {
        format!("{text} isn't a read; {}", row::ROW_READS)
    } else {
        let kept = match reads_of(scope) {
            Some(reads) => format!("{text} isn't a read; {reads}"),
            None => format!("{scope}. is kept for reads qtable doesn't have yet"),
        };
        match (ctx, whole) {
            (Ctx::Arithmetic, _) => kept,
            (Ctx::Out, true) => format!("{kept}; to send it as text, type {text} without braces"),
            (Ctx::Out, false) => format!("{kept}; quote a name to send it as text: \"{text}\""),
        }
    }
}

/// A name an address set may send: a valid address part with at least one character and no
/// whitespace of any kind. A quoted name can hold what a bare one can't, so `""` (which would reach
/// `//x`) and a tab are refused here.
pub(super) fn address_name(value: &str) -> ModelResult {
    if value.is_empty() {
        return Err(ModelError(
            "an address part needs at least one character".to_owned(),
        ));
    }
    if value.chars().any(char::is_whitespace) {
        return Err(ModelError("path part cannot contain whitespace".to_owned()));
    }
    validate_address_part(value)
}

/// Refused where every value a node can reach is past the largest Float a send carries
/// (`{rand(1e38, 3e38) * 10}`): it could never send anything.
fn reaches_a_value(node: &Node, text: &str) -> Read<()> {
    match node.span() {
        // An infinite end is no number at all ({log(0)}): that is "no value", said elsewhere.
        Span::Float(low, high)
            if (low.is_finite() && low > f64::from(f32::MAX))
                || (high.is_finite() && high < f64::from(f32::MIN)) =>
        {
            refuse(format!(
                "{text} has no value: it lies past the largest Float"
            ))
        }
        _ => Ok(()),
    }
}

/// A node that holds no call, worked out once: refused where it has no value.
fn constant(node: &Node, text: &str) -> Read<Node> {
    let draw = Draw::default();
    Ok(match node.eval(&Reading::drawing(&draw)) {
        Some(Value::Int(value)) => Node::Int(value),
        Some(Value::Float(value)) if (value as f32).is_finite() => Node::Float(value as f32),
        Some(Value::Bool(value)) => Node::Bool(value),
        Some(Value::Name(name)) => Node::Name(name.to_owned()),
        Some(Value::Float(_)) | None => return refuse(format!("{text} has no value")),
    })
}

impl Reader<'_> {
    /// Whether arithmetic in an address can only give a whole number of 0 or more (decided
    /// 2026-12-21: what an address takes is shown safe when typed, so no send builds a bad one).
    /// Where it can't, the refusal offers a spelling that can, when there is one: `round` for a
    /// Float, `max(0, …)` for a number that can go below 0. What reads the Surface waits for its
    /// track.
    fn address_reach(&self, node: &Node, ty: Type, text: &str) -> Read<()> {
        if self.waits(node) {
            return Ok(());
        }
        let (refusal, fix) = match (ty, node.span()) {
            (Type::Bool, _) => (
                format!("an address takes a whole number, and {text} is a Bool"),
                format!("max(0, {text})"),
            ),
            (Type::Float, span) => (
                format!("an address takes a whole number, and {text} gives a Float"),
                if span.floats().0 >= -0.5 {
                    format!("round({text})")
                } else {
                    format!("max(0, round({text}))")
                },
            ),
            (_, Span::Int(low, _)) if low <= i64::from(i32::MIN) => (
                format!("an address takes a number of 0 or more, and {text} can go below"),
                format!("max(0, {text})"),
            ),
            (_, Span::Int(low, _)) if low < 0 => (
                format!("an address can't take {low}, which {text} can reach"),
                format!("max(0, {text})"),
            ),
            _ => return Ok(()),
        };
        let fixed = Reader {
            lenient: self.lenient,
            row: self.row,
            ..Reader::typed(&fix, Place::Address, self.types)
        };
        if fixed.expression().is_ok() {
            refuse(format!("{refusal}; write {fix}"))
        } else {
            refuse(refusal)
        }
    }

    /// [`Reader::address_reach`] for one item of a set that goes straight into an address.
    fn item_reach(&self, node: &Node, ty: Type, text: &str) -> Read<()> {
        match ty {
            Type::Text | Type::String => Ok(()),
            _ => self.address_reach(node, ty, text),
        }
    }
}

/// Braces that hold a set (a range or a list, as Fill spells one) without a function: offered
/// back inside `pick`, so `{0..49}` hints `{pick(0..49)}`; anything else gets the example.
pub(super) fn bare(inner: &str) -> String {
    let set =
        (inner.contains("..") || inner.contains(',')) && !inner.contains(['(', ')', '{', '}']);
    let example = if set { inner } else { "0..48" };
    format!("braces in a message hold an expression: {{pick({example})}}")
}

/// What a minus stands before where a value is expected and it can't be a number's sign: a call
/// (`-pick(0..3)`), a bracket (`- (1 + 2)`) or a Surface value (`-surface.pan`). Numbers carry
/// their sign and `-a` is a name.
fn negated(rest: &str) -> Option<&str> {
    let after = rest.strip_prefix('-')?.trim_start();
    if Reference::after_scope(after).is_some() {
        return read_len(after).map(|len| &after[..len]);
    }
    let name = ident_len(after);
    let open = after[name..].trim_start();
    if !open.starts_with('(') {
        return None;
    }
    let from = after.len() - open.len() + 1;
    let mut end = closing_bracket(after, from)? + 1;
    if Reference::scope_of(&after[..name]).is_some() {
        // `-surface("Layer B").pan`: the read goes on past its bracket.
        end += key_len(&after[end..]);
    }
    Some(after[..end].trim())
}

/// Whether a run of text splits at its operators (`1/4`, `2*pick`, `0..48`): every piece beside an
/// operator is a number, a read or, last and before a bracket, a function's name. A run that ends
/// on an operator splits only where a value follows it (`2* 3`), so `50%` before a comma stays a
/// name.
fn splits(run: &str, bracket: bool, after: &str) -> bool {
    let mut at = 0;
    let mut value_next = true;
    while at < run.len() {
        let rest = &run[at..];
        if value_next {
            if let Some(len) = read_len(rest).or_else(|| number_len(rest)) {
                at += len;
            } else if bracket && ident_len(rest) == rest.len() && !rest.is_empty() {
                at = run.len();
            } else {
                return false;
            }
            value_next = false;
        } else if rest.starts_with("..") {
            at += 2;
            value_next = true;
        } else if Op::of(rest.as_bytes()[0]).is_some() {
            at += 1;
            value_next = true;
        } else {
            return false;
        }
    }
    !value_next || !(after.is_empty() || after.starts_with([',', ')']))
}

/// The text of each read of the Surface in `raw`, in the order typed.
fn surface_reads<'a>(raw: &Raw<'a>, found: &mut Vec<&'a str>) {
    match &raw.kind {
        Kind::Surface(_) => found.push(raw.text),
        Kind::Call { items, .. } | Kind::Apply { items, .. } => {
            items
                .iter()
                .flatten()
                .for_each(|item| surface_reads(item, found));
        }
        Kind::Group(inner) => surface_reads(inner, found),
        Kind::Binary(_, left, right) => {
            surface_reads(left, found);
            surface_reads(right, found);
        }
        Kind::Int(_)
        | Kind::Float(_)
        | Kind::Bool(_)
        | Kind::Name { .. }
        | Kind::Range(..)
        | Kind::Read => {}
    }
}

/// The key a call's own spelling gives: its text, or, where it reads the Surface, its parts as read
/// ([`reading_key`]), since there a space can decide the meaning.
fn call_key(raw: &Raw) -> u64 {
    let mut found = Vec::new();
    surface_reads(raw, &mut found);
    if found.is_empty() {
        return expression_key(raw.text);
    }
    let start = raw.text.as_ptr() as usize;
    let at = |read: &str| read.as_ptr() as usize - start;
    reading_key(
        raw.text,
        found.iter().map(|read| at(read)..at(read) + read.len()),
    )
}

/// The key a draw name gives: the same for every call that carries it, whatever its spelling, and
/// apart from every call's own spelling, which never starts with `;`.
fn name_key(name: &str) -> u64 {
    expression_key(&format!(";{name}"))
}

/// The draw name of an expression that is one call (`pick(0..48; box)`), as typed.
pub(super) fn draw_name(inner: &str) -> Option<&str> {
    let inner = inner.trim();
    let close = inner.strip_suffix(')')?;
    let mut depth = 0usize;
    let mut found = None;
    for (index, c) in super::super::message::unquoted(close) {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ';' if depth == 1 => found = Some(index),
            _ => {}
        }
    }
    Some(close[found? + 1..].trim())
}

/// One of `rand`'s bounds: a number as typed, a number worked out once when typed (`2 * 5`), or
/// an expression worked out at each send (`pick(1..4)`), with its type.
enum Bound {
    Whole(i32),
    Float(f32),
    Worked(Node, Type),
}

impl Bound {
    fn node(self) -> (Node, Type) {
        match self {
            Self::Whole(value) => (Node::Int(value), Type::Int),
            Self::Float(value) => (Node::Float(value), Type::Float),
            Self::Worked(node, ty) => (node, ty),
        }
    }
}

impl<'a> Reader<'a> {
    /// One of `rand`'s bounds: any number (decided 2026-12-21: `rand` takes any two numbers as
    /// its bounds), a Bool counting as 1 or 0; text is refused with `usage`.
    fn rand_bound(&self, raw: &Raw<'a>, usage: &str) -> Read<Bound> {
        match raw.kind {
            Kind::Int(value) => return Ok(Bound::Whole(value)),
            Kind::Float(value) => return Ok(Bound::Float(value)),
            Kind::Range(..) => return refuse(usage),
            _ => {}
        }
        let (node, ty) = self.check(raw, Ctx::Arithmetic)?;
        if matches!(ty, Type::String | Type::Text) {
            return refuse(usage);
        }
        if node.has_call() {
            return Ok(Bound::Worked(node, ty));
        }
        Ok(match constant(&node, raw.text)? {
            Node::Int(value) => Bound::Whole(value),
            Node::Float(value) => Bound::Float(value),
            Node::Bool(value) => Bound::Whole(i32::from(value)),
            _ => return refuse(usage),
        })
    }

    /// `chance`'s one argument, a percentage: any number, a Bool counting as 1 or 0, worked out
    /// once where it draws nothing. A Bool comes of it, written as `true` or `false` in an
    /// address.
    fn chance_body(&self, items: &[&Raw<'a>], usage: &str) -> Read<(Body, Type)> {
        let [raw] = items else {
            return refuse(usage);
        };
        if let Kind::Range(..) = raw.kind {
            return refuse(usage);
        }
        let (node, ty) = self.check(raw, Ctx::Arithmetic)?;
        if matches!(ty, Type::String | Type::Text) {
            return refuse(usage);
        }
        let node = if node.has_call() {
            reaches_a_value(&node, raw.text)?;
            node
        } else {
            constant(&node, raw.text)?
        };
        Ok((Body::Chance(Box::new(node)), Type::Bool))
    }

    /// `rand`'s two bounds, in either order.
    fn rand_body(
        &self,
        name: &str,
        items: &[&Raw<'a>],
        out: bool,
        usage: &str,
    ) -> Read<(Body, Type)> {
        let [low_raw, high_raw] = items else {
            return refuse(usage);
        };
        let (low_text, high_text) = (low_raw.text, high_raw.text);
        match (
            self.rand_bound(low_raw, usage)?,
            self.rand_bound(high_raw, usage)?,
        ) {
            (Bound::Whole(low), Bound::Whole(high)) => {
                if out {
                    for (value, text) in [(low, low_text), (high, high_text)] {
                        if value < 0 {
                            return refuse(format!("an address can't take {text}"));
                        }
                    }
                }
                // Either order draws from the same values; the body keeps them low to high.
                Ok((Body::WholeRange(low.min(high), low.max(high)), Type::Int))
            }
            (
                low @ (Bound::Whole(_) | Bound::Float(_)),
                high @ (Bound::Whole(_) | Bound::Float(_)),
            ) => {
                if out {
                    let text = if matches!(low, Bound::Float(_)) {
                        low_text
                    } else {
                        high_text
                    };
                    return refuse(format!("an address can't take {text}"));
                }
                let float = |bound: Bound| match bound {
                    Bound::Whole(value) => value as f32,
                    Bound::Float(value) => value,
                    Bound::Worked(..) => unreachable!("matched as a number"),
                };
                let (low, high) = (float(low), float(high));
                // Either order spans the same values: the lower bound up to just under the higher.
                // Equal bounds span no width and hold nothing.
                if low == high {
                    return refuse(format!("{name}({low_text}, {high_text}) holds no values"));
                }
                Ok((Body::FloatRange(low.min(high), low.max(high)), Type::Float))
            }
            (low, high) => {
                // A bound worked out at each send: whole numbers where both bounds are.
                let ((low, low_ty), (high, high_ty)) = (low.node(), high.node());
                if out {
                    for (node, ty, text) in [(&low, low_ty, low_text), (&high, high_ty, high_text)]
                    {
                        if ty == Type::Float && !self.waits(node) {
                            return refuse(format!("an address can't take {text}"));
                        }
                        self.address_reach(node, ty, text)?;
                    }
                }
                let ty = number_type([Some(low_ty), Some(high_ty)]).unwrap_or(Type::Int);
                Ok((Body::Between(Box::new(Between { low, high, ty })), ty))
            }
        }
    }
}

/// A value the set holds twice, as text, if any. A whole number and a Float of the same value
/// are one value: a Float set sends both as the same Float. Items worked out at each send can't
/// be compared when typed and aren't.
fn repeated(items: &[Item], texts: &[&str]) -> Option<String> {
    let mut wholes: Vec<(i32, i32)> = items
        .iter()
        .filter_map(|item| match item {
            Item::Whole(first, last) => Some(((*first).min(*last), (*first).max(*last))),
            _ => None,
        })
        .collect();
    // Ranges compare by their lower end, whichever way they were typed.
    wholes.sort_unstable();
    if let Some(pair) = wholes.windows(2).find(|pair| pair[1].0 <= pair[0].1) {
        return Some(pair[1].0.to_string());
    }
    let mut floats: Vec<(f32, &str)> = items
        .iter()
        .zip(texts)
        .filter_map(|(item, text)| match item {
            Item::Float(value) => Some((*value, *text)),
            _ => None,
        })
        .collect();
    for (value, text) in &floats {
        if value.fract() == 0.0
            && wholes
                .iter()
                .any(|(low, high)| (*low as f32..=*high as f32).contains(value))
        {
            return Some((*text).to_owned());
        }
    }
    floats.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some(pair) = floats.windows(2).find(|pair| pair[0].0 == pair[1].0) {
        return Some(pair[1].1.to_owned());
    }
    let mut bools: Vec<bool> = items
        .iter()
        .filter_map(|item| match item {
            Item::Bool(value) => Some(*value),
            _ => None,
        })
        .collect();
    bools.sort_unstable();
    if let Some(pair) = bools.windows(2).find(|pair| pair[0] == pair[1]) {
        return Some(pair[0].to_string());
    }
    let mut names: Vec<&str> = items
        .iter()
        .filter_map(|item| match item {
            Item::Name(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    names.sort_unstable();
    names
        .windows(2)
        .find(|pair| pair[0] == pair[1])
        .map(|pair| pair[0].to_owned())
}

/// An expression typed under the one-call grammar that formats 25 to 28 stored, with each bare
/// set item the widened grammar would read otherwise (`1/4`, `2024-01-05`, `hit.wav`) quoted, so
/// it sends the text it sent (decided 2026-12-21, with the grammar). None where nothing changes.
pub(super) fn quote_older(inner: &str) -> Option<String> {
    let trimmed = inner.trim_start();
    let name = ident_len(trimmed);
    let after = trimmed[name..].trim_start();
    if name == 0 || !after.starts_with('(') {
        return None;
    }
    let open = inner.len() - after.len() + 1;
    // The one-call grammar closed a call at its first bracket outside quotes.
    let close = open
        + super::super::message::unquoted(&inner[open..])
            .find(|&(_, c)| c == ')')
            .map(|(index, _)| index)?;
    let mut out = String::with_capacity(inner.len() + 8);
    out.push_str(&inner[..open]);
    let mut changed = false;
    let mut start = open;
    let mut cuts: Vec<usize> = super::super::message::unquoted(&inner[open..close])
        .filter(|&(_, c)| c == ',')
        .map(|(index, _)| open + index)
        .collect();
    cuts.push(close);
    for cut in cuts {
        let piece = &inner[start..cut];
        let item = piece.trim();
        let was_name = !item.is_empty()
            && !item.starts_with('"')
            && !item.contains("..")
            && !item
                .contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '{' | '}' | '"'))
            && number_len(item) != Some(item.len())
            && item != "true"
            && item != "false"
            && !super::spelled_as_older_reference(item);
        if was_name && !reads_as_name(item) {
            let lead = &piece[..piece.len() - piece.trim_start().len()];
            let tail = &piece[lead.len() + item.len()..];
            out.push_str(lead);
            out.push('"');
            out.push_str(&item.replace('\\', "\\\\"));
            out.push('"');
            out.push_str(tail);
            changed = true;
        } else {
            out.push_str(piece);
        }
        if cut < close {
            out.push(',');
        }
        start = cut + 1;
    }
    out.push_str(&inner[close..]);
    changed.then_some(out)
}

/// Whether `item`, alone as a set's item, reads as the bare name it spells.
fn reads_as_name(item: &str) -> bool {
    let mut reader = Reader::new(item, Place::Argument);
    match reader.sum() {
        Ok(Raw {
            kind: Kind::Name {
                quoted: false,
                value,
            },
            ..
        }) => value == item && reader.rest().trim().is_empty(),
        _ => false,
    }
}
