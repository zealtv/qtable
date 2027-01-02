# qtable 🛰️🌈

![qtable's Session View: eight colour-coded tracks of clips with the scene Rise playing, and on each strip a meter that draws what it sends. Below, the selected clip's lanes: a path, a colour, a range and an envelope. At the bottom the track's devices: a Control Surface whose pad, colour picker and sliders follow those lanes, a Remap and a Delivery.](docs/images/session-view.png)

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
- **Devices.** A track's Control Surface is a set of controls for the messages its clips send:
  events and parameters, each with a path and typed arguments (Float, Int, Bool, String, Colour), driven
  by hand, by a mapping or by a clip. A Triggers device holds a list
  of whole messages to hit from clips or fire with a note or a key, Particles sends a stream of its
  own. A Remap changes the numbers and addresses of what passes it, a Delivery holds back repeats and says a
  value again on a network that loses messages, and a Monitor shows what reaches it. A chain takes them in any
  order, read left to right.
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
./qtable-gui examples/grid-demo.qtable
```

On a Mac with `qtable.app` in your Applications folder, double-clicking a `.qtable` file in Finder opens it too. If that set is open already, it stays as it is and keeps playing.

- Click the ▶ in a clip to launch it. The first launch starts the transport; after that, a launch
  waits for the next bar.
- Click a ▶ in the Main column, on the right, to launch a whole scene.
- Click a ■ to stop a track. Space stops and starts the transport.
- Double-click a clip to see its events in the Detail View below the grid.

The examples send to UDP ports 9000 to 9002 on this computer. To watch what arrives on port 9000,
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
   in the right-click menu of the grid's empty ground, under the clips or right of the tracks.
3. **Say what the track sends**: open the Browser (⌥⌘B) and drag a Control Surface onto the track.
   Under its controls, press **+ Event** and type the event's path. **+ Arg** adds a value to send with it.
4. **Make a clip**: double-click an empty slot. In the clip's Events tab, double-click a row to
   place a hit where the event should fire. ⌘R renames the clip; Tab keeps the name and goes on to the next clip in
   the scene.
5. **Launch it**: click the clip's ▶. Save with ⌘S.

Off the Mac, the shortcuts use Ctrl in place of ⌘.

### Control Surfaces

A Control Surface holds two kinds of thing. An **event** is sent once each time it is hit; a **parameter** holds a
value and is sent when the value changes. You can work both by hand, and a clip can play them.

A new Surface opens expanded, with its editor beside its controls. ◀ on the device's title bar collapses it to play, and ▶
expands it again. Collapsed:

- **A raised pad sends an event.** Click anywhere on it. If the event takes values, set them above the pad:
  they wait there until you hit it.
- **A slider, dial, number box, dropdown or list sets a parameter**, and so does a key with a lamp, which switches between Off
  and On and shows the value it sends. An XY pad, a colour or a span sets several values at once
  ([below](#pads-colours-and-spans)).
- **The line under the controls is the message**: the address, then a box for each value. It reads out the control
  under the pointer, or else the one you last touched. The line itself never sends.

Expanded, the controls still work, but a name selects its event or parameter instead of playing it. With nothing selected, the
editor lists every message the Surface sends. Click one, or click a name on a pad, on a key or above a control, to edit
it. The editor then shows the message in parts, with where each part comes from written under it. Click a part to change it
below. Double-click a name to rename it, or drag it to reorder.

Collapsed or expanded, right-click an event or parameter for **Rename** and **Delete**. Deleting one also removes what
your clips play on it; undo brings it all back.

### Pads, colours and spans

Some controls set several neighbouring values of one parameter, and send them in one message. To add a parameter that
starts with one, expand the Surface, click the arrow on **+ Param** and choose it: **XY** makes a `/param` that sends two
values. (**+ Param** itself adds a slider.)

To give one to a parameter you have, click a value in its message and choose the control under **Control**. It takes the numbers
it needs from this value on, and adds those that aren't there. The menu says beforehand how many values a control adds.

- **XY** takes two numbers. Drag on the pad to move both.
- **Swatch** and **Picker** take three numbers, or four with alpha, and play them as one colour. Picker stands open on the face, and Swatch is a bar that opens one.
  Under either stands a palette of up to eight colours. **Model** says whether the numbers are red, green and blue or hue, saturation
  and brightness, and each value's range says how large they are: 0 to 1, or 0 to 255.
- **Span** takes a low and a high. Drag an end, or the bar between them to slide both. Low never goes above high.

A text, a toggle or any other value that can't join stays as it is, after the added ones. One undo takes back the control and
what it added; choosing Slider again gives each value its own control and keeps them all. A parameter sends 16 values at most.

For a receiver that takes a colour as one value, set the value's **Type** to Colour (OSC's `r`), or give a String the Swatch or
Picker control to send it as text, such as `#FF8800`.

A clip automates such a control with one lane, in its Envelopes tab. Each point holds the whole value: a place on the pad, a colour,
or both ends of the span. A pad stands at the left of its lane with the path drawn on it, and a point can be dragged there.
A colour's picker stands there and sets the selected points. A path runs straight from point to point, or curves through those whose
**Path** is Smooth, as it does through the points you draw in Draw Mode. Drag one end of a path close to the other and it takes the very
same place, so a smooth path closes; hold ⌘ to keep them apart. A colour's **Fade** says how it goes to the next point: Direct, RGB, or round the colour wheel the short or the long way. To automate each value apart, set the control's **Lane** to A lane each.

[examples/xy-colour-span.qtable](examples/xy-colour-span.qtable) shows them one idea to a scene, each on a track of its own: a pad, a path,
colours, the four fades, a span, and colours sent as one value. One scene plays several together, one has an empty path to draw on, and
the last an empty Control Surface to make a control on. The notes at the top of the file say what to try in each.

### Messages

A clip can also send messages of its own, with no Control Surface: type one into the **Message** field at
the bottom of the clip's Events or Overview tab and press Return. The clip gains a message lane,
shown after the Surface's rows, and you place hits on it as on any row (double-click, Draw Mode).
Every hit on the lane sends its message. With a Surface event's lane or hits, or an envelope lane
or point, selected, the Message row reads out the message that lane sends instead, as text that
takes no typing; Escape clears the selection and brings the field back.

To start a clip from a message, select an empty slot and press `/`: the slot's field opens
holding the slash. Type the message after it and press Return to make a one-bar clip, Loop off,
with that message as its one lane and one hit at its start, in one undo step. Escape, or nothing
typed past the slash, leaves the slot empty. A message that doesn't parse stays in the field,
outlined, with the reason in the status bar. A clip with no name shows its message as its name.

A message is an address, then its values, separated by spaces: `/trig/gain 0 1 2000`. `1` is an
Int, `1.0` a Float, `true` and `false` Bools, `#FF8800` a colour, and anything else a String; quotes keep a String
that would otherwise read as one of those, or that holds a space (`"1"`, `"two words"`). The address
sits under the Paths of the output, groups and track, which the field shows dim before it;
`abs /bop/master 0.8` skips every Path. To change a message, select its lane (by its header or one
of its hits), edit the field and press Return: every hit follows. To clear one, select its header
and press Delete: the lane and its hits go, in one undo step. Message lanes copy, paste and drag
to a new order by their headers, as envelope lanes do. Hits on the same beat send top lane first.
[examples/messages.qtable](examples/messages.qtable)
has a few to try.

Each hit has a **Chance**, as each note has in Live: a whole percentage in the strip under the
lanes, after the hit's values. At 100 %, where a new hit starts, it sends every time. Lower, it sends
that often, drawn again on each pass and each launch, and the same launches after loading draw the
same hits. [A hit's chance](docs/expressions.md#a-hits-chance) tells how it draws.

### Scripts

A clip can also hold a **script**: rhythms, notes, chords and curves written as rows of text, in the clip editor's Script tab.

```
x... x... x... x...   /kick 1
```

That is four kicks to the bar. [docs/scripts.md](docs/scripts.md) starts from a first beat in five lines,
[examples/scripts.qtable](examples/scripts.qtable) shows rows one idea to a scene, and the Browser has eight scripts to drag onto a track.

### Triggers

For many fixed messages that you pick by position, a track can hold a **Triggers** device: a list
of messages, one per row (up to 128), that clips hit and a click, a note or a key fires. Drag
Triggers from the Browser (⌥⌘B), where it sits under the Control Surface, onto a clip track.

Collapsed, each row is a pad: click anywhere on it to send its message. The line under the rows reads what the row under the
pointer sends, or else the one you last clicked. A row flashes as it fires, whether you, a note, a key or a clip fired
it. In a long list the scrollbar has a tick for each row, which lights too. A row that fired and had nothing to send keeps
a red outline until it next sends or you retype it.

Expanded (▶ on the title bar), only a row's number is a pad, and its text is for typing. Type a new message at the foot of
the device and press Return to add a row. A brace group with `..` or a comma outside brackets and
quotes makes a row for each value: `/{0..48}/debug/id` makes 49 rows. Other groups stay for the row
to read; `{intro}` alone is refused as a plain value that needs no braces. In MIDI Map Mode, click the heading
above the rows and press the pad for the first row, and each note above it fires the row that far down the list.
[docs/triggers.md](docs/triggers.md) tells the rest, and
[examples/triggers.qtable](examples/triggers.qtable) holds a list of 49 debug ids to try.

### Particles

A **Particles** device moves up to 64 points around a room and sends where each one is, many times a second, for as long as
qtable plays. Drag it from the Browser onto a clip track, choose a motion (**Drift**, **Bounce**, **Orbit** or **Flock**) and press Play.

The picture shows the room to scale. Drag the cross to move the centre and the square on the ring to change how far from it the points
start, or in Orbit how far out they circle. A solid ring holds the points; a dashed one, marked **start**, only says where they
appear. **Clear points** makes them all leave, and stays down until you press it again to bring them back.

The line at the foot reads the message each point sends and the most that go out in a second. Point at a point in the picture, and it
reads that point's message with its values now. While nothing goes out, it says why.

Open the device (▶ on the title bar) to change the messages. There are three: **Update** goes for every point at the Rate, **Start** when a point
appears and **End** when one leaves. Click an address or an argument to change it on the row below. An argument carries something of the point's,
such as its id, x or y, or a constant. The room's bounds, which are also the numbers sent, stand at the left.
[examples/particles-small-groups.qtable](examples/particles-small-groups.qtable) and
[examples/particles-large-groups.qtable](examples/particles-large-groups.qtable) are sets to try.

### Device presets

Control Surface, Particles, Triggers and Remap can each be kept as a preset: a `.qpreset` file holding the one
device and the Output it sends to. To make one, right-click the device's title bar and choose **Save Preset**.
It takes the device's name, with a number if that name is taken, and the Browser opens on it.

In the Browser, ▶ beside a device opens its folders and presets. Drag a preset onto a track or into a
chain, or select a track and double-click the preset or press Return. Loading sends nothing: the values go
out when you move a control or press Play. On a Mac, double-clicking a `.qpreset` file in Finder loads it onto a track of its own.

The Browser shows what is on disk, in `Documents/qtable/User Library/Presets`. Right-click a row for **Show in
Finder** and sort the files there; the Browser lists them again when you come back. A dim row can't load, and
its Info View says why. [docs/presets.md](docs/presets.md) tells the rest: what each kind of preset holds, where
a loaded one sends, how to sort your library, and the presets that ship for driving Ableton Live
through AbletonOSC, and Resolume.

### The device chain

A track's devices sit in a chain, read left to right, and any device goes in any gap: drag it from
the Browser or along the chain, and it lands where the insertion bar shows. The Browser lists them
by what they do. **Sources** add messages: the Control Surface, Triggers and Particles, a generator
that sends by itself. A source needs a track with clips; on a group, an output or Main the drop is
refused and the status bar says why ("Particles needs a track with clips"). **Processors** work on
what passes, and go on any chain:

- **Remap** scales the numbers of the messages you pick, and can send them to another address. A pad that sends 0 to 1
  leaves as pixels.
- **Delivery** lets a value go on only when it has changed, and can say it again for a network that loses messages, or
  say everything once more for a receiver that has restarted.
- **Monitor** shows what reaches it.

**Modulators** send nothing and change no message: they move controls. The **LFO** takes any slider, dial or number box
in the set up and down round the value you gave it. Right-click a control and choose **New LFO** to try it.
[docs/modulators.md](docs/modulators.md) tells the rest, and [examples/modulators.qtable](examples/modulators.qtable)
shows it, one idea to a track.

A message passes its own track's processors, then those of its groups, the inner group first, then Main's, then those
of the output it leaves by. [docs/processors.md](docs/processors.md) says which one to use for what, and where to put it.
[examples/processors.qtable](examples/processors.qtable) shows Remap and Delivery at work, one idea to a scene, with a Monitor after each.

A device sees what sits to its left. On a track, a Monitor shows the clip's own messages and what
the devices to its left send: put it straight after Particles and it shows Particles alone, put it
last and it shows the whole track. It shows each message as it reaches that place, just before it is
sent, and keeps what it has when you move it. Its Info View says what it shows and names the devices
after it.
On a group, an output or Main every message comes in at the left, so a Monitor there shows them all, as the Remaps and
Deliveries to its left have left them: put one before a Delivery and one after it to see what was held back. A device
added without a gap (a double-click in the Browser, a drop on a track's header, an import) lands
after the last source if it is a source itself, else at the end, so a Monitor added that way sees
the whole track.

To watch messages without adding a device, open the Browser's column (⌥⌘B) and choose its **Monitor** tab:
it shows what the selected track, group, output or device sends, or everything when a scene or Main is
selected. **Hold** keeps it where it is.

### Capture to a clip

To keep how a device looks now, capture it into a clip. Right-click the device's title bar and choose
**Capture to New Clip**: a one-bar clip, Loop off, named after the device, holds the current value of
each of its controls, Device On and variables included, as one flat envelope each. What a
capture takes is the value the control shows: while an envelope plays it is the envelope's value, after
the clip stops the value it held, and a value you turned by hand is the hand's. Launching the clip sends
every value on its launch beat, changed or not, and brings the device back to that state. The capture
sends nothing itself.

The clip goes in the selected slot on the device's track if it is empty, else the next free slot below
it, else a new scene at the bottom. The new clip becomes the selection while the Detail View stays on
the devices, so a second capture lands in the slot below the first. With several devices selected, one
clip named after the track holds them all. The row is unavailable for a device with nothing beyond
Device On (a Monitor) and on a track without clips (an Output or Group), where Info View says why.

One control can be captured on its own: right-click a parameter's control (a Surface's, a
variable's cell, a Particles control) for **Capture to Selected Clip**, shown when a clip is selected
on that control's track, else **Capture to New Clip**. A capture into a selected clip replaces that
control's envelope and leaves the rest of the clip alone, so three right-clicks build a clip that
sets three values: the first makes the clip and selects it, the next two add to it. If you had turned
the control by hand over the clip playing on its track and capture into that clip, the control follows
the clip again, at the same value. The status bar says what went in, and each capture is one undo
step. [examples/particles-small-groups.qtable](examples/particles-small-groups.qtable) ends with a capture
scene to launch and look at.

### Half and double speed

To slow a clip down or speed it up against the tempo, select it and use **Speed** in its Clip section, at the
left of the Detail View. **Half** makes the clip take twice as long, and **Double** half as long. Each press
changes the whole clip, whatever is selected in it, and is one undo step.

- **What moves:** every hit and envelope point, Start, End and the loop. Unlinked envelopes move too, with
  their own markers and loops. Curves and paths keep their shape.
- **What stays:** the values, each hit's chance, the launch settings, an Unlinked Follow Action's time, and the
  text of messages. `{clip.beat}` goes on counting real beats: changed while the clip plays, it is
  scaled with the clip at that moment, then counts on. A length you typed, such as `{ms(0.75)}`, stays that length.
- **A clip that is playing** goes on from the same point of its content at the new speed, with every hit sent
  once. An undo keeps its place too.

Half always comes out exact. Double can meet a time that has no exact half, because times are whole ticks, 960
to a beat. A hit or point there moves half a tick earlier, and the status bar says how many did. Double changes
nothing, and the status bar says why, when a marker has no exact half or when two points of one envelope would land
on the same tick. A one-bar clip in 4/4 can be doubled eight times before that.

### Expressions in messages

Braces in a message hold an expression, worked out again at each send: `/{pick(0..48)}/debug/id`
lights one of 49 boxes per hit, `/trig/gain {rand(0.2, 0.8)}` sends a different gain each time, and
`/cue/go {step(1..8)}` counts up. Expressions do arithmetic too: `/note {60 + pick(0, 3, 7, 10)}` sends
a chord tone and `/{pick(0..3) + 1}/go` reaches boxes 1 to 4, and functions such as `clamp`, `scale` and
`round` shape a number: `/vel {round(scale(rand(0, 1.0), 0, 1, 40, 127))}`, while `/strobe {chance(25)}` sends
`true` about one hit in four and `/{hit.n % 8}/on` walks boxes 0 to 7, one per hit. Reads of time give
waves: `/pos {cos(clip.phase)} {sin(clip.phase)}` goes once round a circle on each pass of the clip, and
`/delay/time {ms(0.75)}` sends a dotted eighth in milliseconds at the tempo of the moment. Type them in the Message field or straight into an empty slot after
`/`, as any message, or in a Triggers row. A message lane or row may hold a block of up to 16 messages,
setters and comments, run top to bottom at each hit: Shift-Return adds a line and Return commits the block.
While you type, a list offers the functions and what the track's Surface holds, each with its type and its value
now: Return or Tab types the lit row ([The list of names](docs/expressions.md#the-list-of-names)).
The lane header shows the message as typed, Info View says what each expression draws from, and the
Monitor shows what was sent.

[docs/expressions.md](docs/expressions.md) is the expression reference: the functions (`pick`,
`shuffle`, `step`, `rand`, `chance` and the `true` form of each that draws; `min`, `max`, `clamp`, `scale`, `round`, `floor`,
`ceil`, `int`, `float` and `abs`; and the maths, `sin`, `cos` and `tan` in cycles, `sqrt`, `pow`, `exp`,
`log`, `pi()`, `mix`, `sign` and `not`; and `ms`, `sec` and `beats`, musical time to clock time and back), arithmetic, the types and addresses they can make, when a
value is worked out and what it shares (draw names, `; name`, link or separate draws), a hit's Chance, several lines, and how Fill differs from
expressions. [examples/random-debug-id.qtable](examples/random-debug-id.qtable) holds a random debug-id lane.

### Read a Surface value in a message

A message can send what a parameter on its track's Control Surface holds:
`/event 0.0 {surface.opacity} 3000` sends the opacity the Surface would send at the hit's beat, as
its own type. Name the parameter by its key, and add an argument's key for a parameter of several
arguments: `{surface.pos.y}`. Right-click a parameter's control on the Surface and choose **Copy
Reference** to get the text, then paste it into the Message field, or type `{surface.` there and choose from the
list of its keys. It works inside a larger
expression too: `/filter {surface.cutoff * 0.5}` sends half of it, `{pick(0, surface.opacity)}` the
value or 0. `{target.opacity}`, the word
qtable 4.5 used when the device was called a Target, reads the same. A reference that comes to name
nothing later stays as typed and sends nothing until it names something again; the status bar says so.
Where two Surfaces on a track have the same key, `{surface("Layer B").opacity}` names the one you mean, Copy Reference
writes it so, and renaming the Surface renames it there too.
`{var.box}` reads the Surface's variable `box`, by name, in an argument or an address:
`/{var.box}/debug/id` goes to the box the Surface points at, and renaming the variable renames it there too.
`{path.box}`, the word qtable 4.6 used, reads the same.
[References](docs/expressions.md#references) in the reference tells which value is read, its type,
and where a reference can and can't stand.

### Write a Surface value from a clip

A line that starts with a Surface value and holds an `=` is a setter: `surface.gain += 0.1` in a message lane or a
Triggers row nudges the control at each hit, `surface.blend = screen` chooses an option, and `var.box = 12`
points the Surface at another box. The control moves as it does under your hand, and its parameter sends. With
`/cue/go {surface.cue}` on the line below `surface.cue += 1`, each hit sends the next cue. What a clip writes is
never saved with the set. See [Setters](docs/expressions.md#setters).

[examples/surfaces.qtable](examples/surfaces.qtable) shows this in seven scenes, each with a track of its own. Launch them one at a
time and watch the Monitors:

- **Cue**: a setter between two messages, so each hit sends the old cue number and then the new. This track sends to three
  outputs, one on time, one 100 ms late and one 100 ms early. So each hit makes nine messages: three to each output (the two
  and the control's own), with the same numbers on all of them.
- **Order**: the same in three lanes. Drag the setter's lane up or down while it plays to change what the others send.
- **Setter over an envelope**: a setter takes Gain from the clip's ramp, until Re-Enable Automation or the next launch.
- **Surface controls**: setters step an Enum, flip a Toggle and point a second Surface at box after box.
- **Rows**: a Triggers row that counts up at each press, and a second that the clip hits.
- **Time and maths**: a sine over the clip, a count of hits, a length in milliseconds, two draws linked by name and a
  hit's Chance.
- **Two Surfaces**: one message reads both by name, and a setter names the one it moves.

### Import a receiver

If the receiver publishes an OSCQuery namespace, qtable can build its Control Surfaces for you:

1. Open the Browser (⌥⌘B). Under **Receivers**, a receiver that advertises itself on the network
   (OSCQuery's `_oscjson._tcp`) lists itself: click its row. Otherwise type its address
   (`host:port`) in the field just under the Receivers heading and press Return. Its namespace
   opens in place; ▶ or a double-click opens a container. On the receiver's own row, ▶, a double-click or
   Return opens it and closes it again.
2. Rows that would make nothing read dim: point at one and Info View says why. Point at the
   receiver's own row for the notices about guesses qtable made.
3. Drag a row onto a track (or select the track and press Return on a row inside the receiver, or
   double-click a method's row) to import that part of the namespace as a Surface. The receiver's own row,
   dragged onto a track, imports all of it. The track routes to an Output
   that already sends to the receiver, or to a new one made from it, and one undo takes it all
   back.
4. Right-click a row to choose how it imports onto the selected track. **Import** does what a drag does: every
   address as the receiver gives it. **Import Relative** makes a Surface whose Target Path is the row's
   address, `/seat/3` say: type `/seat/7` there and it drives seat 7. **Import Relative with
   Variable** makes the Target Path `/seat/{seat}`, with a [variable](#variables) that reaches
   every sibling shaped like the row. Info View says what each would do, or why it can't.
5. To send to the receiver without importing anything, drag its own row among the Outputs or to the empty
   space right of the last track, or right-click it and choose **Add as Output**. That makes an Output at
   its address and goes to it, or goes to the one the set has; no track is routed yet. A receiver you
   haven't opened is asked for its address first. An import later uses that same Output.

An app that takes OSC but publishes no namespace, such as Resolume, lists itself there too if it
announces its port on the network (`_osc._udp`). Its row has no ▶, since there is nothing to open.
Double-click the row, press Return on it, right-click it and choose **Add as Output**, or drag it anywhere
among the Outputs or to the empty space right of the last track, to make an Output at its address and go to it; no track is routed yet.
If the set has that Output already, you go to that one.
Or drag the row onto a track or a group: it sends to that Output, new or already there, as well as where it sent before, and one undo takes it back.
The words beside the pointer say which it will be. The track's Surfaces send their values to it
at once, as when you tick an Output in its route. A track that sent where its group does sends only to the
app from then on. The row goes when the app quits.
Controllers that announce a port show there as well.

Importing a namespace sends nothing: not the import, its undo or redo, nor opening the set. A value goes out
when you change it, and Play sends every value, unless you turn off **Send at Play** at the foot of
the Surface's editor: then a value goes only when its control moves. An address the receiver reports no usable current
value for becomes an event, not a parameter. The same import runs from the command line with
`qtable import` ([docs/cli.md](docs/cli.md)), whose `--relative` and `--variable` do what the
menu's relative imports do. It can also give each sibling a track and a Surface of its own.
Where the receiver marks its values as a place or a colour, they come in as an XY pad or a Swatch.
If you write receivers, [docs/oscquery.md](docs/oscquery.md) says what qtable reads from a namespace and how to make it import well.

### Share a definition

A Control Surface's definition (its events and parameters) belongs to the Surface unless you share
it: duplicating or pasting a Surface gives the copy a definition of its own. A relative import
onto several tracks from the command line,
or **Use Definition…** in a Surface's right-click menu, makes several Surfaces use one definition.
The Target Path stays per Surface. Once a definition is shared, the Surface's editor shows its name at
the left, under "Definition · 3 Surfaces", and an edit to the definition changes every
Surface that uses it, in one undo step. **Make Unique** in the same menu gives a Surface a copy of
its own.

### Variables

One Control Surface can reach many receivers that differ in one part of their address, such as boxes
`/0` to `/48`. In an expanded Surface, press **+ Var**, under the controls: it adds a variable `var` with values
`0..3` and puts `/{var}` at the end of the Target Path, where it flashes. Click its name, at the left of the controls, to select it. Then you can
rename it, which rewrites its braces in the Target Path, or to change its Values: ranges and
names separated by commas, in order. `0..48` is a whole-number range, `strings, brass, all` three
names, and `0..48, all, g1` the 49 numbers then two names. The first value is the default, and no
value may appear twice (a range holding 5 and a name `5` collide). A range may run backwards:
`48..0` lists 48 down to 0. Alone, it turns its control over: the control's low end sends 48 and
its high end 0, so a rising envelope walks the receivers downwards; among other parts
(`3..0, all`) the dropdown lists 3, 2, 1, 0, all in that order. Braces may sit anywhere in the
Target Path (`/kites/{box}/in`, `/box{n}`), and nowhere else. To use a variable only in an argument or a message,
select it and press **Remove from Path**: its braces go, and it stays.

On the face, a variable that is one range has a number with **−** and **+** beside or under it: each press takes the value before or after
this one. Named values have a dropdown or a list. Changing a variable sends nothing.

Each hit then sends to the address its variable's value gives. In the clip editor, the hit row's
**Variables** group, before its arguments, pins a value for the selected hits (several at once if
several are selected), and the lane labels each pinned hit with it. A hit left empty follows the
Surface: it takes the value of the variable's control on the face, which an envelope or a mapping
can move, so a stepped envelope from 0 to 48 walks 49 following hits across 49 boxes. With names
among the values the control is a dropdown of every value in order, and an envelope steps through
them in that order. Info View
shows a hit's resolved address when you point at its field there.

A parameter under a variable path (a gain at `/{box}/gain`) follows the variable too: each time it
sends, it goes to the box the variable holds at that send's beat, so a track delay shifts the two
together, as it does a hit. Moving the variable sends nothing by itself: a gain held at 0.5 while
`box` steps stays quiet, and its next change is heard at the box current then, so a gain envelope
beside a stepped `box` envelope sets each box in turn. Sends that repeat a value (Play, Every
Frame, Refresh) go only to the box current then; the others keep the last value they were sent.
A Surface still holds one value per parameter; to keep a different value at each box, give each
box a track of its own.

A variable can fill an argument too, for a receiver that takes the number there:
`/live/track/set/volume 3 0.85`. Click the argument in the editor's message and choose **Variable** in its Control menu. It
then takes the Surface's variable of its own name, or a new one, and the menu beside Control lists
the others that fit, then **New Variable**. A number takes a variable of whole numbers, a String any,
and a Bool none. The argument's box leaves the face, and the variable's one box, at the left,
serves every argument that takes it. An event or parameter with such an argument names the variable beside its
own name, in braces: `{track}`, or `{track scene}` for two. Long names are shortened to fit. Select the variable,
or point at it on a collapsed Surface, and its name lights up on every entry that uses it. A variable in the
Target Path adds no such mark, since it reaches every entry under that path.
A hit follows the variable or pins its own value, as it does for an address.
The argument keeps its own control and values, and has them again when you choose another Control.
A parameter keeps at least one argument with a control; an event need not. On Surfaces that share a
definition each has its own value for the variable, and renaming it on one renames it on all.

### Track Delay

**Track Delay**, on each track's strip, moves everything the track sends, in milliseconds: later for a receiver that is too
quick, or earlier, with a negative number, for one that is slow. Groups, outputs and Main have one too, and they add up.

A track that sends early changes clips early as well, whether you launch the next clip or a follow action does. For that, qtable
carries a follow action out ahead of its beat: a scene's by as much as the earliest track in the set, and a clip's by as much as
its own track sends early, or with the scene's where that is due by the same beat or later. Up to the beat it is then a launch or a
stop that waits, as one of yours does, and the last to ask wins:

- Launch a clip on the track, or stop it, and yours holds, at the time it would have without the follow action or sooner. Stop
  All Clips and Cancel Scene Launch drop a scene's tempo with its clips.
- Launch a scene by hand in the last moment before a scene's follow action, and it replaces the action on the tracks where
  your scene has a clip or a stop button. On the others the action's own stop or clip still comes.
- Turn Follow Actions off, or undo turning them on, and it is taken back: the clips play on. Turn them on again before the beat, and
  it goes after all.
- A message already sent early stays sent. The hits the playing clip was held back from go at once, a burst where the
  track sends very early.
- A clip you had launched, or a stop, for later than the beat gives way when the follow action is carried out. Turning Follow
  Actions off doesn't bring it back.
- An edit to the follow action, or to Track Delay, comes too late for it.

In a set where nothing sends early, a follow action is carried out on its beat.

### Settings

**Settings**, at the top beside Save As, opens with ⌘, too. What you choose there is kept on this computer, not in the set. Its tabs
stand at the left; a click chooses one, and so do the Up and Down arrows.

- **MIDI** lists the MIDI input ports. Switch **Remote** on for a port to let its controller drive qtable.
- **Display** has three choices. **Zoom** draws everything at 75, 100, 125 or 150 %; the window keeps its size, so
  a larger zoom shows less at once. **Theme** is Dark or Light. **Meter** picks what every strip's meter draws:
  Peak and flow, Address bands, or Score.
- **Launch** has **Select on Launch**, on at first: launching a clip or a group's slot, from the grid or by a mapped
  pad or key, selects it, and the Detail View shows it. A click on a scene's launch button selects the scene. Switch it
  off, and a launch leaves the selection and the Detail View as they were, so you can go on editing one clip while you
  play others. A click on a launch button still takes the keyboard from a field you are typing in, and what you typed
  is kept. Two things are the same either way:
  a mapped scene button selects nothing, and the mapped **Scene Launch**, which launches the highlighted scene, moves
  the highlight to the next one, so a single button can play the set from top to bottom.

**Score** shows the last two seconds of what a strip sent, newest at the right, and gives each of its first sixteen
addresses a place of its own. One line crosses the box:

- **On the line, and just under it:** a tick for each hit. The orange dots over it are the numbers the hit carried. A white
  flag is a word, which is also written at the top left.
- **Above the line:** a ribbon for each slider, dial or number, as thick as its value; a window for a span; a dot
  each for several numbers in one message. Cyan has a range: the one its Surface declares, or the bounds of a Particles
  device for a point's X and Y. Grey has none.
- **Along the top:** each colour, as a stripe of itself.
- **Below the line:** an XY pad, X thick and Y thin, with the pad itself at the right; and along the floor a switch,
  as a box for as long as it is on.

An address that sends more than 64 messages a second is faint grain. Of the points a Particles device sends at once, the
meter shows the last. **Address bands** has a band for each address, as tall as
it is busy, in the same order from left to right; a colour's band stands on the colour it sent last. Right-click a meter to
see its numbers. In all three an address keeps its place while it is silent. One that an edit left behind, as a changed Path
does, goes ten seconds later.

### The command line

```sh
./qtable play examples/generic-receiver.qtable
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

- [examples/](examples/): sets to open and take apart. The picture at the top is
  [examples/small-show.qtable](examples/small-show.qtable) with its first scene playing.
- [docs/scripts.md](docs/scripts.md): scripts, the rows a clip can hold.
- [docs/triggers.md](docs/triggers.md): the Triggers device.
- [docs/processors.md](docs/processors.md): Delivery and Remap, the devices that work on what passes.
- [docs/modulators.md](docs/modulators.md): the LFO, which moves controls.
- [docs/presets.md](docs/presets.md): device presets and your library.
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
