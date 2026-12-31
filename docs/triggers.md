# The Triggers device

A Triggers device holds a list of whole OSC messages, one per row, for a clip track. A clip plays
a row by a hit on it, and you fire one by hand, with a note or with a key. Collapsed, it is a bank of pads to
play; expanded, it is a list to type in. Use it where a track
sends many fixed messages that you want to pick by position: a list of cues, 49 boxes to light by
number, a bank of presets. A Control Surface defines typed events and parameters you control; Triggers
holds the message as you type it, with nothing to define first.

The set [examples/triggers.qtable](../examples/triggers.qtable) holds one: 49 debug-id rows with a range
of notes learned across them, and two clips that hit them. Open it with `./qtable-gui examples/triggers.qtable`,
or play it headless with `./qtable play examples/triggers.qtable`.

## Adding one and typing rows

Open the Browser (⌥⌘B). **Triggers** sits under **Sources**, after the Control Surface. Drag it onto a clip
track, into any gap of its chain; a group, an output or Main takes none ("Triggers needs a track with clips").
A Monitor to its right shows what its rows send; one to its left doesn't. A Remap or a Delivery works on them from
the right too ([processors.md](processors.md)).

A row's message is what a clip's message lane takes (see "Messages" in the README): an address, then
its values, separated by spaces, `/preset/load intro`, and `abs` at the start to skip every Path.
At most 128 rows sit in a list. Two rows may hold the same message.

▶ on the device's title bar expands it to type its rows, and ◀ collapses it to play them. Expanded:

- **Type a new row at the foot of the device**, beside its **Path**. Return adds it at the end of the list and
  leaves the field ready for the next, so a list types in line by line. The field stays in view however long the
  list. An empty device opens with the keyboard in it.
- **Click a row's text** to select the row and type its name and its message in place. A name is optional. Collapsed,
  a row shows its name in place of the message.
- **Drag a row's text** to move the row. The up and down arrows move the selection, and the list scrolls to keep it in view.
- **Delete** removes the selected row, with its hits, lanes and mappings. Moving and deleting are one undo step each.
- With a row selected, the new-row field is only a prompt. Click it to leave the row and type a new one.

Expanded or not, right-click a row for **Rename** and **Delete**. Rename expands the device and selects the
row's name to type over.

The device's Path goes between the track's and the row's, so under a track `/lights` a list with
Path `/debug` and a row `/id 3` sends `/lights/debug/id 3`, to the output after its own prefix. A
Path holds no `{variable}`: variables belong to a Control Surface. A row that starts with `abs` ignores
every Path, the output's, the track's and the device's.

## Filling many rows at once

In the new-row field, a line with one brace group of values makes a row for each value, in the syntax
variables use. A group fills only when it holds `..` or a comma outside brackets and quotes:

| Typed | Makes |
| --- | --- |
| `/{0..48}/debug/id` | 49 rows, `/0/debug/id` to `/48/debug/id` |
| `/debug/id {0..48}` | 49 rows, `/debug/id 0` to `/debug/id 48` |
| `/preset/load {intro, verse, chorus}` | 3 rows |

A range may run downwards (`{48..0}`). Pasting several lines into the new-row field makes a row of
each line, and each line may fill. A fill is one undo step. One that can't make its rows says why in
the status bar: two fill groups on a line, values that don't read, or more rows than the list
holds ("this makes 129 rows; a Triggers device holds at most 128"). Other groups stay for the row to
read: `{rand(0, 9)}` and `{pick(0..3) + 1}` stay as expressions, while a lone name (`{intro}`, `{box}`)
or a lone number is refused as a plain value that needs no braces, and empty braces with the expression
hint. A value to fill reads as a path
part does, even where the braces stand in an argument, so it can't hold `#`, `/`, `*`, `?`, `[`, `]`
or a space: type a row like `/color #FF0000` by itself. Unquoted, `#` and six or eight hex digits send a colour; in
quotes, or with any other number of digits, they send text.

## Firing a row

- **By hand**: collapsed, each row is a pad, and a click anywhere on it sends the row. Expanded, only its number is
  the pad, and the rest is for typing. Return fires the row you clicked last again. Two quick clicks send it twice.
- **With a note, a CC or a key**: turn on MIDI Map Mode or Key Map Mode and every row's number lights.
  Click one, then press the pad, turn the knob or press the key that should fire that row.
- **With a range of notes**: in MIDI Map Mode the heading above the rows lights too. Click it, then press
  the pad for the **first** row. That note fires the first row and each note above it the next row
  down the list. The range follows the list as it stands when the note arrives, so a row you move or
  add takes the pads with it, and a note past the last row does nothing. The heading reads out the
  notes the range covers, `NOTES C1–C#5`, and each row reads out at its right its own mapping first,
  else its note in the range. The mapping list shows the range as one row. Keys and CCs learn no range.
  This gesture is qtable's own: Live has no list of messages to lay notes across.

