# qtable 🛰️🌈

![qtable's Session View: eight colour-coded tracks of clips, two outputs and a column of scenes, with the Intro scene's clips playing, each strip's meter showing the messages it sends, and the selected clip's settings, events and Message field in the Detail View below](docs/images/session-view.png)

qtable is a sequencer for [OSC](https://opensoundcontrol.stanford.edu/) (Open Sound Control), laid
out like the Session View of Ableton Live. Tracks run in columns, scenes in rows, and each slot can
hold a clip. Where a clip in Live holds notes or audio, a qtable clip holds timed OSC messages. You
launch clips and scenes in time with a tempo, and qtable sends their messages over UDP to whatever
listens: lighting, video, visuals, synths, a game engine, your own code.

It may suit you if you already drive something over OSC and want to play it like a live set
instead of scripting a fixed timeline. It makes no sound and sends no MIDI; MIDI comes in only to
control qtable itself.

## What it does

- **Clips as timelines.** A clip holds OSC events at positions in bars and beats, plus automation
  envelopes for values that change over time. It loops or plays once.
- **Launching, as in Live.** Clips and scenes start on a quantisation boundary (the next bar, by
  default). Follow actions chain clips and scenes, and group tracks launch a row of their members.
- **Outputs.** Each output names a receiver: host, port, unicast or broadcast UDP, and an address
  prefix. A track routes to one output or several.
- **Devices.** A track's Target device defines the messages its clips send: events and parameters,
  each with a path and typed arguments (Float, Int, Bool, String). A Triggers device holds a list
  of whole messages to hit from clips or fire with a note or a key.
- **Timing.** A dedicated scheduler thread sends the messages, and each track has a delay in
  milliseconds for lining up a slow receiver.
- **Control.** MIDI Map Mode and Key Map Mode assign controller knobs, pads and computer keys to
  launch buttons and device controls. Undo and redo cover editing.
- **A command line.** `qtable` plays a set headless and takes commands from a terminal or a pipe.

Sets save as readable text files ([docs/file-format.md](docs/file-format.md)).

## Install

### macOS

Download the latest zip from the [releases page](https://github.com/zealtv/qtable/releases)
and unzip it. Open `qtable.app` to start the application. The zip also holds `qtable-gui` (the
same application as a bare program, for starting it from a terminal in that folder), `qtable` (the
command line) and the example sets in `examples/`:

```sh
./qtable-gui
```

The app and the programs aren't code-signed. If macOS refuses to open `qtable.app` or the
programs, clear the quarantine flag in the unzipped folder first:

```sh
xattr -dr com.apple.quarantine .
```

The zip's name says which processor it was built for (`arm64` means Apple silicon). For another
Mac, build from source.

### From source

You need Rust, stable, from [rustup](https://rustup.rs).

```sh
git clone https://github.com/zealtv/qtable.git
cd qtable
cargo build --release
```

That makes `target/release/qtable-gui` and `target/release/qtable`. Build in release mode: a debug
build of the application keeps a processor core busy while idle.

### Linux

There are no Linux packages; build from source. MIDI input uses ALSA, so install its development
files first (on Debian or Ubuntu, `sudo apt install libasound2-dev pkg-config`). qtable has run on
Linux with its window and OSC output working, but development and every automated test happen on
macOS, so treat Linux as untested. Message timing there hasn't been measured.

## Use

The commands below run in the unzipped release folder, which holds the example sets in
[examples/](examples/). After a build from source, run them in your clone with
`target/release/qtable-gui` and `target/release/qtable` in place of `./qtable-gui` and `./qtable`.

### Play an example

```sh
./qtable-gui examples/grid-demo.ron
```

- Click the ▶ in a clip to launch it. The first launch starts the transport; after that, a launch
  waits for the next bar.
- Click a ▶ in the Main column, on the right, to launch a whole scene.
- Click a ■ to stop a track. Space stops and starts the transport.
- Double-click a clip to see its events in the Detail View below the grid.

The examples send to UDP ports 9000 and 9001 on this computer. To watch what arrives on port 9000,
run [tools/osc-monitor.py](tools/osc-monitor.py) in another terminal. It's a small Python 3 script
in the source repository, not in the zip, so run it from a clone or save the file:

```sh
python3 tools/osc-monitor.py 9000
```

### Make a set

A new set starts empty. In the order that gets a first message out:

1. **Add an output**: Insert Output (⌥⌘T), then type the receiver's host and port in its Output
   field. Its Path field takes an optional prefix for every address sent there.
2. **Add a track and a scene**: Insert Track (⌘T) and Insert Scene (⌘I). The same commands appear
   in the right-click menus.
3. **Say what the track sends**: open the Browser (⌥⌘B) and drag a Target onto the track. In the
   Target, press Add Event and give the event a path and its arguments.
4. **Make a clip**: double-click an empty slot. In the clip's Events tab, double-click a row to
   place a hit where the event should fire.
5. **Launch it**: click the clip's ▶. Save with ⌘S.

Off the Mac, the shortcuts use Ctrl in place of ⌘.

### Messages

A clip can also send messages of its own, with no Target: type one into the **Message** field at
the bottom of the clip's Events or Overview tab and press Return. The clip gains a message lane,
shown after the Target's rows, and you place hits on it as on any row (double-click, Draw Mode).
Every hit on the lane sends its message. With a Target event's lane or hits, or an envelope lane
or point, selected, the Message row reads out the message that lane sends instead, as text that
takes no typing; Escape clears the selection and brings the field back.

To start a clip from a message, select an empty slot and press `/`: the slot's field opens
holding the slash. Type the message after it and press Return to make a one-bar clip, Loop off,
with that message as its one lane and one hit at its start, in one undo step. Escape, or nothing
typed past the slash, leaves the slot empty. A message that doesn't parse stays in the field,
outlined, with the reason in the status bar. A clip with no name shows its message as its name.

A message is an address, then its values, separated by spaces: `/trig/gain 0 1 2000`. `1` is an
Int, `1.0` a Float, `true` and `false` Bools, and anything else a String; quotes keep a String
that would otherwise read as a number, or that holds a space (`"1"`, `"two words"`). The address
sits under the Paths of the output, groups and track, which the field shows dim before it;
`abs /bop/master 0.8` skips every Path. To change a message, select its lane (by its header or one
of its hits), edit the field and press Return: every hit follows. To clear one, select its header
and press Delete: the lane and its hits go, in one undo step. Message lanes copy, paste and drag
to a new order by their headers, as envelope lanes do. [examples/messages.ron](examples/messages.ron)
has a few to try.

### Triggers

For many fixed messages that you pick by position, a track can hold a **Triggers** device: a list
of messages, one per row (up to 128), that clips hit and a click, a note or a key fires. Drag
Triggers from the Browser (⌥⌘B), where it sits under the Target, onto a clip track. Type a message in
the last row and press Return to add a row. A brace group of values makes a row for each:
`/{0..48}/debug/id` makes 49 rows. In MIDI Map Mode, click the list's title strip and press the pad
for the first row, and each note above it fires the row that far down the list.
[docs/triggers.md](docs/triggers.md) tells the rest, and
[examples/triggers.ron](examples/triggers.ron) holds a list of 49 debug ids to try.

### Capture to a clip

To keep how a device looks now, capture it into a clip. Right-click the device's title bar and choose
**Capture to New Clip**: a one-bar clip, Loop off, named after the device, holds the current value of
each of its parameters, Device On and path variables included, as one flat envelope each. What a
capture takes is the value the control shows: while an envelope plays it is the envelope's value, after
the clip stops the value it held, and a value you turned by hand is the hand's. Launching the clip sends
every value on its launch beat, changed or not, and brings the device back to that state. The capture
sends nothing itself.

The clip goes in the selected slot on the device's track if it is empty, else the next free slot below
it, else a new scene at the bottom. The new clip becomes the selection while the Detail View stays on
the devices, so a second capture lands in the slot below the first. With several devices selected, one
clip named after the track holds them all. The row is unavailable for a device with nothing beyond
Device On (a Monitor) and on a track without clips (an Output or Group), where Info View says why.

One control can be captured on its own: right-click a parameter's control (a Target's, a path
variable's cell, a Particles control) for **Capture to Selected Clip**, shown when a clip is selected
on that control's track, else **Capture to New Clip**. A capture into a selected clip replaces that
argument's envelope and leaves the rest of the clip alone, so three right-clicks build a clip that
sets three values: the first makes the clip and selects it, the next two add to it. If you had turned
the control by hand over the clip playing on its track and capture into that clip, the control follows
the clip again, at the same value. The status bar says what went in, and each capture is one undo
step. [examples/particles-small-groups.ron](examples/particles-small-groups.ron) ends with a capture
scene to launch and look at.

### Expressions in messages

Braces in a message hold a function, worked out again at each send: `/{pick(0..48)}/debug/id`
lights one of 49 boxes per hit, and `/trig/gain {rand(0.2, 0.8)}` sends a different gain each
time. Type them in the Message field or straight into an empty slot after `/`, as any message.

- `pick(set)` sends one value of the set, chosen evenly: `pick(0..48)`, `pick(intro, verse)`,
  `pick(0..7, all, g1)`. A set lists whole numbers, ranges, names and (as an argument) Floats,
  each value once. A range lists its values from the first number typed to the second, both
  included, so `48..0` holds the same 49 values as `0..48`; no range holds nothing. It draws
  from the same values, but as another spelling it draws on its own.
- `shuffle(set)` sends each value of the set once in a random order, then a new order, never the
  same value twice in a row: up to 1024 values, counted along the lane's hits.
- `step(set)` sends the set's values in the order typed, one per hit of its lane, then starts
  again from the first: `step(0..3)` sends 0, 1, 2, 3, 0… and `step(48..0)` walks down. Like
  `shuffle` it counts its own lane's hits, from the launch and on through the loop, so a
  four-value step on a three-hit loop drifts against it. It may list a value more than once,
  which spells out a ping-pong (`step(0..3, 2..1)`) or a stride (`step(0, 4, 8, 12)`). It draws
  nothing, so it has no `true` twin.
- `rand(a, b)` sends a number from `a` to `b`: an Int from two whole numbers, both ends included,
  else a Float from `a` up to just under `b`. Either may come first: `rand(5, 1)` sends 1 to 5,
  and `rand(0.8, 0.2)` a Float from 0.2 up to just under 0.8 (`rand(0.5, 0.5)` holds nothing and is
  refused).
- `truepick`, `trueshuffle` and `truerand` do the same, but differently every session. The
  others repeat: load the set and launch it the same way and the same values play, as follow
  actions do.
- An expression can be part of an address (`/box{pick(1..4)}/in`, every value it could give
  checked as you press Return) or a whole argument, whose OSC type is fixed by what it holds.
- The same expression, spelled the same, in the same clip on the same beat gives the same value,
  so several messages can reach one random box: `/{pick(0..48)}/opacity 0.5` and
  `/{pick(0..48)}/feedback 100` on one beat go to the same box. Another spelling draws on its
  own, even over the same values (`pick(0, 1..48)`), as does another beat or another clip.

The lane header shows the message as typed, an expression in the dimmer ink the values take, and
pointing at the lane gives a line per expression in Info View ("pick(0..48): one of 49 values,
chosen at each send"); the Monitor shows what was sent. Braces holding something else are refused
in the status bar: `/{0..49}/debug/id` says "braces in a message hold a function: {pick(0..49)}".
[examples/random-debug-id.ron](examples/random-debug-id.ron) holds a random debug-id lane.

### Read a Target value in a message

A message can send what a parameter on its track's Target holds: `/event 0.0 {target.opacity} 3000`
sends the opacity the Target would send at the hit's beat. That's the stored value, or a hand's move
made since, or the clip's envelope there. Name the parameter by its key, and add an argument's key
for a parameter of several arguments: `{target.pos.y}`. Right-click a parameter's control on the
Target and choose **Copy Reference** to get the text, then paste it into the Message field. The
argument goes out as its parameter's own type, after its range and conversion, as the Target sends
it. Info View tells what each reference reads on its track and the value it holds now ("target.opacity:
Opacity on Layer, a Float, read at each send; now 0.80"). A reference stands alone as a whole
argument: it can't be part of an address or a `pick` set yet.

A message is checked as you type it, so it names a parameter the track has. One that later names
nothing, because the parameter was deleted or the clip moved to a track without it, stays as typed.
Its lane is drawn in the status bar's yellow, and its hits send nothing until undo or a parameter
with that key brings it back. The status bar says so after the edit that caused it, when a set
opens holding such a message, and when a launched clip first skips a hit for it ("Clip 'Fade'
skipped /event: no target.opacity on this track"), once per launch. Such a message can still be
retyped around the reference it holds (its address, its other values): the edit is taken, and the
status bar says the message still refers to a parameter its track doesn't have.

### Import a receiver

If the receiver publishes an OSCQuery namespace, qtable can build its Targets for you:

1. Open the Browser (⌥⌘B). Under **Receivers**, a receiver that advertises itself on the network
   (OSCQuery's `_oscjson._tcp`) lists itself: click its row. Otherwise type its address
   (`host:port`) in the field just under the Receivers heading and press Return. Its namespace
   opens in place; ▶ or a double-click opens a container.
2. Rows that would make nothing read dim: point at one and Info View says why. Point at the
   receiver's own row for the notices about guesses qtable made.
3. Drag a row onto a track (or select the track and press Return on the row, or double-click a
   method's row) to import that part of the namespace as a Target. The track routes to an Output
   that already sends to the receiver, or to a new one made from it, and one undo takes it all
   back.
4. For identical siblings (a mixer's `/ch/1`, `/ch/2`, …), shift- or cmd-click their rows and
   drag them onto a track together: one Target per sibling on that track and the tracks after it,
   sharing one definition, each with its sibling's address as its Target Path.

An import sends nothing: not the import, its undo or redo, nor opening the set. A value goes out
when you change it, and Play sends every value. An address the receiver reports no usable current
value for becomes an event, not a parameter. The same import runs from the command line with
`qtable import` ([docs/cli.md](docs/cli.md)), whose `--template` does what step 4 does.
If you write receivers, [docs/oscquery.md](docs/oscquery.md) says what qtable reads from a namespace and how to make it import well.

### Share a definition

A Target's definition (its events and parameters) belongs to the Target unless you share it:
duplicating or pasting a Target gives the copy a definition of its own. Importing a template, or
**Use Definition…** in a Target's right-click menu, makes several Targets use one definition. The
Target Path stays per Target. Once a definition is shared, the Target's editor shows a Definition row
with its name and "used by 3 Targets", and an edit to the definition changes every Target that uses
it, in one undo step. **Make Unique** in the same menu gives a Target a copy of its own.

### Path variables

One Target can reach many receivers that differ in one part of their address, such as boxes
`/0` to `/48`. In an expanded Target, press **+ Var**: it adds a path variable `var` with values
`0..3` and puts `/{var}` at the end of the Target Path. Select it on the face (its PATH cell) to
rename it, which rewrites its braces in the Target Path, or to change its Values: ranges and
names separated by commas, in order. `0..48` is a whole-number range, `strings, brass, all` three
names, and `0..48, all, g1` the 49 numbers then two names. The first value is the default, and no
value may appear twice (a range holding 5 and a name `5` collide). A range may run backwards:
`48..0` lists 48 down to 0. Alone, it turns its control over: the control's low end sends 48 and
its high end 0, so a rising envelope walks the receivers downwards; among other parts
(`3..0, all`) the dropdown lists 3, 2, 1, 0, all in that order. Braces may sit anywhere in the
Target Path (`/kites/{box}/in`, `/box{n}`), and nowhere else.

Each hit then sends to the address its variable's value gives. In the clip editor, the hit row's
**Path** field, before its arguments, pins a value for the selected hits (several at once if
several are selected), and the lane labels each pinned hit with it. A hit left empty follows the
Target: it takes the value of the variable's control on the face, which an envelope or a mapping
can move, so a stepped envelope from 0 to 48 walks 49 following hits across 49 boxes. With names
among the values the control is a dropdown of every value in order, and an envelope steps through
them in that order. Info View
shows a hit's resolved address when you point at its Path field.

A parameter under a variable path (a gain at `/{box}/gain`) follows the variable too: each time it
sends, it goes to the box the variable holds at that send's beat, so a track delay shifts the two
together, as it does a hit. Moving the variable sends nothing by itself: a gain held at 0.5 while
`box` steps stays quiet, and its next change is heard at the box current then, so a gain envelope
beside a stepped `box` envelope sets each box in turn. Sends that repeat a value (Play, Every
Frame, Refresh) go only to the box current then; the others keep the last value they were sent.
A Target still holds one value per parameter; to keep a different value at each box, give each
box a track of its own.

### The command line

```sh
./qtable play examples/generic-receiver.ron
```

It loads the set and waits for commands:

```text
> launch Music 1
> scene Cue
> status
> stop-all
> quit
```

Playing doesn't edit; make sets in the application (the one editing subcommand, `import`, is
described above). Every command, and how to script it, is in [docs/cli.md](docs/cli.md).

## More

- [examples/](examples/): sets to open and take apart.
- [docs/triggers.md](docs/triggers.md): the Triggers device.
- [docs/cli.md](docs/cli.md): the command line.
- [docs/oscquery.md](docs/oscquery.md): writing a receiver whose OSCQuery namespace imports well.
- [docs/file-format.md](docs/file-format.md): the set file.
- [docs/environment.md](docs/environment.md): the environment variables qtable reads.
- [CHANGELOG.md](CHANGELOG.md): what each release changed.

The Rust crates under `crates/` are the application's own parts. They aren't published as
libraries and promise no API stability.

## Contributing

Issues are welcome; pull requests aren't accepted for now. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

Copyright (C) 2026 Bob Jarvis.

GPL-3.0-or-later. See [LICENSE](LICENSE).
