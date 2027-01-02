# Expressions

An expression is text in braces inside a message. qtable works it out afresh each time the message is
sent, and sends the result in its place:

| You type | Each send carries |
| --- | --- |
| `/{pick(0..48)}/debug/id` | one of 49 addresses, `/0/debug/id` to `/48/debug/id` |
| `/trig/gain {rand(0.2, 0.8)}` | a Float from 0.2 up to just under 0.8 |
| `/cue/go {step(1..8)}` | 1, then 2, … 8, then 1 again |
| `/preset/load {shuffle(intro, verse, chorus)}` | each name once in a random order, then a new order |
| `/event 0.0 {surface.opacity} 3000` | the value the track's Control Surface holds for `opacity` |
| `/note {60 + pick(0, 3, 7, 10)}` | 60, 63, 67 or 70: arithmetic over a draw |
| `/filter {surface.cutoff * 0.5}` | half of what the Surface holds for `cutoff` |
| `/{pick(0..15) % 8}/on` | box 0 to 7 |

A message with no braces sends the same thing every time, as it always has.

## What a message is made of

| You type | It is |
| --- | --- |
| `/path values` | an address, then its values, a space between each. It goes under the Paths of the track and its output |
| `1` `1.0` `true` `#FF8800` | an Int, a Float, a Bool and a colour. Anything else is a String |
| `"two words"` | a String kept whole: one with a space, or a number that should stay text |
| `abs /path` | an address sent as written, without the Paths of the track and its output |
| `{ }` | an expression, worked out at each hit |
| `+` `-` `*` `/` `%` | [arithmetic](#arithmetic), inside the braces |
| `a, b, 0..8` | a set, for `pick`, `shuffle` and `step`: values by commas, and ranges with both their ends |
| `surface.key = value` | in place of a message: a [setter](#setters). `+=`, `-=` and `*=` step from the value there |

**To look one up as you type,** press ⌘? in the Message field or a Triggers row (Ctrl-? on Linux). The Browser's Reference opens at the word
at the cursor. Return there types the chosen row into the message, and Escape goes back to it with nothing typed. While the
cursor is in a message, the Info View says what the word at it does. [Finding the syntax](scripts.md#finding-the-syntax) says more.

## Where an expression goes

Expressions live in **message text**: a clip's message lane (typed in the Message field, or straight
into an empty slot after `/`), a Triggers row, and a row of a clip's [script](scripts.md). Inside a message an expression sits in one of two
places:

- **In the address**, as a whole part or a piece of one: `/{pick(0..48)}/debug/id`, `/box{pick(1..4)}/in`.
  An address may hold several: `/{pick(a, b)}/{pick(1..4)}/go`.
- **As a whole argument**: `/trig/gain {rand(0.2, 0.8)}`. The braces and everything in them, spaces
  included, make one argument. An argument can't mix an expression with other text: `pre{pick(1..4)}`
  is refused.

Braces mean nothing special in these places:

- **Inside quotes.** `"{pick(a, b)}"` sends that text as a String.
- **A track, group, output or device Path, and a Control Surface's event and parameter paths.** These refuse braces.
- **A Surface hit's values.** A hit on a Surface event sends the plain values set on it. For a value worked out at
  each send, type the message in a [Triggers](triggers.md) row and place hits on that.

Two other features use braces and are not expressions; see [Other braces](#other-braces).

A message takes at most 16 arguments; any number of them may be expressions.

## Several lines

A clip's message lane and a Triggers row may hold a **block** of up to 16 nonblank lines. Each hit,
or each fire of a row, runs all its lines from top to bottom:

```
-- cue and its light
/cue/go {step(1..8)}
/lights/preset {step(1..8)}
abs /log cue {step(1..8)}
```

- A line is a message, a [setter](#setters) or a comment starting with `--`. A setter writes a
  Control Surface value and sends no message of its own. Comments stay as typed, up to 1024
  characters, and send nothing; blank lines are dropped. A block containing only comments sends nothing.
- A line sees what the setters above it wrote, and not what those below it write.
- Each message sends one datagram, in line order, to every routed output. With Bundle on, messages
  due together leave as one bundle. Each message resolves its own address and may start with `abs`.
- Draws and counts belong to the hit: the same call on several lines gives the same value, and a
  `step` advances once per hit or fire, rather than once per line. In the example all three messages
  carry the same cue number.
- A line whose reference names nothing or produces no value is skipped alone; later lines still run.
  Its skip is reported once per launch. A typing refusal names its line, and the whole block is
  accepted or refused as one edit.
- Every message line spends one token of the output's Budget. A hit that arrives too late drops each
  of its messages, counted separately; its setters still run. A 16-line block on every sixteenth sends 16 messages per hit.
- Fill still makes separate Triggers rows in the new-row field. A fill group in a row's block is
  refused: “a fill makes rows; type it in the new-row field”. In a clip's message lane, which has no
  such field, it gets the hint one message gets: “braces in a message hold an expression:
  {pick(1..3)}”.

### Typing a block

A block is typed as a stack of one-line fields, one per line, in the Message field or a selected
Triggers row:

- **Shift-Return** adds an empty line under the one being typed and moves the keyboard there.
  **Return** commits the whole block, as one edit and one undo step.
- **Up** and **Down** move between lines. **Backspace** in an empty line removes it.
- **Pasting several lines** puts them in as lines, at the cursor, to commit with Return like typed ones.
  Blank lines are dropped. A paste that would make more than 16 lines changes nothing, and the
  status bar says so.
- Nothing is sent or stored while you type. A refused block keeps what you typed; the status bar
  names the line ("Message: Line 2: …") and only that line's field is outlined.
- A quoted String closes on its own line: a line that leaves a quote open is refused by its number.
  A String that holds a newline (from a set edited by hand) shows it as `␊` and keeps it while its
  line stays as it was.
- Each message line shows the Paths it inherits, dim, before it; a setter or a comment shows none.
- The Message field's row grows a line for each line of the block, and so does a selected Triggers
  row.

Where a block has one line of room, it reads its first line that isn't a comment and how many others
it holds: a lane's header, a row's lane in the clip and the message line
under the clip editor all read `/cue/go {step(1..8)}  +2`, and a Triggers row that isn't selected reads `+2 lines`. A block of comments alone reads its first.
A row's name, when it has one, still stands for the whole block. A clip with no name goes by that
line of its first message lane. Info View says how many lines a block holds and of what kinds
("3 lines: 2 messages, 1 comment. Each hit runs them top to bottom."), and, pointing at one line's
field, that line ("Line 2 of 3: /cue/go {step(1..8)}"). The Monitor shows one row per message sent,
so a block's hit shows as several rows sent together.

A block stores typed lines, so a Float stays a Float when the set is saved and opened. A lane or row
holding one message keeps its existing stored spelling. See [file-format.md](file-format.md#message-blocks-format-29).

### The list of names

While you type, a list under the line (or over it, near the window's foot) offers what may stand there: the
functions, `surface.`, `var.`, `hit.`, `clip.` and `set.`, then what each of those holds on this track. It
offers only what the message would take at that place, so a word an address can't hold isn't on it.

It opens by itself in the Message field, on each line of a block, in an empty slot typed into after `/`, and
in a Triggers row:

- **In a message,** straight after `{`, after a name's `.`, and at the second letter of a name anywhere else in
  an expression.
- **In a [setter](#setters),** from the first letter of the line, which offers `surface.` and `var.`, and after
  `=`, which offers an Enum's options, or the values of a variable that lists them; a letter there offers the
  names an expression takes beside them. For any other value, `=` offers those names alone.
- **In the Triggers new-row field** a brace may also open a [fill](triggers.md#filling-many-rows-at-once), so
  there the list waits for a name's second letter.

Each row shows what it types, its name on the Surface, its type and its value now. Letters narrow the list, by
the start of a key, of a later part of it (`off` finds `cut-off`) or of the name on the Surface. At most eight
rows show at a time; the foot says how many there are. Info View tells the lit row, with an example.

- **Return** or **Tab** types the lit row. It commits nothing: a function goes in with its bracket open, and
  `surface.` with the list of its keys. Where the lit row is exactly what you typed, Return closes the list and
  commits the message in one press, and Tab closes the list.
- **Up** and **Down** move the light, and stop at the ends. A click on a row types it, and the keyboard stays
  in the field.
- **Escape** closes the list and nothing else, until you type again. Shift-Return closes it and adds a line.
- **Moving the cursor** within the word keeps the list open, and leaving the word closes it.

Where a track holds several Surfaces, their keys stand under each one's name. A key two of them have is typed in
the form that names its own, `surface("Layer B").opacity`; where the two Surfaces share a name as well, its row
is dim and can't be taken until you rename one. A name in quotes and an option that would read as something else
(`"1/4"`) go in quoted.

## Grammar

Spaces separate a message's address and arguments. Inside an expression's braces, spaces are free:
`{pick(0..48)}`, `{ pick( 0..48 ) }` and `{pick (0..48)}` mean the same and draw the same, and so do
`{1+2}` and `{1 + 2}`.

```
message    = [ "abs" ] address { argument }
address    = "/" part { "/" part }
part       = { text | "{" expression "}" }
argument   = "{" expression "}" | quoted | word
word       = "true" | "false" | integer | float | colour | text

expression = sum
sum        = product { ( "+" | "-" ) product }
product    = primary { ( "*" | "/" | "%" ) primary }
primary    = integer | float | "true" | "false" | name | quoted | call
           | reference | count | time | "(" sum ")"
call       = function "(" [ item { "," item } [ ";" drawname ] ] ")"
function   = "pick" | "shuffle" | "step" | "rand" | "chance" | "not"
           | "min" | "max" | "clamp" | "scale"
           | "round" | "floor" | "ceil" | "int" | "float" | "abs"
           | "sin" | "cos" | "tan" | "sqrt" | "pow" | "exp" | "log" | "pi" | "mix" | "sign"
           | "ms" | "sec" | "beats"
           | "truepick" | "trueshuffle" | "truerand" | "truechance"
item       = range | sum
range      = integer ".." integer
reference  = surface "." key [ "." key ] | "path" "." key
surface    = "surface" | "target" | "surface(" quoted ")"
count      = "hit.n"
time       = "clip.phase" | "clip.beat" | "set.beat" | "set.tempo"

integer    = [ "+" | "-" ] digit { digit }
float      = a number with a point or an exponent: 0.5  .5  5.  1e3  -0.25
colour     = "#" and six or eight hex digits: #FF8800  #FF880080
name       = text with no space, comma, semicolon, quote, bracket or brace
quoted     = '"' characters '"'            ; \" and \\ inside
key        = lowercase letters, digits, "_" and "-"
drawname   = letters, digits and "_"
```

**How the text is read.** An operator splits the text wherever a number, a call or a read stands beside
it: `{pick(0..3)+1}`, `{60000/128}` and `{2*pick(0..3)}` are arithmetic. Two things keep what they hold, because a name or a key may itself hold an operator's
character:

- **A bare name is taken whole.** `pick(kick-1, a/b)` picks between two names, and so do
  `pick(4x4, 1-a)` and `pick(50%, 25%)`.
- **A hyphen straight after a key belongs to the key.** `surface.gain-2` names the key `gain-2`.

The rest:

- **A bare word is text**, as it is in a message: `pick(n, s, e, w)` picks a letter. What an expression
  reads is spelled `scope.key`.
- **A set item made only of numbers and operators is arithmetic**: `pick(1/4, 1/8)` picks 0.25 or 0.125.
  Quote it to send the text: `pick("1/4", "1/8")`. A set saved before the grammar was widened has such
  items quoted for it when it opens; see [In the set file](#in-the-set-file).
- **A number in a set is read as a number**, so `pick(007)` sends 7. Write `pick("007")` to keep the zeros.
- **The scope words are kept for reads.** A bare name that starts with `surface`, `target`, `hit`,
  `var`, `path`, `clip`, `set`, `track` or `mixer` and a dot must be quoted to stay text:
  `pick("hit.wav", "clip.mov")`. Today `surface` (and `target`) reads a Surface value, `var` (and
  `path`) a variable, `hit.n` the count of hits, and `clip.phase`, `clip.beat`, `set.beat` and
  `set.tempo` the time; `hit`, `clip` and `set` have no other reads.
- **Precedence:** `*`, `/` and `%` bind tighter than `+` and `-`; equals work left to right; brackets
  group. `{1 + 2 * 3}` is 7 and `{(1 + 2) * 3}` is 9.
- **A number carries its own sign** where a value is expected (`pick(-1, 1)`, `{3 - -4}`); after a value
  a `-` subtracts (`{5 -1}` is 4). There is no minus before anything else: `-a` is a name, and
  `{-pick(0..3)}` is refused; write `{0 - pick(0..3)}`.
- **Calls nest, and a set's items may be expressions:** `{pick(0, pick(1..3) * 10)}`.
- **Size.** Brackets, a group's or a call's, nest 32 deep at most, and an expression holds 256 operators
  at most; past either it is refused.
- **Braces hold an expression.** Braces round one plain value (`{5}`, `{intro}`) are refused: type the
  value itself. One pair holds the whole expression, so `{{surface.cutoff} * 0.5}` is refused too.
- Text in an address part can't hold a space, a quote, or any of `# * , / ? [ ]`.

## Values and types

A message sends five kinds of value. An expression gives one of the first four, or a colour where it only reads one:

| Type | Written | Notes |
| --- | --- | --- |
| Int | `1`, `-4`, `+5` | A whole number from −2 147 483 648 to 2 147 483 647. |
| Float | `1.0`, `.5`, `1e3` | A 32-bit number. Any point or exponent makes a Float. |
| String | `intro`, `"two words"`, `"1"` | A bare word, or quoted to hold a space or to keep a number as text. |
| Bool | `true`, `false` | As a plain argument only; see below. |
| Colour | `#FF8800`, `#FF880080` | OSC's `r`. As a plain argument only. The last two digits of eight are the alpha; with six it is full. |

`#` with any other number of digits, or with a letter past F, is a String (`#F80`, `#cue`). To send a colour's digits as
text, quote them: `"#FF8800"`. Inside an expression a colour is always text: `{pick(#FF8800, #0080FF)}` sends a String,
while `surface.glow = pick(#FF8800, #0080FF)` sets a colour. A message saved by qtable 4.9 or earlier goes on sending the text it sent, and now shows it in quotes.

In an address everything becomes text, so there the only question is whether each value makes a valid
address part.

**Sets.** `pick`, `shuffle` and `step` take a set: values and ranges separated by commas.

- A **range** `a..b` lists the whole numbers from the first typed to the second, both included. `0..48`
  counts up and `48..0` counts down over the same 49 values. `5..5` holds one value. A range takes whole
  numbers only.
- A set mixes ranges and single values freely: `0..7, 12, 20..23`.
- `pick` and `shuffle` refuse a value listed twice (`pick(1, 1)`, `pick(0..3, 5..2)`); a whole number
  and the same Float count as one value. `step` may repeat values.

**The type an argument sends** is fixed by what you type, before anything plays:

| The set holds | Sends |
| --- | --- |
| Whole numbers and ranges | an Int |
| Any Float among the numbers | a Float (the whole numbers go out as Floats too) |
| Names | a String |
| `true` and `false` | a Bool: `pick(true, false)` |
| Numbers and names together | refused: "pick from one type of value in an argument", naming the function typed. Quote the numbers to send them as text: `pick("1", a)`. |

`rand(a, b)` sends an Int when both bounds are whole numbers, and a Float when either has a point.
`chance(percent)` sends a Bool.
A reference has its parameter's own type, looked up on the track when you type the message, and it counts
toward the type of what holds it as a value typed there would: with `opacity` a Float, `pick(0,
surface.opacity)` sends a Float, 0.0 included. Arithmetic types as [Arithmetic](#arithmetic) says, and each
of the [functions of numbers](#functions-of-numbers) as its row says.

**In an address**, numbers and names may mix (`pick(0..7, all)`), `true` and `false` are names, and
every value the expression could give is checked when you press Return:

- a number must be whole and 0 or more, so a Float or a negative is refused;
- a name must make a valid address part; quoted, it may hold what a bare name can't (`pick("1-2", 5)`),
  but never nothing (`""`) and no space, tab or other whitespace;
- `rand` needs whole bounds of 0 or more;
- arithmetic and the functions of numbers must give a whole number qtable can show never goes below 0,
  worked out from the expression: `{pick(0..3) + 1}` reaches 1 to 4, `{(pick(0..40) - 20) % 8}` 0 to 7,
  since `% 8` lands there whatever comes before it, and `{clamp(pick(0..20) - 10, 0, 7)}` 0 to 7. Where it
  can't, the refusal offers a spelling that can: `round(…)` for a Float, `max(0, …)` for a number that may
  go below 0;
- a division or remainder by something that may be 0, or a `scale` from a range that may have no width,
  is refused, so an address always has a value: `{round(1 / pick(0, 1))}` is refused there;
- a Surface value counts as any number of its type, whatever its parameter's own range, since that range may
  be edited later: `/{surface.box}/on` is refused with the fix, `max(0, surface.box)`, and a Float needs
  rounding too: `/{clamp(round(surface.x), 0, 48)}/on`. Text read from a Surface can't sit in an address.

So no send can build an address that OSC forbids.

## Arithmetic

| Operator | Gives | Notes |
| --- | --- | --- |
| `a + b`, `a - b`, `a * b` | an Int from two Ints, else a Float | |
| `a / b` | always a Float | `1 / 4` is 0.25 and `4 / 2` is 2.0. |
| `a % b` | an Int from two Ints, else a Float | The remainder takes the sign of `b`, so `x % 8` always lands in 0 to 7. |

- Operators take numbers. A Bool counts as 1 or 0: `{pick(true, false) * 127}` sends 0 or 127. Text in
  arithmetic is refused when typed: "text can't take part in arithmetic: pick(a, b)".
- An Int result past the ends of the Int range stops at the end: `{2147483647 + 1}` sends 2147483647.
- Arithmetic of numbers alone is worked out once, as you type: `{60000 / 128}` sends 468.75 every time.
- A result with no value (a division or a remainder by 0, a Float too large to send) sends nothing. Typed
  outright (`{1 / 0}`), it is refused; reached by a draw (`{1 / pick(0, 1)}`), that send is skipped and
  the status bar says so once per launch of the clip: "Clip 'Rise' skipped /level: 1 / pick(0, 1) has no
  value". A Triggers row fired by hand says so at each press.

```
/note {60 + pick(0, 3, 7, 10)}        a chord tone
/delay/time {60000 / 128}             one beat at 128 BPM, in milliseconds
/{pick(0..3) + 1}/go                  boxes 1 to 4
/level {rand(0, 1.0) * 100 + 100}     100 up to 200
/filter {surface.cutoff * 0.5}        half of what the Surface holds
```

## Functions

### `pick(set)`

One value of the set, chosen evenly, at each send. Any number of values.

```
/{pick(0..48)}/debug/id            one of 49 boxes
/preset/load {pick(intro, verse)}  a String, intro or verse
/pan {pick(-1, 0, 1)}              an Int
/gain {pick(0.25, 0.5, 1)}         a Float: 0.25, 0.5 or 1.0
/{pick(0..7, all)}/flash           in an address, numbers and names may mix
```

### `shuffle(set)`

Every value of the set once in a random order, then a new order. With three or more values, no value
comes twice in a row, across a reshuffle too. Up to 1024 values. A shuffle counts along its own lane's
hits: the lane's first hit after a launch takes the first place of the first round.

```
/{shuffle(0..48)}/debug/id         each box once per 49 hits
/cue {shuffle(a, b, c, d)}
```

### `step(set)`

The set's values in the order typed, one per hit of its lane, then again from the first. Any number of
values, and a value may appear more than once. It counts as `shuffle` does: from the launch, on through
every loop pass, so a four-value step on a three-hit loop drifts against the loop.

```
/cue/go {step(1..8)}               1 2 3 4 5 6 7 8 1 …
/{step(48..0)}/debug/id            walks down
/x {step(0..3, 2..1)}              ping-pong: 0 1 2 3 2 1 0 1 …
/x {step(0, 4, 8, 12)}             a stride
```

### `rand(a, b)`

A number between two bounds, in either order.

- Both whole: an Int, both ends included. `rand(1, 8)` and `rand(8, 1)` send 1 to 8.
- Either a Float: a Float from the lower bound up to just under the higher. `rand(0.2, 0.8)`,
  `rand(0, 1.0)`.
- Two equal Float bounds typed as plain numbers hold nothing and are refused: `rand(0.5, 0.5)`.

Either bound may be any number, worked out once if it is numbers alone (`rand(0, 2 * 5)` is
`rand(0, 10)`), or at each send (`rand(0, pick(1, 10))`, `rand(0, max(1, pick(0..9)))`). Worked out at each
send, the same rules hold for the values the bounds take: whole numbers both included when both bounds are
whole, else a Float from the lower up to just under the higher. Two Float bounds that come out equal give
that number: `/level {rand(0, surface.depth)}` with `depth` pulled down to 0.0 sends 0.0.

### `chance(percent)`

A Bool: `true` about as often as the percentage says, else `false`, drawn at each send.

```
/strobe {chance(25)}               true on about one hit in four
/vel {chance(25) * 127}            127 about one hit in four, else 0
/{chance(50)}/x                    /true/x or /false/x
```

- **A percentage, as Live's follow-action chances are:** `chance(25)` is a quarter of the time, and
  `chance(0.25)` a quarter of one percent. It may be a Float (`chance(12.5)`).
- **Held between 0 and 100.** `chance(0)` and below is never true, and `chance(100)` and above always.
- **The percentage may be any number,** worked out once if it is numbers alone (`chance(50 / 2)` is
  `chance(25)`), or at each send (`chance(pick(10, 90))`). A percentage with no value at a send skips that
  send, as [Arithmetic](#arithmetic) says, and an address refuses one that could have none.
- **In arithmetic it counts as 1 or 0,** as any Bool does: `{chance(25) * 127}` is an Int that is 0 or 127.
- **It draws as `pick` does,** on its spelling: `chance(50)` twice on one beat is one draw, so
  `{chance(50) + chance(50)}` is 0 or 2. A draw name links two chances: where `chance(25; a)` is true,
  `chance(50; a)` on the same beat is true too.
- It is not a hit's [chance](#a-hits-chance), which decides whether the hit sends at all.

### `truepick(set)`, `trueshuffle(set)`, `truerand(a, b)`, `truechance(percent)`

The same four, drawing differently every session. The plain functions repeat: open the set, launch it
the same way, and the same values play. The `true` functions also mix in a seed qtable takes from the
system each time it starts. Every function that draws has a `true` form, made by the prefix. `step` and
the functions of numbers draw nothing, so they have none: `{truestep(0..3)}` is refused with "step draws
nothing, so it has no true form".

### Functions of numbers

These draw nothing: each works a number out of the numbers it is given, at each send where one of them is
drawn, and once as you type where they are numbers alone (`{round(2.5)}` sends 3 every time). Each takes
numbers, a Bool counting as 1 or 0, and refuses text when typed: "min takes numbers, and a is text".

| Function | Gives | Example |
| --- | --- | --- |
| `min(a, b, …)`, `max(a, b, …)` | the smallest or largest of two numbers or more; an Int if all are, else a Float | `{max(0, pick(-3..3))}` sends 0 to 3 |
| `clamp(x, low, high)` | `x` held between the bounds, in either order; an Int if all three are, else a Float | `{clamp(pick(0..20) - 10, 0, 7)}` |
| `scale(x, a, b, c, d)` | a Float: `x` moved from the range a to b onto c to d, not clamped | `{scale(pick(0..127), 0, 127, 0, 1)}` |
| `round(x)` | an Int: the nearest whole number, a half going away from 0 | `round(2.5)` is 3, `round(-2.5)` is −3 |
| `floor(x)` | an Int: the whole number at or below | `floor(-2.5)` is −3 |
| `ceil(x)` | an Int: the whole number at or above | `ceil(-2.5)` is −2 |
| `int(x)` | an Int: the whole number towards 0 | `int(-2.7)` is −2 |
| `float(x)` | a Float | `{float(pick(1..4))}` sends 1.0 to 4.0 |
| `abs(x)` | the same type, without its sign | `abs(-2.5)` is 2.5 |

- **Not clamped.** `scale` goes on past its ranges' ends (`scale(256, 0, 128, 0, 1)` is 2.0), as Max's
  `scale` and Processing's `map` do; wrap it in `clamp` to hold it. A range may run downwards:
  `scale(0.25, 0, 1, 10, 0)` is 7.5.
- **No value.** `scale` from a range with no width (`a` equal to `b`) has none: typed so, it is refused,
  and where a draw makes it so, that send is skipped and says so, as [Arithmetic](#arithmetic) says.
- **An Int stops at the ends of the Int range:** `round(1e10)` sends 2147483647, and so does `abs` of the
  lowest Int.
- **What they reach.** Each works its range out from its arguments', so an address may hold them:
  `/{round(scale(pick(0..127), 0, 127, 0, 7))}/on` reaches boxes 0 to 7, and Info View says
  "clamp(pick(0..20) - 10, 0, 7): an Int from 0 to 7, worked out at each send".
- **They nest, sit in arithmetic and in sets:** `{max(1, pick(0..3)) * 10}`, `{pick(0, max(5, pick(1..9)))}`.
  A drawing call inside one draws on its own spelling, as everywhere: in `{pick(0..9) - min(pick(0..9), 4)}`
  both picks take the same value.

```
/vel {round(scale(rand(0, 1.0), 0, 1, 40, 127))}   a velocity from 40 to 127
/{clamp(pick(0..20) - 10, 0, 7)}/on                 boxes 0 to 7, 0 most often
/level {clamp(rand(-0.2, 1.2), 0, 1)}               sits at either end now and then
/x {abs(pick(-3..3))}                                0 to 3, 0 least often
```

### Maths

| Function | Gives | Example |
| --- | --- | --- |
| `sin(x)`, `cos(x)`, `tan(x)` | a Float; `x` counts **cycles** | `sin(0.25)` is 1, `cos(0.5)` is −1, `tan(0.125)` is 1 |
| `sqrt(x)` | a Float | `sqrt(16)` is 4.0 |
| `pow(x, y)` | a Float: `x` to the `y` | `pow(2, 3)` is 8.0 |
| `exp(x)` | a Float: e to the `x` | `exp(1)` is 2.7182817 |
| `log(x)`, `log(x, base)` | a Float: the natural log, or to a base | `log(8, 2)` is 3.0, `log(1000, 10)` is 3.0 |
| `pi()` | a Float: 3.1415927 | `{pi() * 2}` |
| `mix(a, b, t)` | a Float: from `a` at `t` = 0 to `b` at `t` = 1, not clamped | `mix(0.2, 0.8, 0.5)` is 0.5 |
| `sign(x)` | an Int: −1, 0 or 1 | `sign(-3)` is −1 |
| `not(x)` | a Bool: `true` where `x` is `false` or 0 | `surface.strobe = not(surface.strobe)` |

- **Cycles, not radians.** One whole number is one full wave: `sin(0)` is 0, `sin(0.25)` is 1, `sin(0.5)`
  is 0, `sin(0.75)` is −1, and each quarter lands exactly. Most tools' `sin` takes radians, so `sin(1)` is
  0 here and 0.84 there; to use a radian value, divide it by `2 * pi()`. One wave each pass of the clip
  is `sin(clip.phase)`, and a wave every 16 beats is `sin(clip.beat / 16)`.
- **No value.** `sqrt` of a negative number, `log` of 0 or less (or to a base of 0 or less, or of 1),
  `tan` at an odd quarter (`tan(0.25)`), and any result that isn't a finite number (`pow(-8, 1 / 3)`,
  `exp(1000)`) have none: typed so, they are refused ("sqrt(-1) has no value"); drawn so, that send is
  skipped and says so, as [Arithmetic](#arithmetic) says.
- **`pi()` takes its brackets.** A bare `pi` is text like any other bare word: `pick(pi, rho)` picks a name.
- **There is no `^`;** write `pow(x, y)`. **`log` is the natural log**, as in most programming languages;
  a spreadsheet's `LOG` is `log(x, 10)` here.
- **In an address.** qtable knows `sin` and `cos` stay between −1 and 1, `sign` too, and `sqrt` never goes
  below 0, so `/{round(3.5 + 3.5 * sin(rand(0, 1.0)))}/on` reaches boxes 0 to 7. The others pass where
  their arguments bound them and give a value at every send (`/{round(exp(rand(0, 1.0)))}/x` reaches 1 to 3);
  where they may have none (`round(log(pick(0..9)))`, `tan` across an odd quarter, `pow` of a number that
  may be 0 or below), the address refuses them, and a `clamp` doesn't help, since it can't give a value to
  a send that has none.
- **The same on every platform.** The maths comes from a portable library rather than the system's, so a
  set sends the same bits on macOS and Linux.
- **Maths, not waves.** There are no wave generators (no `lfo`, `saw` or `square`): `sin` of a
  [time read](#clipphase-clipbeat-setbeat-settempo) gives one sample of a wave at each hit, and holds
  between hits. For a value that glides between hits, draw an envelope.

```
/pos {cos(pick(0..7) / 8)} {sin(pick(0..7) / 8)}    one of eight points round a circle
/{round(3.5 + 3.5 * sin(rand(0, 1.0)))}/on           boxes 0 to 7, the ends most often
/gain {pow(rand(0, 1.0), 2)}                         quiet more often than loud
/level {mix(0.2, 0.8, rand(0, 1.0))}
```

### `ms(beats)`, `sec(beats)`, `beats(ms)`

Musical time turned into clock time, or back, at the tempo of the send:

| Function | Gives | At 120 BPM |
| --- | --- | --- |
| `ms(beats)` | a Float: how long that many beats last, in milliseconds | `ms(0.75)`, a dotted eighth, is 375.0 |
| `sec(beats)` | a Float: the same in seconds | `sec(4)`, a bar of 4/4, is 2.0 |
| `beats(ms)` | a Float: how many beats that many milliseconds last | `beats(250)` is 0.5 |

Beats are the clip editor's, as `clip.beat` and `set.beat` count them: four to a bar of 4/4, so 1 is a quarter
note, 0.25 a sixteenth and `1 / 3` an eighth-note triplet.

```
/delay/time {ms(0.75)}                a dotted eighth, whatever the tempo
/fade {sec(8)}                        two bars of 4/4, in seconds
/delay/time {ms(pick(0.25, 0.5, 1))}  a sixteenth, an eighth or a quarter
/fade/beats {beats(1500)}             a second and a half, in beats
```

- **The tempo is the one [`set.tempo`](#clipphase-clipbeat-setbeat-settempo) reads:** the tempo in force at
  the hit's beat, a scene's change still to come included, or at the press for a Triggers row fired by hand,
  by a note or by a key. `ms(1)` is `60000 / set.tempo`.
- **Worked out at each send,** even of a number alone. A tempo that changes after a message has gone out
  changes nothing in it: a receiver part way through a fade keeps the length it was sent.
- **No value.** A length below 0 has none: typed so, it is refused ("ms(-1) has no value: a length can't be
  below 0"); where a draw or a read makes it so (`ms(clip.beat - 4)` in the first bar), that send is skipped
  and says so, as [Arithmetic](#arithmetic) says.
- **In an address** `ms` and `sec` are refused, `round(ms(1))` and `clamp` round it included: a set's tempo may
  be any number above 0, so no length in beats has a longest time. `round(beats(250))` passes, as
  `round(set.tempo)` does, up to a minute (`beats(60000)`).
- **They take their brackets.** A bare `ms` or `beats` is text: `pick(ms, beats)` picks a name.

## References

A reference reads a value instead of drawing one: a Surface value, the count of hits, or where the hit
falls in time.

### `surface.key`

`{surface.opacity}` sends what the Control Surface on the clip's own track would send for its
parameter keyed `opacity`. A parameter with several arguments needs the argument's key too:
`{surface.pos.y}`.

`target.`, the word release 4.5.0 used when the device was called a Target, stays accepted for good:
`{target.opacity}` reads exactly what `{surface.opacity}` reads. A message keeps the word it was typed
with, and what qtable says about it (Info View, the status bar, a refusal) spells it that way too.
Copy Reference writes `surface.`.

- **Which value:** the one in force at the hit's own beat: a hand's move if one holds the control, else
  the clip's envelope there, else the stored value. A move made a moment before the hit still counts.
- **Which type:** the parameter's own, after its range and conversion, as the Surface sends it. A Float
  sends a Float, a Toggle on an Int sends 0 or 1, an Enum sends the chosen option's value. A colour in one argument
  sends the colour when the read stands alone, `{surface.glow}`; inside a larger expression it is its text, `#FF8800`.
  A Colour's text there has six digits while its alpha is full, and eight otherwise: `#FF880080`.
- **A control over several arguments** (an XY pad, a colour of three or four numbers, a span) is read an argument at a
  time, by the argument's key: `{surface.pos.x} {surface.pos.y}` sends both of a pad's.
- **Which Surface:** the one on the clip's track that has the key, wherever it sits in the chain. A clip
  copied to another track reads that track's Surface.
- **Two Surfaces with the same key:** name the one you mean by the name on its title bar, in quotes:
  `{surface("Layer B").opacity}`. The key alone is refused there. See "Naming a Surface" below.
- **By key, not by name:** renaming or reordering a parameter leaves its key alone, so the reference
  keeps working. Right-click a parameter's control on the Surface and choose **Copy Reference** to get
  the text. Where two Surfaces on the track have the key, it writes the form that names this one.
- **It sits anywhere a number may:** in arithmetic, in a function, in a set, as a bound of `rand` and in an
  address. The whole expression is then worked out as the hit goes out, from the values at the hit's own
  beat. A draw inside it falls as the same call's does elsewhere on the beat, and so does the choice of
  `pick(0, surface.opacity)`: the Surface decides what the second value is, not which one is chosen.
- **A hyphen is part of the key,** so a minus after a read needs its spaces: `surface.gain - 2`.
- **One with no value** (an Enum past its options) stops the send only where the expression needs it:
  `pick(0, surface.mode)` still sends its 0.

```
/fade {surface.opacity} 2000                  the value, alone
/filter {surface.cutoff * 0.5}                half of it
/fade {1 - surface.opacity}                   upside down
/pan {surface.pos.x + surface.pos.y}          two arguments of one parameter
/gain {clamp(surface.gain + rand(-0.1, 0.1), 0, 1)}   beside a draw, held between 0 and 1
/level {pick(0, surface.opacity)}             as one value of a set
/level {rand(0, surface.depth)}               as a bound
/{clamp(round(surface.box), 0, 48)}/on        in an address
```

- **A Triggers row reads its own track's Surface.** The row is checked against the track its device sits
  on when typed, as a clip's message lane is. A row's hit in a clip reads at the hit's beat; a row fired
  by hand, by a note or by a key reads the value in force at the moment of the press, whether a hand's
  move, an envelope on the playing clip, or the stored value. Every output a track routes to gets the
  same value. A row copied into a clip on another track, where that track has no such list, becomes a
  message lane there, and reads that track's Surface.

#### Naming a Surface

`{surface("Layer B").opacity}` reads `opacity` on the Surface named Layer B, on the clip's own track:

```
/mix {surface("Layer A").opacity} {surface("Layer B").opacity}      one from each
/x {surface("Layer B").pos.y}                                       one argument of several
/fade {surface("Layer A").opacity - surface("Layer B").opacity}     the two in one expression
```

The scene Two Surfaces in [examples/surfaces.qtable](../examples/surfaces.qtable) reads and writes two this way.

- **The name is the one on the device's title bar,** matched exactly, capitals and spaces included. Inside its
  quotes write `\"` for a quote and `\\` for a backslash. The rest of the read takes no spaces.
- **It works on any track with a Surface of that name,** whether or not another has the key. A clip copied to
  another track reads the Surface of that name there.
- **Renaming the Surface rewrites the messages that name it,** each message lane and Triggers row on its own
  track, in the same undo step, and the status bar says how many. Each keeps its word, `surface` or `target`;
  quoted text and other tracks stay as they are. A call that draws and holds the read draws differently after a
  rename, since a draw follows its spelling. A rename that would give two lanes of one clip the same message is
  refused.
- **Where the new name can't do,** because another Surface on the track has it or it is empty, the messages stay as
  typed and send nothing until a Surface there has that name again; the status bar says how many, and the lanes are
  flagged (see "Errors").
- **Two Surfaces of one name on a track** can't be told apart: a read that names them is refused, or sends
  nothing if it was there first. Rename one.
- `target("Layer B").opacity` reads the same. A variable is always read as `{var.box}`.

### `var.name`

`{var.box}` reads the variable that the Control Surface on the clip's own track shows as `box`, so a
message goes where the Surface points:

```
/{var.box}/debug/id               goes to the box the Surface points at
/box {var.box}                    sends that value as an argument
/{var.box + 1}/on                 the box after it
/{pick(var.box, 0)}/flash         that box or box 0
/level {var.box / 48}             a Float that follows the box
```

- **`{path.box}` reads the same.** It is the word qtable 4.6 used, and it works everywhere `var.` does. A message
  keeps the word it was typed with, through a rename too, and a draw gives the same values with either.
- **By name, as the Target Path's braces do.** It is the name shown on the VARIABLES cell. Renaming the variable
  rewrites each message lane and Triggers row on the track that reads it, in the same undo step, and the
  status bar says how many. Quoted text and other tracks stay as they are. A call that draws and holds the
  read, such as `rand(0, var.box)`, draws differently after a rename, since a draw follows its spelling. A
  rename that would give two lanes of one clip the same message is refused.
- **Which value:** the control's, in force at the hit's own beat: a hand's move, else the clip's envelope
  there, else the stored value. A value that another hit pins isn't read. A Triggers row fired
  by hand, by a note or by a key reads it at the moment of the press.
- **Which type:** an Int where every one of its values is a whole number (`0..48`, `0..3, 8`), and a String
  where every one is a name. One that mixes them (`0..3, main`) can't be an argument, which has one type, and
  still stands in an address. The number is the one the address shows: over `48..0` the first step reads 48.
- **In an address** it stands alone, since every value a variable takes makes an address part, or in
  arithmetic, which is checked against the variable's values: over `0..48`, `var.box + 1` passes and
  `var.box - 1` is refused with the fix, `max(0, var.box - 1)`.
- **A hyphen is part of the name:** `var.box-1` is a variable named `box-1`, so a minus needs its spaces.
- **Two Surfaces on a track that both have a `box`** leave it reading nothing, and a message that reads it is
  refused: rename one.
- An edit to the variable's values that a message can't work with (numbers become a mix, or 0 comes into reach
  of `var.box - 1`) leaves the message reading nothing, as removing the variable does (see "Errors").

Right-click the VARIABLES cell and choose **Copy Reference** to get the text.

### `hit.n`

An Int: how many hits of this lane have played since the launch, counting from 0. It is the count
`shuffle` and `step` use.

```
/{hit.n % 8}/on                    box 0 to 7, round and round
/level {clamp(hit.n * 0.1, 0, 1)}  rises a tenth per hit, then holds at 1
/count {hit.n + 1}                 1, 2, 3, …
```

- **It runs on through every loop pass and starts again at each launch.** Hits stacked on one beat count
  on, one each, and only this lane's hits count: another lane hitting between them counts its own.
- **A Triggers row fired by hand, by a note or by a key** reads the row's count of fires: 0 at the first
  press after a set opens, then on by one. A row's hits in a clip count apart from its fires, as a step's
  do.
- **It sits anywhere a number may,** in arithmetic, in a set and in an address.
  In an address it reaches 0 and up, so `/{hit.n}/on` and `/{hit.n % 8}/on` pass; `/{hit.n - 1}/on` could
  reach −1 and is refused with the fix, `max(0, hit.n - 1)`.
- **A hyphen after it is part of the read**, as after a Surface key: `hit.n-1` is refused with "to subtract,
  write hit.n - 1". `hit.n+1` and `hit.n%8` need no spaces.
- It counts as high as an Int goes and stays there.
- **A row of a clip's script counts its own hits,** and its messages can also read `hit.note`, `hit.value`, `hit.length` and
  `hit.level`: see [Marks](scripts.md#marks).

### `clip.phase`, `clip.beat`, `set.beat`, `set.tempo`

Four reads of time, each a Float. The first three come from where the hit sits on the timeline, and the
fourth from the tempo there (the scene Time and maths in [examples/surfaces.qtable](../examples/surfaces.qtable) plays one):

| Read | Gives |
| --- | --- |
| `clip.phase` | how far through the clip's loop this hit sits, from 0 up to 1. The same on every pass |
| `clip.beat` | beats since the clip was launched, at this hit. It runs on through every pass: 0, 16, 32 at the starts of a four-bar clip's passes. Half or Double Speed while the clip plays scales it with the clip at that moment, then it counts on |
| `set.beat` | the set's own beat at this hit. Two clips launched at different moments read the same number |
| `set.tempo` | the tempo at this hit's beat, in beats per minute. It is never 0, and it follows a change of tempo by hand or by a scene |

Beats are the clip editor's: four to a bar of 4/4.

```
/pos {cos(clip.phase)} {sin(clip.phase)}       once round a circle on each pass
/level {0.5 + 0.5 * sin(clip.beat / 16)}       up and down once every 16 beats
/level {mix(0.2, 0.8, clip.phase)}             a ramp from 0.2 to 0.8 over the clip
/{round(3.5 + 3.5 * sin(clip.phase))}/on       boxes 0 to 7 and back, along a sine
/delay/time {60000 / set.tempo}                one beat in milliseconds, as ms(1) gives: 500.0 at 120
/lfo/rate {set.tempo / 60}                     beats per second
```

- **The loop is one cycle.** With Loop on, `clip.phase` counts over the loop brace: 0 at its start, 0.5
  half way. A part before the brace, played once from Start, takes its place in the same cycle, so a hit
  half a loop before the brace reads 0.5 and a wave runs on unbroken into the first loop. With Loop off
  it counts from Start to End.
- **Worked out when the hit is planned,** from its place on the timeline, so look-ahead gets the same
  number however often it prepares the hit, on every output. `clip.beat` counts the clip's own time, so
  a clip launched legato into another's place reads on from where it took over.
- **`set.tempo` is the tempo in force at the hit's beat,** a scene's change still to come included: a hit
  after the bar a scene's tempo starts on already reads the new tempo. A tempo changed by hand plans the
  hits to come again, and they carry it.
- **A Triggers row fired by hand, by a note or by a key** falls on no beat. `set.beat` and `set.tempo`
  read the transport at the moment of the press, and always have a value, with the transport stopped too
  (`set.beat` is then where it stopped). `clip.phase` and `clip.beat` read the clip playing on the row's
  track then, at its playhead; with none playing, the row sends nothing and says so: "Row 'Go' skipped
  /pos: sin(clip.phase) reads the clip, and no clip plays on this track".
- **They sit anywhere a number may,** in arithmetic, in a set and in an address once made whole:
  `/{round(clip.beat) % 16}/on` passes. `clip.phase` alone in an address is refused with the fix,
  `round(clip.phase)`.
- **A hyphen after one is part of the read**, as after `hit.n`: `clip.phase-1` is refused with "to
  subtract, write clip.phase - 1".
- `clip` and `set` have these reads and no others: `{clip.length + 1}` is refused with "clip has two,
  clip.phase and clip.beat".

## Setters

A setter **writes** a value on the Control Surface of its track. It is a line of its own, typed where a
message is typed: in a clip's message lane or a Triggers row, alone or in a [block](#several-lines).

```
surface.opacity = 0                    set it
surface.gain += 0.1                    nudge it up; -= nudges it down
surface.gain *= 0.5                    scale it; /= divides
surface.strobe = not(surface.strobe)   flip a Toggle
surface.blend = screen                 choose an Enum's option
surface.blend += 1                     an Enum's next option
surface.pan += rand(-0.1, 0.1)         a random walk
surface.pos.y += 0.1                   one argument of several
surface.glow = #FF8800                 a colour held in one argument
var.box = 12                          point the Surface at box 12
```

A count that shows on the Surface and that a hand can reset: give the Surface a parameter `cue`, and type

```
-- next cue
surface.cue += 1
/cue/go {surface.cue}
```

[examples/surfaces.qtable](../examples/surfaces.qtable) plays this: its scenes Cue and Order count, Setter over an
envelope takes a control from its envelope, and Surface controls sets an Enum, a Toggle and a variable.

- **The left side** is a read, spelled as any read is ([References](#references)): `surface.key`,
  `target.key`, one argument of a parameter, a variable, or, on a track with two Surfaces that have the
  key, `surface("Layer B").key`. It is checked against the track as it is typed, and renaming the variable or the
  Surface renames it here too. `hit.n` and the time reads (`clip.phase`, `clip.beat`, `set.beat`, `set.tempo`) can't be set.
- **The right side** is an expression with no braces round it, or a plain value. A bare word there is text,
  which is how an Enum takes an option. Text that would read as something else keeps its quotes:
  `surface.blend = "1/4"`. Reads on it are taken as the line runs.
- **`+=`, `-=`, `*=` and `/=`** work on the control's own value: what a hand, an envelope or a setter gave
  it, without the offset a modulator adds.
- **It clamps to the control's range**, quietly: `+=` at the top stays at the top. To wrap, write it:
  `surface.step = (surface.step + 1) % 8`.
- **By kind of control.** A number takes a number. A Toggle takes `true` or `false`, or a number (0 is
  off). An Enum takes one of its options' values with `=`, and steps through its options with `+=` and
  `-=`, stopping at the ends; `*=` and `/=` are refused there. A colour in one argument takes `=` and a colour, in quotes or not.
  On a span, a low set above the high stops at the high, and a high set below the low stops at the low. A variable whose values are one range
  (`0..48`) is a number; one with a list of values is a choice, as an Enum is. A control or a variable
  that holds whole numbers rounds each write to one, so `+= 0.4` leaves it where it stands.
- **When.** Each hit that plays runs the line once, at the hit's own beat, however many outputs the track
  has. A row fired by hand runs it at the press. On one beat the lanes run from the top, and each lane's
  lines from the top. So a message sends what the lines above it wrote, in its own lane and in the lanes
  above, and the value from before a setter below it. Every output sends the same values, however late or
  early it is set to send. A hit that its Chance holds back writes nothing, nor does a row whose device is off.
- **Muted, late, early.** On a muted track, or one with no output, the write lands and nothing is sent. A
  setter that qtable reaches late still runs, so a count stays right, where a message that late is dropped. On an
  output set to send early (a negative delay) a message leaves before its beat, so qtable works out ahead what the
  setters up to that beat will write and sends that: a cue count reads the same there as on any output. The control
  itself still moves on the beat, and so does its own message. If a hand moves the control or the clip stops
  between that early send and the beat, the early output has already sent what was to come.
- **It moves the control as a hand would.** The control shows the new value, and its parameter sends its
  own message to its own address, by its Send Mode; a value that hasn't changed sends nothing. On an output that sends
  on time or late, that message goes before all the messages of the hit that wrote it, those above the setter too. One
  that the control's Threshold or the output's Budget holds back goes later, and the hit doesn't wait for it. An envelope on
  that control lets go until Re-Enable Automation or the clip's next launch. Typing a setter in a clip whose own
  envelope drives the control says so in the status bar: "This clip's envelope drives surface.gain; the setter
  overrides it".
- **It is something a clip plays, not an edit.** A write is no undo step and isn't saved: a set
  opens with its stored values. To put a written control back, move it by hand.
- **One line, one write.** `/level {surface.gain += 0.1}` is refused with "a setter needs a line of its own:
  surface.gain += 0.1": braces hold a value, and a write gives none.

A setter that writes nothing says so in the status bar, once per launch of the clip: its left side or a
read on its right names nothing on the track, its right side has no value (`surface.gain /= 0`), or no
option of the control has the value it gives. The lines below it still run.

### In a clip's script

[Scripts](scripts.md) tells how to write rows, and how **Add controls** makes the controls they name.

A row of a clip's script sets a control with the same line, on the row itself or under it:

```
x in 1/4   surface.gain = 0.8
0>1 in 4   surface.glow = hit.value
x in 1
  surface.cue += 1
  /cue/go {surface.cue}
```

The line reads the same and works out the same. What differs is whose the control is. A message's setter takes the
control as a hand would. A script's rows automate it, as an envelope of the clip does:

- **From the clip's launch the script has every control its rows set.** Until a row
  first sets one, it stays where it was; from then on it shows as automated.
- **A hand takes it from the script,** and so does a setter in a message or a Triggers row. The control then stays
  where the hand put it until Re-Enable Automation or the clip's next launch, even where the script hasn't set it yet.
- **The script counts on meanwhile, unheard.** With `surface.cue += 1` at 3, a hand that moves Cue to 50 leaves the
  count going: 4, 5, 6. Re-Enable Automation puts Cue where the count has come to, not at 51.
- **So a hand can't reset a script's count.** In a message, `surface.cue += 1` goes on from wherever a hand left Cue.
  In a script it doesn't: the row sets nothing that is heard until Re-Enable Automation. For a count that a hand resets, write
  the setter in a message lane.
- **An envelope of the same clip goes before the script.** What the rows set there does nothing, and the status bar says
  so once a launch: "Clip 'verse': its envelope drives surface.gain; what its script sets there does nothing". Take the
  envelope away and the next row sets the control; `+=` then goes on from where the envelope left it.
- **An LFO adds to it,** and `+=` leaves the LFO out.
- **Of two clips, the one launched last has the control.** A clip that stops, and a script edited so that it no longer
  sets the control, leave it where it stands.
- **On one beat the clip's hits go first, then the rows from the top.** So a row sends what the rows above it set, and
  the value from before a row below it, on every output.
- A `control` line's default can be read on the right of a set, as in a message. A control that the track lacks, has
  two of, or has of another kind, isn't set.

A setter is refused as a message is: the text stays in its field, the line outlined, and the status bar says why
("Message: Line 2: surface.gain takes a number"). So is a plain value that is none of an Enum's or a
variable's options, with the ones there are: "surface.blend has no option scren: normal, screen, add". Only a hit can
tell for a value that is worked out, such as `pick(normal, scren)`, so that is taken and says so when it runs. So does
a line whose option has been renamed or removed since: it stays as typed, and the set still opens.

**How it reads.** A lane's header shows what it sets in the full ink and the rest dim: `surface.gain`, then
`+= 0.1`. A lane of setters alone has no address, and Info View lists none for it. Info View says what a setter
does, and what its control holds now, after any write:

- "surface.gain += 0.1: adds 0.1 to Gain on Layer at each hit; now 0.60"
- "surface.blend += 1: steps Blend on Layer on by 1 at each hit; now screen"
- "var.box = 12: sets variable box on Layer to 12 at each hit; now 3"
- "surface.gone = 1" on a track without that key: "surface.gone: no such parameter on this track's Surface;
  writes nothing"

Under it stands a line for a right side that draws or reads, as for a message's expression: "rand(-0.1, 0.1): a Float
from -0.1 to 0.1, chosen at each hit".

## When and how a value is worked out

- **At each send.** Every hit, every loop pass and every launch works the expression out again.
- **Ahead of the send, and always the same answer.** qtable prepares a hit shortly before it is due and
  may prepare it more than once. A draw is a pure function of the things below, so preparing it again
  gives the same value, and every output a track routes to gets the same message.
- **What a draw depends on:** the set's seed, the launch (each launch of a clip draws afresh), the beat
  the hit falls on, the expression's spelling, and, for hits stacked on one beat in one lane, the hit's
  place in the stack.
- **The same spelling shares its draw.** Each call draws on its own spelling (spaces aside), wherever it
  sits: the same call in the same clip on the same beat gives the same value on every lane, twice in
  one message, and inside a larger expression. So `/{pick(0..48)}/opacity 0.5` and
  `/{pick(0..48)}/feedback 100` on one beat reach one box, and `{rand(0, 1.0)}` on one lane and
  `{100 + rand(0, 1.0) * 100}` on another move together. Another spelling draws on its own, even over the
  same values: `pick(0..48)`, `pick(48..0)` and `pick(0, 1..48)` are three separate draws. By the same
  rule `{pick(1..3) * pick(1..3)}` squares one draw; `{pick(1..3) * pick(3..1)}` multiplies two.
- **In a clip's script a spelling reaches no further than its row.** Two rows never share a draw without a name, nor does
  a row with a lane, however they are spelled. Each time a row plays its messages and setters, the same spelling in them is one draw, and
  its `chance {…}` shares it, but for a chord, whose notes each draw their own. See [Random values](scripts.md#random-values).
- **A draw name links or separates draws.** A call that draws may end with `; name`, a word of letters,
  digits and `_`: `{pick(0..48; box)}`. The name then keys the draw in place of the spelling, so:
  - calls with one name share one draw, each over its own values: `/{pick(0..3; a)}/colour
    {pick(red, green, blue, white; a)}` pairs box 0 with red and box 3 with white, and `{rand(0, 1.0; a)}`
    beside `{rand(100, 200.0; a)}` rise and fall together;
  - calls spelled alike with different names draw apart: `pick(0..48; x)` and `pick(0..48; y)`.

  A name reaches every lane of the clip and every row of its script, on the same launch and beat; it links nothing
  across clips or beats. With `shuffle` it shares the order, which each lane or row goes through by its own count of hits,
  so two with different rhythms can send different values on one beat. A `true` function draws from the session's seed as well, so `truepick(0..3; a)` shares nothing
  with `pick(0..3; a)`. `step` and the functions of numbers draw nothing, so they take no name: "step draws
  nothing, so it takes no draw name". A `;` is no longer part of a bare name; quote one that holds it:
  `pick("a;b", c)`.
- **A time read is worked out from where the hit sits,** as a draw is, so preparing the hit again gives
  the same number; `set.tempo`, and `ms`, `sec` and `beats` with it, follow the clock's tempo at the hit's
  beat.
- **`shuffle`, `step` and `hit.n` count per lane.** Each counts its own lane's hits since the launch. Two
  lanes with the same `shuffle`, `step` or `hit.n` send the same value on a beat only while they hit on
  all the same beats.
- **Editing leaves other picks alone.** Adding, moving or removing another hit while a clip plays
  changes no other hit's `pick` or `rand`. A hit added to or removed from a lane that shuffles or steps
  shifts that lane's count from there on.
- **A reference is read at the hit's own beat**, as the hit goes out, and the expression that holds it is
  worked out then; a Triggers row fired by hand,
  by a note or by a key reads at the moment of the press.
- **A Triggers row fired by hand, by a note or by a key** falls on no beat, so it draws from the row's
  own count of fires: each fire draws afresh, and a row that shuffles or steps moves one value per fire.
  The count starts again when a set opens. Each row draws on its own when fired, and a row's hits in a
  clip count apart from its fires.

## A hit's chance

Whether a hit sends at all is up to the hit's own **Chance**, which isn't an expression. Chance is a
whole percentage in the strip under the clip's lanes, after the hit's values, as Live 12 gives each
note a chance. Every kind of hit has one: a message lane's, a Surface event's and a Triggers row's.
At 100 %, a new hit's chance, it sends every time. At 0 % it never sends, and at 25 % it sends about
one time in four.

- **The hit draws again each time its turn comes:** on each pass of a looping clip and on each launch.
  A hit that doesn't fire sends none of its lines and asks nothing of its device. The clip plays on.
- **It draws as `pick` does:** from the set's seed, the launch, the beat and the hit's place in a
  stack, with its lane standing in for an expression's spelling. Preparing the hit again gives the
  same answer, and every output a track routes to gets the same hits. Two lanes hitting on one beat
  draw apart, and the same launches after loading draw the same hits. Chance never shares a draw
  with an expression, so a hit at 50 % with `{pick(0, 1)}` in its message says nothing about which
  value it sends.
- **A hit that doesn't fire still takes its turn in its lane's count:** a `step` or `shuffle` on its
  lane moves past the value it would have sent.
- **A Triggers row fired by hand, by a note or by a key always fires.** Chance belongs to a hit in a
  clip.

Type a percentage, with or without its `%`, and press Return, press Tab or click away; the arrow keys
step it. Anything other than a whole number from 0 to 100 stays in the field, outlined, and the status
bar says "Enter a whole percentage from 0 to 100". Each change is one undo step.

## Errors

An expression is checked when you press Return. One that can't work is refused: the text stays in the
field, outlined, and the status bar says why. Nothing is stored and nothing plays until it reads.

| You typed | The status bar says |
| --- | --- |
| `{pik(0..48)}` | no function 'pik': pick, shuffle, step, rand, chance, min, max, clamp, scale, round, floor, ceil, int, float, abs, sin, cos, tan, sqrt, pow, exp, log, pi, mix, sign, not, ms, sec, beats, truepick, trueshuffle, truerand, truechance |
| `{pick()}` | pick takes a set: pick(0..48) |
| `{rand(1)}` | rand takes two numbers: rand(0.2, 0.8) |
| `{chance(a)}` | chance takes one number, a percentage: chance(25) |
| `{truestep(0..3)}` | step draws nothing, so it has no true form |
| `{min(1)}` | min takes two numbers or more: min(0, x) |
| `{clamp(1, 2)}` | clamp takes three numbers: clamp(x, 0, 1) |
| `{scale(x, 0, 1)}` | scale takes five numbers: scale(x, 0, 1, 0, 127) |
| `{round(1, 2)}` | round takes one number: round(x) |
| `{max(a, 1)}` | max takes numbers, and a is text |
| `{scale(pick(0..3), 1, 1, 0, 1)}` | scale(pick(0..3), 1, 1, 0, 1) has no value: it scales from 1 to 1, a range with no width |
| `{pi(1)}` | pi takes nothing: pi() |
| `{step(0..3; a)}` | step draws nothing, so it takes no draw name |
| `{pick(0..3; a b)}` | a b isn't a draw name: one word of letters, digits and _, as in pick(0..48; box) |
| `{pick(a;b, c)}` | a ; ends the items, before a draw name; quote a name that holds one: "a;b" |
| `{pick(0..3) + 1; a}` | a draw name ends the call that draws, inside its brackets: pick(0..48; box) |
| `{ms()}` | ms takes one number, a count of beats: ms(0.75) |
| `{beats()}` | beats takes one number, milliseconds: beats(250) |
| `{ms(-1)}` | ms(-1) has no value: a length can't be below 0 |
| `/{round(ms(1))}/x` | an address needs a value at every send, and round(ms(1)) may have none |
| `{log(1, 2, 3)}` | log takes one number or two: log(x) or log(x, 10) |
| `{sqrt(-1)}` | sqrt(-1) has no value |
| `/{round(log(pick(0..9)))}/x` | an address needs a value at every send, and round(log(pick(0..9))) may have none |
| `{pick(1, 1)}` | pick(1, 1): 1 is there twice |
| `{pick(1, a)}` | pick from one type of value in an argument |
| `{shuffle(1, a)}` | shuffle from one type of value in an argument |
| `{pick(a b)}` | quote a name with a space: "a b" |
| `{pick(0.5..1.5)}` | 0.5..1.5: a range takes whole numbers, as in 0..48 |
| `{shuffle(0..2000)}` | shuffle takes up to 1024 values; use pick |
| `{rand(0.5, 0.5)}` | rand(0.5, 0.5) holds no values |
| `/{pick(-4..4)}/x` | an address can't take -4 |
| `/{pick(0.5, 1)}/x` | an address can't take 0.5 |
| `{0..48}` | braces in a message hold an expression: {pick(0..48)} |
| `{5}`, `{intro}` | a plain value needs no braces: 5 |
| `{{surface.cutoff} * 0.5}` | one pair of braces holds the whole expression: {surface.cutoff * 0.5} |
| `{surface.gain += 0.1}` | a setter needs a line of its own: surface.gain += 0.1 |
| `{pick(0..3) 1}` | nothing may follow pick(…) inside its braces: 1 |
| `{pick(0..3) +}` | pick(0..3) + needs a value after it |
| `{pick(a, b) + 1}` | text can't take part in arithmetic: pick(a, b) |
| `{1 / 0}` | 1 / 0 has no value |
| `{pick(hit.wav, b)}` | hit.wav isn't a read; hit has one, hit.n; quote a name to send it as text: "hit.wav" |
| `{hit.n-1}` | hit.n-1 isn't a read; to subtract, write hit.n - 1 |
| `{clip.length + 1}` | clip.length isn't a read; clip has two, clip.phase and clip.beat |
| `{set.bpm}` | set.bpm isn't a read; set has two, set.beat and set.tempo; to send it as text, type set.bpm without braces |
| `{clip.phase-1}` | clip.phase-1 isn't a read; to subtract, write clip.phase - 1 |
| `{track.n}` | track. is kept for reads qtable doesn't have yet; to send it as text, type track.n without braces |
| `/{clip.phase}/on` | an address takes a whole number, and clip.phase gives a Float; write round(clip.phase) |
| `/{hit.n - 1}/on` | an address can't take -1, which hit.n - 1 can reach; write max(0, hit.n - 1) |
| `{-pick(0..3)}` | a minus goes between two values; to negate, write 0 - pick(0..3) |
| `{pick((0..3))}` | a range takes no brackets: write 0..3 without them |
| `{rand(1e38, 3e38) * 10}` | rand(1e38, 3e38) * 10 has no value: it lies past the largest Float |
| `/{pick("", a)}/x` | an address can't take "": an address part needs at least one character |
| `/{pick(0..3) - 1}/x` | an address can't take -1, which pick(0..3) - 1 can reach; write max(0, pick(0..3) - 1) |
| `/{pick(1..4) / 2}/x` | an address takes a whole number, and pick(1..4) / 2 gives a Float; write round(pick(1..4) / 2) |
| `/{pick(0..7) % pick(0..2)}/x` | an address needs a value at every send, and pick(0..2) can be 0: % 0 has none |
| `/{round(1 / pick(0, 1))}/x` | an address needs a value at every send, and pick(0, 1) can be 0: / 0 has none |
| `/{round(scale(5, 0, pick(0, 10), 0, 7))}/x` | an address needs a value at every send, and round(scale(5, 0, pick(0, 10), 0, 7)) may have none |
| `{pick(0..3)` | the brace before pick is never closed |
| `{pick(0..3)}tail` | put a space after an expression's closing brace |
| `/a}b 1`, `/x {pick(0..3)}}` | a '}' closes no expression; braces in a message hold an expression: {pick(0..48)} |
| `/a{` | the brace at the end is never closed; braces in a message hold an expression: {pick(0..48)} |
| `x{pick(0..3)}` | an expression is a whole argument; quote text that holds a brace: "x{pick(0..3)}" |
| `{surface.opacty}` | no parameter 'opacty' on this track's Surface: opacity, gain, pos |
| `{surface.opacity}`, where Layer A and Layer B both have it | two Surfaces on this track have a parameter 'opacity'; write surface("Layer A").opacity or surface("Layer B").opacity |
| the same, where both are named Layer | two Surfaces on this track have a parameter 'opacity' |
| `{surface("Layer C").opacity}` | no Surface 'Layer C' on this track: Layer A, Layer B |
| `{surface("Layer B").opacty}` | no parameter 'opacty' on Surface 'Layer B': opacity, gain, pos |
| `{surface("Layer").opacity}`, where two Surfaces are named Layer | two Surfaces on this track are named 'Layer'; rename one |
| `{surface(Layer B).opacity}` | surface(…) takes a Surface's name in quotes: surface("Layer B").opacity |
| `{surface("Layer B")}` | surface("Layer B") needs a parameter's key: {surface("Layer B").opacity} |
| `{var("Layer B").box}` | a variable is read by its name: {var.box} |
| `{surface.gain-2}` | no parameter 'gain-2' on this track's Surface: opacity, gain, pos; to subtract, write surface.gain - 2 |
| `{surface.flash}`, an event's key | flash is an event; a read takes a parameter: opacity, gain, pos |
| `{surface.Cut Off}`, a name shown on the face | Cut Off's key is cutoff: {surface.cutoff} |
| `{opacity}`, a key with no scope | did you mean {surface.opacity}? |
| `{Surface.opacity}` | the scope is lowercase: surface.opacity |
| `{surface. opacity}`, `{surface.pos .y}` | a read has no spaces in it: surface.opacity |
| `{surface.pos[1]}` | name an argument by its key: surface.pos.x, surface.pos.y, surface.pos.r |
| `{surface.device_on}` | Device On can't be read in a message |
| `{surface.pos}` | pos has 3 arguments: surface.pos.x, surface.pos.y, surface.pos.r |
| `/{surface.opacity}/x` | an address takes a whole number, and surface.opacity gives a Float; write max(0, round(surface.opacity)) |
| `/{surface.box}/x`, an Int | an address takes a number of 0 or more, and surface.box can go below; write max(0, surface.box) |
| `/{surface.blend}/x`, text | an address can't take text read from the Surface: surface.blend |
| `/{round(8 / surface.box)}/x` | an address needs a value at every send, and surface.box can be 0: / 0 has none |
| `{surface.blend * 2}`, text | text can't take part in arithmetic: surface.blend |
| `{surface.gain, 1}` | braces in a message hold an expression: {pick(surface.gain, 1)} |
| `{var.bx}` | no variable 'bx' on this track's Surface: box, group |
| `{var.box-1}` | no variable 'box-1' on this track's Surface: box, group; to subtract, write var.box - 1 |
| `{var.box}`, where two Surfaces have one | two Surfaces on this track have a variable 'box' |
| `{box}`, `/{box}/x`, a variable with no scope | did you mean {var.box}? |
| `/{var.box - 1}/x` | an address can't take -1, which var.box - 1 can reach; write max(0, var.box - 1) |
| `{var.dest}`, over `0..3, main` | var.dest has numbers and names among its values, so it reads only in an address |
| `{var.box.x}` | a variable is read by its name: {var.box} |
| `{surface.opacity}` in a Triggers row on a track with no Surface | this track has no Surface |

A key listed in a refusal appears once, even where two Surfaces on the track both have it. A reference
refuses with the scope word it was typed with (`target.` or `surface.`).

**A read spelled outside braces** is no error: `/a surface.opacity` sends the text `surface.opacity`, as
a message always sent a word. The edit goes through, and the status bar says "surface.opacity outside
braces sends as text; {surface.opacity} reads the value" (with several, how many). The other reads get
the same notice: `var.box`, `hit.n`, `clip.phase`, `clip.beat`, `set.beat` and `set.tempo`. Quote the word to mean
the text: `"surface.opacity"` says nothing.

**A reference that comes to name nothing later** (its parameter removed, its Surface deleted, or left
sharing its name with another where the reference names it, its clip
moved to a track without the key, or a Triggers row on that track) stays as typed. So does an expression
whose parameter changes to a type it can't work with, such as `{surface.gain * 2}` once `gain` is made text. Its lane is drawn in the status bar's yellow; the
message line that reads it sends nothing, while the block's other lines still run. The status bar says
so: after the edit that caused it, when a set opens holding one, and once per launch when a clip first
skips a hit ("Clip 'Fade' skipped /event: no surface.opacity on this track"). A Triggers row that
reads nothing sends nothing when fired too, and says so at each press ("Row 'Fade' skipped /fade: no
surface.opacity on this track"), and so does one fired with no clip playing on its track that reads
`clip.phase` or `clip.beat` ("Row 'Go' skipped /pos: sin(clip.phase) reads the clip, and no clip plays
on this track"). Undo, or a parameter with
that key, brings it back. Such a message can still be retyped around the reference it holds (its
address, its other values): the edit is taken, and the status bar says "1 message refers to a
parameter or variable its track doesn't have". A reference the retyping adds is checked as any typed one.

## How an expression reads

- **Message field and lane header:** the text as typed, expressions in the dimmer ink that values take.
- **Info View:** a line for each expression, saying what it draws from or reads:
  "pick(0..48): one of 49 values, chosen at each send"; "shuffle(0..48): each of 49 values once, then
  reshuffled"; "step(48..0): 49 values in order, then from the start"; "rand(0.2, 0.8): a Float from 0.2
  to 0.8, chosen at each send"; "surface.opacity: Opacity on Layer, a Float, read at each send; now
  0.80"; "var.box: variable box on Layer, a whole number from 0 to 48, read at each send; now 3". A
  larger expression that reads a Surface says what it gives, and its value now where nothing in it
  draws, then a line for each value it reads: "surface.opacity * 0.5: a Float, worked out at each send; now
  0.40". "Now" is the value in force: a hand's, an envelope's or a setter's, else the stored one. Pointing at one
  line of a block tells that line's expressions alone. A `true` function adds "different every session", and a draw name says it: "pick(0..48; box):
  one of 49 values, chosen at each send, drawn with box". Arithmetic says what it can reach, worked
  out from the expression: "60 + pick(0, 3, 7, 10): an Int from 60 to 70, worked out at each send";
  "60000 / 128: the Float 468.75". So do the functions of numbers, and a `rand` whose bound is worked out at
  each send: "rand(0, pick(1, 10)): an Int from 0 to 10, worked out at each send". A `chance` says how
  often: "chance(25): true 25% of the time, chosen at each send", "chance(0): never true", and "true or
  false, worked out at each send" where its percentage is. `hit.n` says "the count of hits since the
  launch, from 0, or of a row's fires", and arithmetic on it with no top says so: "hit.n + 1: an Int
  from 1 up, worked out at each send". A time read says what it reads: "clip.phase: a Float from 0 up to
  1: how far through the clip's loop, at each send", "set.tempo: a Float: the tempo in beats per minute,
  at each send", and on a beat, "clip.beat / 4: a Float from 0.0 up, worked out at each send".
- **Monitor:** the values actually sent.

## In the set file

An expression stores as the text between its braces: inside the address text for one in an address, and
as `Expr("rand(0.2, 0.8)")` for an argument. A set saved in format 28 or earlier, from before the grammar
was widened, opens with each bare set item that would now read otherwise quoted for it, so it sends the
text it sent: `pick(1/4, 1/8)` opens as `pick("1/4", "1/8")`, `/{pick(1-2, 5)}/x` as
`/{pick("1-2", 5)}/x`, `pick(hit.wav, a)` as `pick("hit.wav", a)` and `pick(a;b, c)` as `pick("a;b", c)`.
A draw name stores as typed, inside the expression's text, and so do `chance`, `hit.n` and the time
reads: none changes the file's shape. `var.box` stores as typed too, by the variable's name. Those picks
draw anew once, since a draw follows its spelling. See "Expressions in messages" and "Surface references in
messages" in [file-format.md](file-format.md). A hit's chance stores on the hit as `chance: 25`, and
isn't written at 100; see "A hit's chance" there.

## Other braces

Two features share the braces and work differently:

| | Example | Worked out | Where |
| --- | --- | --- | --- |
| A **variable** | `/kites/{box}` | at each send, from the Surface's own value | a Target Path; an argument takes one from its Control menu, without braces |
| **Fill** | `/{0..48}/debug/id` | once, as you type: one Triggers row per value | a Triggers device's new-row field |
| An **expression** | `/{pick(0..48)}/debug/id` | at each send | a message lane, a Triggers row |

- A variable is declared on a Control Surface and placed in its Target Path by name. See "Variables"
  in the README.
- Fill turns one typed line into many rows in a Triggers device's new-row field. A brace group fills
  only when it holds `..` or a comma outside brackets and quotes. A lone name or number (`{intro}`,
  `{box}`, `{7}`) stays for the row to read, which refuses it: "a plain value needs no braces:
  intro". Function calls and arithmetic stay too: `/{0..7}/fire {rand(0, 127)}` makes eight rows that each send a random value. A fill's
  values follow the variable rules: whole numbers from 0 up, and names without spaces. See
  [triggers.md](triggers.md).
- In a clip's Message field, braces holding a bare set are refused with a hint:
  `/{0..49}/debug/id` says "braces in a message hold an expression: {pick(0..49)}".