Device On stops the device sending: while it is off, a clip's hits on its rows and a
press, note or key send nothing.

## Firing a row when the track stops

Right-click a row and choose **Fire on Stop** to have it fire by itself when its track stops playing: a blackout, a
fader back to zero, a "stopped" for the receiver. The item has a tick while it is on, and the row shows a small
square at its right, open and closed. It is still an ordinary row, which a clip, a click, a note or a key fires too.

The rule: a clip was playing on the track, and from this moment none is.

| What happens | Does it fire? |
|---|---|
| Another clip takes over, by hand, with a scene or by a follow action | No |
| The same clip is launched again | No |
| The clip or the track is stopped, by an empty slot, a group or Stop All too | Yes, on the beat the stop lands on |
| A follow action's Stop, a clip's or a scene's | Yes, on its beat |
| The transport is stopped | Yes, at once. A second Stop: no |
| The playing clip is turned off, deleted or moved to another track | Yes, at once |
| A clip that is turned off is launched, which stops the track | Yes, on that beat |
| A clip that doesn't loop reaches its end | Yes, unless another clip starts on that beat |
| A waiting clip is cancelled before it played | No |
| The set is closed or replaced, or qtable quits | No: press Stop first |

- **It fires once a stop, as a press of the row does.** Device On, mute, solo and an Output that is off silence it.
  Several marked rows on a track fire in the order of the list. No clip plays any more, so a row that reads
  `clip.phase` or `clip.beat` has nothing to send.
- **It goes after the clip's last hit.** Each Output gets it at the stop, later by the track's delay and that
  Output's latency. On a track that sends early it goes on the beat itself, not early, since the stop may still be
  taken back until then: for the receiver it is late by as much as the track is early.
  If the next clip starts sooner after the stop than the track is early, its first hits go before the row's message.
  Its time is set at the stop: a longer delay set while it is on its way puts off the last hits, not the message.
- **An envelope may have the last word.** An envelope's last value goes on its Output's next frame, a moment after the
  message. If the message is about the same value, such as a layer's opacity, write the value instead: a row that says
  `surface.opacity = 0` sends its 0 last.

## What the device shows

**What a row sends.** While the device is collapsed, the line under the rows reads the row under the pointer, or else the
one you last clicked: its number, `sends`, the address, then a box for each value (`2 sends /lx/blackout` and a box
with `1`).
A value read from the Control Surface shows its name and where it stands now. One that is drawn as the row fires
(`{rand(0, 9)}`), or that a setter above it changes, stays in braces. The word `sends` is missing when a press would send
nothing: the row holds no message, or it reads something its Surface doesn't have, or it reads the clip and none plays on
the track. It is missing on every row while the device is off, or while the track is muted or has no active output to send
to. Pointing at a row sends nothing, and a note, a key or a clip leaves the line as it is.

**That a row fired.** Its pad flashes, however it was fired: by hand, by a note, by a key, by a clip or by a stop.

**That a row fires on a stop.** A small square at its right.

**Where it is in a long list.** From eight rows the list scrolls, and its scrollbar has a tick for each row.
A tick lights white when its row fires and fades within a second, so you see a row fire that is out of view. While the device
is expanded, the selected row's tick is blue. Drag the scrollbar or click it to scroll. It fires nothing.

**That a row sent nothing.** A row that fires and has nothing to send gets a red outline, on its pad or on its
number, and its tick turns red. This happens when every message in it reads something that has no value, such as
`/pos {clip.phase}` with no clip playing, or, in a row of setters alone, when one could not write. It stays red until
it next sends or you retype it, and the status bar says why.

## Rows in a clip

In a clip's Events and Overview tabs, the list takes **one lane**. Each hit shows as a chip reading
its row's name, else its number; hits at the same moment stack, and the lane grows to the deepest
stack. The lane's header reads how many of the list's rows the clip uses and, with a hit selected,
that hit's message. Its triangle opens the lane into one lane for each row of the list, under the
list's lane, where hits are drawn, selected and moved as on any event lane. Rows the clip doesn't
use yet get a lane too, so a new clip's first hits can be drawn there.

