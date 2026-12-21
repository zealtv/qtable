# The Triggers device

A Triggers device holds a list of whole OSC messages, one per row, for a clip track. A clip plays
a row by a hit on it, and you fire a row by hand, with a note or with a key. Use it where a track
sends many fixed messages that you want to pick by position: a list of cues, 49 boxes to light by
number, a bank of presets. A Target defines typed events and parameters you control; Triggers
holds the message as you type it, with nothing to define first.

The set [examples/triggers.ron](../examples/triggers.ron) holds one: 49 debug-id rows with a range
of notes learned across them, and two clips that hit them. Open it with `./qtable-gui examples/triggers.ron`,
or play it headless with `./qtable play examples/triggers.ron`.

## Adding one and typing rows

Open the Browser (⌥⌘B). **Triggers** sits under the Target. Drag it onto a clip track; a group or
an output takes none.

A row's message is what a clip's message lane takes (see "Messages" in the README): an address, then
its values, separated by spaces, `/preset/load intro`, and `abs` at the start to skip every Path.
At most 128 rows sit in a list. Two rows may hold the same message.

- Collapsed, the device shows how many rows it holds and a table of them, scrolling when there are
  more than seven. Each row's number is its fire button; the Note column reads out the note or key
  mapped to the row.
- Expanded, the device's own **Path** sits in its title strip, and a click on a row types its name
  and its message in place. A name is optional; shown, it stands in for the message.
- Typing a message in the last row and pressing Return adds a row and leaves the field ready for the
  next.
- Drag a row to move it. Delete removes the selected row, with its hits, lanes and mappings, and
  the arrows move the selection, the list scrolling to keep it in view. Each is one undo step.

The device's Path goes between the track's and the row's, so under a track `/lights` a list with
Path `/debug` and a row `/id 3` sends `/lights/debug/id 3`, to the output after its own prefix. A
Path holds no `{variable}`: path variables belong to a Target. A row that starts with `abs` ignores
every Path, the output's, the track's and the device's.

## Filling many rows at once

A line with one brace group of values makes a row for each value, in the syntax path variables use:

| Typed | Makes |
| --- | --- |
| `/{0..48}/debug/id` | 49 rows, `/0/debug/id` to `/48/debug/id` |
| `/debug/id {0..48}` | 49 rows, `/debug/id 0` to `/debug/id 48` |
| `/preset/load {intro, verse, chorus}` | 3 rows |

A range may run downwards (`{48..0}`). Pasting several lines into the new-row field makes a row of
each line, and each line may fill. A fill is one undo step. One that can't make its rows says why in
the status bar: two groups on a line, empty braces, values that don't read, or more rows than the list
holds ("this makes 129 rows; a Triggers device holds at most 128"). A group that holds a parenthesis,
`{rand(0, 9)}`, is an expression, not a fill, and stays in the row. A value to fill reads as a path
part does, even where the braces stand in an argument, so it can't hold `#`, `/`, `*`, `?`, `[`, `]`
or a space: type a row like `/color #f00` by itself.

## Firing a row

- **By hand**: click the row's number. It lights as the row fires, however it was fired.
- **With a note, a CC or a key**: turn on MIDI Map Mode or Key Map Mode and every row's number lights.
  Click one, then press the pad, turn the knob or press the key that should fire that row.
- **With a range of notes**: in MIDI Map Mode the list's title strip lights too. Click it, then press
  the pad for the **first** row. That note fires the first row and each note above it the next row
  down the list. The range follows the list as it stands when the note arrives, so a row you move or
  add takes the pads with it, and a note past the last row does nothing. The strip reads out the
  notes the range covers, `Notes C1–C#5`, and each row's Note column reads its own mapping first,
  else its place in the range. The mapping list shows the range as one row. Keys and CCs learn no range.
  This gesture is qtable's own: Live has no list of messages to lay notes across.

Device On stops the device sending: while it is off, a clip's hits on its rows and a
press, note or key send nothing.

## Rows in a clip

In a clip's Events and Overview tabs, the list takes **one lane**. Each hit shows as a chip reading
its row's name, else its number; hits at the same moment stack, and the lane grows to the deepest
stack. The lane's header reads how many of the list's rows the clip uses and, with a hit selected,
that hit's message. Its triangle opens the lane into one lane for each row of the list, under the
list's lane, where hits are drawn, selected and moved as on any event lane. Rows the clip doesn't
use yet get a lane too, so a new clip's first hits can be drawn there.

A double-click in the list's lane adds a hit of the row selected on the device, or else of the
selected hit's row. Selecting a hit selects its row on the device. A hit holds no values of its
own: the row holds the message, so changing the row changes what each of its hits sends.

A clip moved or pasted to a track with no such list keeps what it sent:
each row it used becomes a message lane of its own, holding the message as the list's Path made it.

## Expressions in rows

A row takes expressions as a clip's message lane does (see "Expressions in messages" in the
README): `/{pick(0..3)}/go {rand(0, 9)}`. Info View tells each one. A hit in a clip draws from where
it falls, as a message lane's hit does; a press, a note or a key draws from the row's own count of
fires, so a row that shuffles or steps goes through its values one fire at a time. The count starts
again when a set is opened, and a clip's hits and hand fires count apart.
`{target.…}` references are not for rows, which hold no reference.

## Info View

Point at a row for its message, the addresses it reaches, and what else fires it: its own mappings and
the range of notes that reaches it. Point at the device's Path
for the addresses it reaches.

## In the set file

See "The Triggers device (format 28)" in [file-format.md](file-format.md). Format 28 is the first to
store a Triggers device; an older qtable reports a set that holds one as from a newer qtable.