A double-click in the list's lane adds a hit of the row selected on the device, or else of the
selected hit's row. Selecting a hit selects its row on the device. A hit holds no values of its
own: the row holds the message, so changing the row changes what each of its hits sends. Each hit
has its own Chance, a percentage in the strip under the lanes, as every hit does (see
[A hit's chance](expressions.md#a-hits-chance)). A hit that doesn't fire sends none of the row's
lines. A row fired by hand, by a note or by a key always fires.

A clip moved or pasted to a track with no such list keeps what it sent:
each row it used becomes a message lane of its own, holding the message as the list's Path made it.

## Several lines in a row

A row may hold a block of up to 16 nonblank lines: messages, setters and comments (see
[Expressions](expressions.md#several-lines)). Each clip hit or manual fire runs its lines in order,
each seeing what the [setters](expressions.md#setters) above it wrote, with one shared draw and step count
across them. A comment starts with `--` and sends nothing.
Each message gets the device's Path unless it starts with `abs`. Device On gates the whole row.

A [setter](expressions.md#setters) writes a value on the track's Control Surface: `surface.cue += 1`
above `/cue/go {surface.cue}` makes a pad that sends the next cue at each press, as the row "Press me" does in the
scene Rows of [examples/surfaces.qtable](../examples/surfaces.qtable). A press runs it once,
whatever the track's outputs, and on a muted track too, where the row's messages stay silent.

To type a block, select the row and type in its message field: Shift-Return adds a line under the
one being typed, Up and Down move between lines, Backspace in an empty line removes it, and Return
retypes the row whole, as one undo step. The row grows a line for each of its lines while it is
selected. Otherwise the device shows its first line that isn't a comment and how many others it holds
(`/cue/go 14  +2 lines`), or, while collapsed, its name when it has one. The new-row field types one row per line:
Shift-Return there adds the row, as Return does. See [Typing a
block](expressions.md#typing-a-block).

While you type, a list offers the names an expression or a setter takes there, as in a clip's Message field
([The list of names](expressions.md#the-list-of-names)). In the new-row field, where a brace may also open a
fill, it waits for a name's second letter.

Several lines pasted into a selected row become lines of that row, up to 16, and Return keeps them.
A pasted list in the new-row field still makes separate rows. Fill is for that field: a fill group
inside a row's block is refused with “a fill makes rows; type it in the new-row field”. A comment
in the new-row field makes one row, as typed, whatever braces it holds.

## Expressions in rows

A row takes expressions as a clip's message lane does (see [Expressions](expressions.md)):
`/{pick(0..3)}/go {rand(0, 9)}`, arithmetic, the functions of numbers and the maths included:
`/{pick(0..3) + 1}/go {60 + pick(0..12)}`, `/{clamp(pick(0..9) - 2, 0, 7)}/go {round(rand(0, 9.0))}`,
`/strobe {chance(25)}`. A row's own Chance always fires when pressed; a `chance` in its message draws at
every fire, so `/strobe {chance(25)}` sends `true` on about one press in four. `hit.n` reads the row's count of
fires: `/cue/go {hit.n + 1}` sends 1 on the first press after a set opens, then 2, 3 and on. A row's hits in
a clip count that clip's hits of the row instead. The time reads read the transport at the press: `set.beat` and
`set.tempo` always have a value, `ms`, `sec` and `beats` work from that tempo (`/delay/time {ms(0.75)}`), and
`clip.phase` and `clip.beat` read the clip playing on the row's track, at its playhead, so
`/pos {sin(clip.phase)}` sends where the loop is. With no clip playing there, a row that reads one sends
nothing and says so ("Row 'Go' skipped /pos: sin(clip.phase) reads the clip, and no clip plays on this track").
Info View tells each one. A send whose expression has no value at the press (`{1 / pick(0, 1)}` drawing 0)
sends nothing and says so, as a row that reads nothing on its track does. A hit in a clip draws from where
it falls, as a message lane's hit does; a press, a note or a key draws from the row's own count of
fires, so a row that shuffles or steps goes through its values one fire at a time. The count starts
again when a set is opened, and a clip's hits and hand fires count apart. A draw name
(`{pick(0..3; a)}`) links the calls of one row's fire; two rows fired by hand draw apart, named alike or
not.
A row may read a value of the Control Surface on its own track: `/fade {surface.opacity} 2000`, or
`{target.…}`, alone or inside a larger expression (`/filter {surface.cutoff * 0.5}`), its address
included. `{var.box}` reads a variable of that Surface, so `/{var.box}/flash` fires at the box
the Surface points at. A hit in a clip reads it at the hit's beat, a press, a note or a key at the
moment of the press. Where two Surfaces on the track have the key, `{surface("Layer B").opacity}` names
one. A row that names nothing on its track sends nothing and says so. See
[References](expressions.md#references). [Expressions](expressions.md) is the whole reference.

## Info View

Point at a row for its message, the addresses it reaches, and what fires it besides a click: its own mappings and
the range of notes that reaches it, and a stop when it is marked. A row of setters alone reaches no address, so it says what each one does
instead: "surface.cue += 1: adds 1 to Cue on Lights at each hit; now 4". Point at the device's Path
for the addresses it reaches.

## In the set file

See "The Triggers device (format 28)" in [file-format.md](file-format.md). Format 28 is the first to
store a Triggers device; an older qtable reports a set that holds one as from a newer qtable. Fire on Stop is
stored from format 33.
