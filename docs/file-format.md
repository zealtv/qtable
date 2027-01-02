# The set file format

A set (a project) saves as RON text, by convention with the `.qtable` extension. Sets saved before that name was chosen end in `.ron`: they open and save the same way, under their own names. On a Mac, `qtable.app` opens a `.qtable` file you double-click in Finder; open a `.ron` set with the **Open** button, since other programs use that extension too. The first lines of the file name its format:

```ron
(
    version: 35,
    project: ( ... ),
)
```

`FORMAT_VERSION` in `crates/qtable-engine/src/file.rs` holds the number the current build writes. The header is read before the body, so a build that doesn't know a format reports "unsupported project format version N" and never tries to read it.

## What a build reads and writes

- A build reads the formats its release notes say it reads. Up to format 16 every release read every older format, through a frozen reader per format that walked a set forward one format at a time. Format 24 read only itself (formats 17 to 23 existed only in development builds, and no set in production use needed carrying forward, decided 2026-12-06). From 2026-12-15 a release carries a public format forward: format 25 read format 24 through a frozen reader, format 26 (release 4.3.0) read formats 24 and 25, format 27 (release 4.4.0) read formats 24, 25 and 26, format 28 (release 4.5.0) read formats 24 to 27, format 29 (release 4.6.0) read formats 24 to 28, format 30 (release 4.7.0) read formats 24 to 29, format 31 (release 4.10.0) read formats 24 to 30, format 32 (release 4.12.0) read formats 24 to 31, format 33 (release 4.14.0) read formats 24 to 32, format 34 (release 4.15.0) read formats 24 to 33, and format 35 reads formats 24 to 34 through frozen readers (`file/v24.rs` to `file/v34.rs`) as well as its own format 35. It refuses a set from format 23 or earlier with "unsupported project format version N", and reads a set from format 24 to 34 as a set it then saves as format 35. A later format that must open older sets brings a frozen reader for each format it reads.
- No build reads a newer format than its own `FORMAT_VERSION`.
- No build writes an older format. Saving a set always writes the current one. Keep a copy first if you may want to open it with an older build.
- Format 12 was the first public format.
- A later format may add a device kind. Format 16 added the Particles device, format 28 the Triggers device, format 32 Delivery and Remap, and format 34 the LFO.
- A later format may remove something a track stored. Format 15 removed the Mixer device.

## Control Surfaces and their definitions

From format 17 a set keeps each Control Surface's definition (its events and parameters, their paths, and the type, control, range, options and default of each argument) once, in the project's `definitions` list. Each definition has an `id` and a `name`. A Control Surface holds an instance of one, stored as the device kind `Surface` from format 29 (formats 24 to 28 call it `Target`, the device's name until 2026-12-21):

```ron
kind: Surface((
    definition: (1),
    path: "/strings",
    values: {
        ("gain"): {
            ("f1"): 0.75,
        },
        ("cue"): {
            ("f1"): "intro",
        },
    },
)),
```

- `definition` names an entry of `definitions` by its `id`.
- `path` is the Target Path, which the instance keeps, so two Surfaces on one definition may send to different places. An empty path isn't written.
- `values` holds the current value of each argument, by entry key, then argument key: a number for every control but Text (an Enum's option index, a Toggle's 0 or 1), and a string for a Text argument. An argument with no value here reads as its default, and a Surface holding no values doesn't write `values`. A value of the wrong kind for its argument's control, or one for an entry or argument the definition lacks, is an error.

From format 18 a definition, each event and parameter, and each argument may also hold:

- `description`: plain text about the receiver, the entry or the argument. Info View shows it as written; no markup or link in it is interpreted. An empty one isn't written.
- on an event with no arguments, `trigger_encoding`: `Bare` (the default, not written), `Nil` or `Impulse`. A bare event sends an empty argument list. `Nil` sends one OSC `N` argument and `Impulse` one `I`; they are argument tags, not an empty list, which is why a receiver that expects one does not take the bare message. An event with arguments must be `Bare`.
- on an entry imported from a receiver, `source`: `origin` (the receiver's full path and canonical type), `source_type` (the type as the receiver spelled it) and `category` (`Import`, the default and not written, or `User` when someone chose event or parameter).
- on an imported argument, `source`: its `unit`, `extended_type` and `clipmode` when the receiver gave them, `synthetic_bounds` (`Min` and `Max` for the range ends qtable supplied) and `seed_source` (`Observed` when the receiver reported the starting value, `Synthesized` when qtable chose it).

From format 19 a definition made a template (`MakeRelative`) also holds `source`, with `mount`: the receiver path its relative entries sit under (`/strings`). An entry with a relative path that came from a receiver holds its origin's `full_path` relative to that mount (`/p/gain`), so a refresh can read any sibling subtree of the same shape. A Surface using such a definition holds the mount, or another subtree's path, as its own `path`. An empty mount isn't written, nor is a `source` that no one set.

From format 20 an imported definition's `source` may also hold `snapshot`, the record of what the receiver sent:

- `url`: the URL the tree was requested from, as `http://host:port/path`.
- `pick`: the subtree of that tree the user imported, as its address; not written when the whole tree was imported.
- `tree`: the tree reply's text exactly as received. `host_info`: the `?HOST_INFO` reply's text exactly as received; not written when that request failed.
- `fetched_at`: when the tree was fetched, in seconds since the Unix epoch; not written when the client didn't know.

It is a record of one moment, not the receiver's present state, and nothing edits it. A set keeps it once per definition however many Surfaces share the definition.

From format 21 a Surface may declare variables, and place each in its Target Path with braces:

```ron
kind: Surface((
    definition: (1),
    path: "/kites/{box}",
    variables: [
        (key: ("box"), name: "box", values: [Range(0, 48)]),
        (key: ("group"), name: "group", values: [Name("strings"), Name("brass")], value: String("brass")),
        (key: ("seat"), name: "seat", values: [Range(0, 49), Name("all"), Name("g1")]),
    ],
)),
```

- `variables` belong to the instance, never to the definition, so Surfaces sharing a definition each choose their own. Each has a `key`, fixed when it was made, and a `name` (lower-case letters, digits, `_` and `-`); both differ from the Surface's other variables'. A Surface with none doesn't write `variables`.
- `values` is a list of parts, in order: `Range(first, last)`, the whole numbers from `first` to `last`, both included, listed from `first` to `last` (from format 26 `last` may be below `first`: `Range(48, 0)` lists 48 down to 0, and nothing in the stored shape changes), and `Name("all")`, one name, a valid path part without `..`. The values are the parts' values in the order written: `[Range(0, 49), Name("all"), Name("g1")]` holds 0 to 49, then `all`, then `g1`. The first value is the default. A list holds at least one part and at most 256 names. A single `Range` may span any whole numbers; any other list holds at most 1024 values in all, since it is listed value by value. No two values send the same text: a range holding 5 and the name `5` collide, and are an error. Format 23 made this one shape; formats 21 and 22 stored `Range(first, last)` or `Names([...])`, and are refused.
- `value` is the variable's own current value, one of its `values`: what its control on the Surface's face holds. It isn't written at the first value. Hits that pin no value, the bang and parameters under the variable path take it, unless automation moves the variable. A parameter resolves its address each time it sends, at that send's beat; a change of `value` sends nothing by itself.
- `path` may hold `{name}` for any variable the Surface declares: `/{box}`, `/kites/{box}/in`, `/box{n}`. A brace that names no variable, or one left unclosed, is an error. No other path takes braces: from 2026-12-10 a set whose track, group or output Path, event or parameter path, or Particles message address holds a `{` or `}` is refused on load, with a message naming the path (before then such a set loaded and sent the brace as text). Format 21 is unchanged. When a message is sent, each brace is replaced by its variable's value as text (plain digits for a range), so no brace reaches the wire. An absolute entry path ignores the Target Path, and its variables with it.

A hit may pin a value for each variable of its Surface, by key:

```ron
(position: 0.5, definition: (device: (3), key: ("debug-id")), arguments: [], variables: {("box"): Int(2)}),
```

`Int(n)` pins a number in any of the variable's ranges and `String("brass")` a name. A hit that pins none of a variable takes the Surface's value: the variable's `value`, or the value an envelope gives it at the hit's beat; a hit that pins none at all doesn't write `variables`. A pinned key the Surface doesn't declare, or a value outside its variable's set, is an error. A pinned value forms the address and is never sent as an argument.

A Surface's variables also answer as one parameter, `target_path`, with one argument per variable named by its key, so an envelope lane or a mapping can move a variable: `target: (device: Chain((3)), parameter: "target_path", field: ("box"))`. Its values are a single range's numbers, or for any other variable each value's index in order (`[Range(0, 3), Name("all")]`: 0 to 3 for the numbers, 4 for `all`). No entry may take the key `target_path`.

Every device's Device On (a Surface's, a Monitor's or a generator's such as Particles) answers the same way, as the parameter `device_on` with one argument `value` (1 on, 0 off), so a lane or a mapping can switch the device: `target: (device: Chain((3)), parameter: "device_on", field: ("value"))`. The device's `active` holds its stored value. No entry may take the key `device_on`.

An Enum argument holds 1 to 64 options, for an event and for a parameter alike.

From format 27 an event's Float or Int argument with no `range` may take the Toggle or Enum control (decided 2026-12-19): neither shows nor uses a range. Formats up to 26 refused it, and so does the frozen reader of each: a set that says `version: 24`, `25` or `26` and holds one is refused with "control is not allowed for this argument type and range". The frozen format-27 reader takes one. Format 27 adds no stored field for it; the bump only makes a build that reads format 26 report the set as newer, by its header, rather than as invalid. A parameter's number argument still needs a range.

From format 30 an argument may take one of its Surface's variables, and a Surface may stay quiet at Play (decided 2026-12-23):

```ron
// in a definition's event or parameter
(key: ("track"), name: "Track", value_type: Int, control: NumberBox, range: (0.0, 999.0), default: Int(0), variable: "track"),

// in each Surface that uses the definition
kind: Surface((
    definition: (1),
    send_at_play: false,
    variables: [
        (key: ("track"), name: "track", values: [Range(0, 999)], value: Int(3)),
    ],
)),
```

- `variable` holds the **name** of a variable, as the Target Path and a message do. The definition is shared and the variables are not, so every Surface using the definition must declare a variable of that name, each with its own `values` and `value`; a set where one doesn't is an error. An argument that takes none doesn't write it.
- An Int argument takes a variable of whole numbers up to 2147483647, a Float whole numbers, and a String any. A Bool takes none. A variable whose values its argument can't send is an error.
- A parameter keeps at least one argument without a `variable`. An event need not.
- The argument's `control`, `range`, `options`, `default` and `threshold` are still written, as are the Surface's value for it in `values` and each hit's in `arguments`, and must still be valid. They are what the argument goes back to without its variable.
- `send_at_play: false` says the Surface doesn't send its values by itself. It belongs to the Surface, not the definition, and isn't written when true, the default and what every set up to format 29 opens with.

From format 31 one control may play a run of neighbouring arguments of a parameter together, an XY pad for one (decided 2026-12-28). The first argument of the run stores it as `joint`:

```ron
// in a definition's parameter
fields: [
    (key: ("on"), value_type: Int, control: Toggle, range: (0.0, 1.0), default: Int(0)),
    (key: ("x"), value_type: Float, control: Slider, range: (0.0, 1.0), default: Float(0.0), joint: (kind: Xy, takes: Arguments(2))),
    (key: ("y"), value_type: Float, control: Dial, range: (-1.0, 1.0), default: Float(0.0)),
],
```

- `kind` is the control: `Xy`, a pad whose place is X, then Y, `Colour`, a colour (below), or `Span`, a window on one range, low, then high (below).
- `takes: Arguments(2)` counts the arguments it takes, the one that stores it included. They stand next to each other in the parameter's list.
- `Xy` and `Span` take exactly two and `Colour` three or four, each a Float or Int with a `range` and a Slider, Dial or Number box as its own `control`. A `Colour` may also take the one argument that holds a whole colour (below). None of them may hold a `variable`, no argument belongs to two joint controls, and an event's arguments take none. A set that breaks one of these is refused.
- Every argument keeps its own `control`, `range`, `default` and `threshold`, and each Surface its value for each. They say how the argument's number is held and sent, with a joint control or without: the same messages go out either way. Taking the joint control away gives each argument its own `control` back.
- `press: Drag` has a press take the pad's handle where it is and move it as the pointer moves; left out, a press puts the handle under the pointer at once. `release: Spring` sends both arguments' defaults as the hand lets go; left out, the value stays where the hand left it. Only an `Xy` has either.
- `lane` says how a clip automates it. Left out, the control has one lane, and each point of it holds the control's whole value. `lane: Each` gives each argument it takes an ordinary lane of its own.
- An argument without one doesn't write `joint`, and a set up to format 30 opens with none.

A colour says in its `kind` what it is, and holds its `palette` beside it:

```ron
joint: (
    kind: Colour((
        size: Swatch,
        model: Rgb,
    )),
    takes: Arguments(3),
    palette: [(hue: 32.0, saturation: 1.0, brightness: 1.0), None, (hue: 235.0, saturation: 0.85, brightness: 1.0)],
),
```

- `size` is `Swatch`, the colour as a bar over its palette, or `Picker`, the picker itself on the face.
- `model` says what the arguments mean, in order: `Rgb` is red, green and blue, `Hsv` hue, saturation and brightness. A fourth argument is alpha. Each argument's own `range` holds its part from none to all, so 0 to 1, 0 to 255 and a hue of 0 to 360 are all said by the ranges.
- The arguments' own numbers are what is stored and sent. No colour is stored beside them.
- `palette` holds up to eight places, each a colour or `None`. Left out, it is empty, and an `Xy` has none. A colour's `hue` is from 0 to 360, its `saturation`, `brightness` and `alpha` from 0 to 1. An `alpha` of 1 isn't written. A colour here is only one to take: changing it changes no value.

One argument may hold a whole colour (decided 2026-12-28), as an OSC colour or as its hex text:

```ron
// in a definition's parameter: one OSC argument of type r
(key: ("c"), value_type: Colour, control: Colour, default: Colour("#000000FF"),
    joint: (kind: Colour((size: Swatch, model: Rgb, alpha: true)), takes: Arguments(1))),
// in another: the String "#0080FF"
(key: ("c"), value_type: String, control: Colour, default: String("#0080FF"),
    joint: (kind: Colour((size: Picker, model: Rgb)), takes: Arguments(1))),
```

- `value_type: Colour` is sent with the tag `r`: red, green, blue and alpha, eight bits each. `control: Colour` is its only control, and it takes no `range`, `options` or `variable`. A String of a parameter may have `control: Colour` too, and its default must then be a colour's hex text.
- In a parameter such an argument always stores a `joint` of kind `Colour` that takes it alone, with `model: Rgb` and one lane. In an event it stores none.
- `alpha: true` in the `kind` says that the one value holds its alpha. It is always so for `value_type: Colour`. Hex text is `#RRGGBB` without it and `#RRGGBBAA` with it. A colour over three or four arguments never writes it.
- A colour in a hit, a message, a default or a template is `Colour("#RRGGBBAA")`, always with all eight digits. In a Surface's `values` it is the whole number those digits make: `4286578943.0` is `#FF8000FF`.
- Its lane is a `Colour`'s lane, as below: the points hold hue, saturation, brightness and alpha, never that number.
- A set up to format 30 holds none of this. One that does under an older header is refused, with the place that holds the colour named.

A span keeps its two numbers in order:

```ron
fields: [
    (key: ("lo"), value_type: Float, control: Slider, range: (0.0, 1.0), default: Float(0.0), joint: (kind: Span, takes: Arguments(2))),
    (key: ("hi"), value_type: Float, control: Slider, range: (0.0, 1.0), default: Float(1.0)),
],
```

- Its two arguments have the same `value_type` and the same `range`.
- Low is never above high: not in the two `default`s, not in what a Surface holds in `values` (a value left out reads as its default), and not in a point of its one lane. They may be equal. A set that breaks this is refused, as one with a value outside its range is, and the message names the arguments and both numbers: `Span window (lo hi): low 0.8 is above high 0.75`. Put either number right and the set opens.
- With `lane: Each`, the two lanes are ordinary ones and may cross. What is sent is still in order.

See `crates/qtable-engine/tests/fixtures/v31-spans.ron`, which the current writer saves byte for byte.

A mapping may drive a handle of such a control, a part a hand can take hold of that is no argument itself. It names the control by its first argument:

```ron
mappings: [
    (
        id: (1),
        source: Midi((channel: 1, message: Cc(20))),
        control: Handle(
            control: (parameter: (track: (1), device: Chain((1)), key: "glow"), field: ("red")),
            handle: Hue,
        ),
        min: 0.0,
        max: 360.0,
        mode: Absolute,
        takeover: PickUp,
    ),
],
```

- `handle` is `Hue`, from 0 to 360, `Saturation` or `Brightness`, from 0 to 1, or `Chip(0)` to `Chip(7)`, a place of the palette. A chip takes its colour when its note, key or button is pressed, and does nothing while its place is empty. `Slide`, a span's, is where its window stands in the room its width leaves it, from 0 to 1: it moves both arguments and keeps the width.
- The set stores no number for a handle. Moving one reads the colour or the window from the arguments, changes that part, and writes all of them, as a hand does.
- `min`, `max` and the other settings mean what they do for an argument. A mapping to an argument the control takes is an ordinary one, `Argument`, as before.
- A set whose mapping names no such control, or a handle it doesn't have, is refused, as one that names a missing argument is.

The one lane is an envelope whose `target` is the first argument the control takes. For an `Xy`, each of its points holds that argument's number as `value`, and the others in order as `rest`:

```ron
Envelope((
    target: (device: Chain((1)), parameter: "place", field: ("x")),
    points: [
        (time: 0.0, value: 0.0, curve: 0.5, rest: [-1.0]),
        (time: 1.0, value: 0.5, rest: [0.5], way: Smooth),
        (time: 2.0, value: 1.0, rest: [-1.0]),
    ],
)),
```

- `curve` paces every number alike from this point to the next.
- `way: Smooth` runs a curve through the point, its direction half the way from the point before to the point after. Left out, the point is a corner, with straight lines on both sides. So is a smooth point beside a jump, beside a point at the same place, or at an end of the lane, unless the lane (or its part between two jumps) has more than three points and ends at the place where it began. Since the direction comes from the points beside it, adding, pasting or removing a point can move the curve a little on the far side of its neighbours too, outside the range that was written.
- Each number of an `Xy`'s point fits its own argument's range and steps. A set is refused if a point holds too few numbers or too many, or if an argument the control takes after the first has a lane while the control has one.
- An ordinary lane's points write neither `rest` nor `way`, so they read as they did in every format before.

A `Colour`'s one lane holds colours, and not its arguments' numbers. Each point has the hue as `value` and the saturation, brightness and alpha as `rest`, whatever the `model` is and whether or not alpha is sent (decided 2026-12-28):

```ron
Envelope((
    target: (device: Chain((1)), parameter: "glow", field: ("red")),
    points: [
        (time: 0.0, value: 0.0, rest: [1.0, 1.0, 1.0]),
        (time: 2.0, value: 350.0, rest: [1.0, 1.0, 1.0], way: WheelShort),
        (time: 4.0, value: 10.0, rest: [1.0, 1.0, 1.0]),
    ],
)),
```

- The hue is from 0 to 360, the three others from 0 to 1. What is sent is worked out from them by the `model` and each argument's `range` as the clip plays, so changing either changes no point.
- `way` says how the colour goes from this point to the next. Left out it is Direct, a blend whose steps look even (Oklab), held to what a screen can show. `Rgb` takes red, green and blue each on a line of its own. `WheelShort` takes the hue round the wheel the nearer way and `WheelLong` the other, a whole turn where both hues are the same.
- A colour with no saturation or no brightness still stores a hue. A fade that goes round the wheel takes the other end's hue there.
- `curve` paces the whole fade. Two points at one time are a cut.
- A `Colour`'s points can't be `Smooth`, and an `Xy`'s can hold none of the three fades.

Every definition must be used by at least one Surface in the set: a set holding a definition no Surface uses fails to load. A new Surface, and each copy of a Surface, gets a definition of its own.

## Scene tempo and signature

From format 22 a scene may carry a tempo and a time signature, which the transport takes when the scene launches, as Live's scenes do (Live 12 manual, Session View, read 2026-12-10). Each is left out of the file when unset, and an unset one leaves the transport's alone:

```ron
scenes: [
    (id: (1), name: "A", tempo: (120.0), time_signature: (numerator: 4, denominator: 4)),
    (id: (2), name: "B", tempo: (90.0), time_signature: (numerator: 7, denominator: 8)),
    (id: (3), name: "C"),
],
```

- `tempo` takes any positive, finite BPM, as the project's own `tempo` does. Live's scenes take 20 to 999 BPM; qtable refuses neither a slower nor a faster one.
- `time_signature` takes Live's scene range: a numerator of 1 to 99 and a denominator of 1, 2, 4, 8 or 16. A set holding one outside it is refused on load.
- The change happens at the beat the scene's clips start (its launch quantisation boundary), or at once when the transport is stopped. The beat runs on unbroken; a new signature starts its first bar there, and later launch grids and bar numbers count from it.
- A launch also writes the new tempo and signature into the project's `tempo` and `time_signature`, so a save keeps them, as Live keeps the tempo a scene set. That isn't an undo step.

## Preset files

What follows is the file itself; [presets.md](presets.md) says how to use one.

A device preset is a file with the `.qpreset` extension, and inside it is a set in the format above: one track holding the one device, no scenes and no clips. A Control Surface's definition is in `definitions`, and the Outputs the device's track sends to are in `outputs`, with the track's `route` naming them. Nothing about it is a format of its own: it carries a set's `version`, an older one reads as an older set does, and it opens as a set. The extension only says what the file is for; the loader never reads it.

- A preset is the first device of the file's first track. Anything else in the file is ignored, so a set renamed to `.qpreset` offers that device.
- Control Surfaces, Particles, Triggers and Remaps have presets. A Monitor, a Delivery and an LFO have none, and a file whose first device is one is refused as a preset.
- It holds the whole stored device: its name, its Device On switch, whether its editor shows, and its settings and values. It leaves out clips, envelopes, hits and mappings, the Path of the track the device was on, and an imported definition's `snapshot`; the definition's `mount` and each entry's `source` stay.
- An Output keeps its name, Path, latency, destination and output stage. A track that sends to Main names no Output for it: every set has its own Main.

Loading one copies the device onto a track, a Control Surface with its own copy of the definition. For each Output the preset names, the track is routed to the set's Output with that name, else to the one with the same host and port, else to a new one made from the preset. Main stands for an Output that no Output of the set has the name of, when the track already sends to Main and Main has the same host and port; when it stands for all the preset names, the route stays as it is. The Outputs the track already sent to stay, except on a track that follows its group (`route: Group`), which takes the preset's Outputs alone. A preset that names none leaves the route alone. A set doesn't record which preset a device came from, and never reads a preset file when it opens.

Loading a preset doesn't send its values, stopped or playing, and nor does undoing or redoing the load. The Control Surface shows them, and each goes out when its control next moves, or all of them at Play. Nor does the load send the values of the other Control Surfaces on the track to an Output it newly routes the track to. A few things still send by rules of their own, as they do from a device made by hand:

- Turning on a track that was off sends every value on it, a loaded preset's included.
- While playing, a parameter set to Every Frame sends on each frame, an envelope on the track sends as it moves, and a Particles device's points run.
- An Output with Refresh on resends its values at its interval, playing or stopped.

A Control Surface with `send_at_play: false` sends nothing at Play or as its track turns on, and Refresh repeats only a value it has already sent, to the address it sent it to.

A library keeps presets in a folder per device, `Presets/Control Surface`, `Presets/Particles` and `Presets/Triggers`, with any folders inside. A file's name, without the extension, is the preset's name. **Save Preset** on a device's title bar writes one there, named after the device: a `/`, `\` or `:` in the name becomes `-`, and a name already taken gets a number.

## Unknown fields are errors

Every stored type rejects a field it doesn't know (`#[serde(deny_unknown_fields)]`). A hand-edited typo such as `delay:` for `delay_ms:` fails to load with the field named, rather than loading as the default.

One exception: formats 5 to 8 and 14 (and 9 to 13, which read through format 14's shapes) skip a track's `mixer_device`, the Mixer device that format 15 removed, without checking it. Whatever it holds, even an unknown or malformed field, is dropped, so such a set loads where a stricter reader would refuse it. Format 15 and later reject a `mixer_device` field.

Spellings the format has accepted stay accepted (for example `stop_button` for a slot's `has_stop_button`).

## Clip-owned messages (format 24)

A clip's mixed `lanes` list may hold `Message((key: ("m1"), path: Relative("/cue"), arguments: [Float(0.5)]))`.
The key is local to the clip and stays fixed when the message changes. Relative paths inherit the destination,
group and track paths; `Absolute` paths skip them. Message lanes hold at most 16 finite, typed values and no
two lanes in a clip may hold the same message. A clip's hits on one beat send in lane order: the events of
the track's devices, in chain order, then the message lanes in the order `lanes` holds them. Hits stacked in
one lane send in the order `events` holds them.

A message hit uses `(position: 0.0, message: ("m1"))`, naming a lane in that clip, with no arguments or
variable pins. Surface hits keep their `definition: (device: ..., key: ...)` spelling. Exactly one of
`definition` and `message` must be present. See `examples/messages.qtable` for a set with no device.

## The Clip Activator (format 25)

A clip may hold `active: false`, Live's Clip Activator turned off (the Live Object Model's `Clip.muted`). A clip without the field is active, and the writer leaves it out while it is, so a set with every clip active saves as it did in format 24 apart from its `version:` line. A deactivated clip keeps its slot, colour and contents but plays nothing: launching it, or a scene holding it, stops its track at the launch point; follow actions pass over it. The frozen format-24 reader refuses the field. See `crates/qtable-engine/tests/fixtures/v25-clip-activator.ron`.

## Expressions in messages (format 25)

From format 25 a message lane may hold expressions, worked out at each send (decided 2026-12-15). Each is a
function call in braces, stored as the text typed between them (what an expression means is in
[Expressions](expressions.md)):

- In the path, inside the address text: `path: Relative("/{pick(0..48)}/debug/id")`. The address part it
  fills must be a whole number of 0 or more or a name with no space or OSC-reserved character; every value
  it could give is checked when the set loads, as when the message is typed.
- As a whole argument, beside typed values: `arguments: [Expr("rand(0.2, 0.8)"), Int(1)]`. Its
  OSC type is fixed by its text: whole numbers send an Int, a Float among them a Float, names a String.

The functions are `pick(set)`, `shuffle(set)` and `rand(a, b)`, with `truepick`, `trueshuffle` and
`truerand`, and from format 26 `step(set)` (decided 2026-12-16), which has no `true` twin. A `shuffle` takes up to 1024 values; a set over that is refused when it loads. A set lists whole numbers, ranges (`0..48`), Floats
(arguments only) and names, comma-separated, each value once; a `step`'s set may list a value more than once. From format 26 a range may be typed high to low
(decided 2026-12-16): `48..0` holds the values of `0..48`, listed from the first typed to the second, and as another
spelling it draws apart from `0..48`. `rand(5, 1)` takes its bounds in either order too: an Int from 1 to 5, or for
a Float `rand(0.8, 0.2)` from 0.2 up to just under 0.8; equal Float bounds hold nothing and are refused. An
expression stores as its text and `Range` keeps its shape, so no format bump comes with it. The frozen format-25
reader parses expressions by the live grammar, so it takes a backwards range typed by hand into a `version: 25` file; no
format-25 writer saved one, because both parsers refused it then. A build older than format 26 refuses such a set. A lane without an expression stores exactly
as in format 24. A String argument is never read as an expression: `String("{pick(a, b)}")` sends that
text. The frozen format-24 reader refuses both spellings: `Expr` is unknown to it, and a brace in a path is
refused as it always was.

What a send draws is a pure function of the set's `random_seed`, the playing voice, the beat the hit falls
on, the expression's spelling (its text, spaces outside quotes aside: `pick(0..48)` and `pick( 0..48 )`
draw alike, `pick(0..48)` and `pick(0, 1..48)` apart), and the hit's rank among its lane's
hits on the same beat. Not the lane, and not where the expression sits in its message: the same expression
in the same clip on the same beat draws the same value, so `/{pick(0..48)}/opacity 0.5` and
`/{pick(0..48)}/feedback 100` on one beat reach one box, and `/{pick(0..3)}/x {pick(0..3)}` sends one value
twice. A `shuffle` draws from the lane's own count of hits in the voice in place of the beat: its k-th hit
takes the k-th value of a round's order, so each value comes once a round, and two lanes with the same
`shuffle` that hit together stay in step. So the same launches after loading draw the same values, every output draws the same values for one
hit, and editing other hits moves no pick (a shuffle's: none on other lanes). A `step` reads the same count
and nothing random: its k-th hit takes the k-th value of the set in the order typed, wrapping at the end, so
`step(0..3, 2..1)` sends 0, 1, 2, 3, 2, 1, 0… The count starts again at each launch and runs on across the
loop. Two lanes with the same `step` send the same value on a beat only if they hit on all the same beats.
A `step` is text inside a stored String, no new field or variant, so no format bump comes with it. The frozen
format-25 reader parses expressions by the live grammar, so it takes a `step` typed by hand into a
`version: 25` file; a build older than format 26 refuses one ("no function 'step'") unless the version line
refuses it first. `truepick`, `trueshuffle`
and `truerand` also mix in a seed the engine takes
from the system each time it starts, so they differ between sessions. See
`crates/qtable-engine/tests/fixtures/v25-message-expressions.ron`, and `examples/random-debug-id.qtable` for a
set that sends to a random box.

## Track widths (format 26)

From format 26 a track, a group track, an output or Main may hold `width: 208`, its Session View column width in points, saved with the set (decided 2026-12-16). A track without the field draws at the default width (104 points), and the writer leaves the field out while it is unset, so a later change to the default moves every track left alone. The application snaps a stored width to its nearest set size when it draws: 24, 64, 104, 208 or 292 for a track, group or output, and 104, 208, 416 or 936 for Main. A width is view state, as a group's fold and a device's expanded flag are: changing it marks the set as changed and makes no undo step, and an undo leaves it as it stands. The frozen format-24 and format-25 readers refuse the field.

## Lane-name width (format 26)

From format 26 the project may hold `lane_label_width: 300`, the width in points of the clip editor's lane-name column, one width for the whole set, saved with it (decided 2026-12-16). A set without the field draws the column at the default width (148 points), and the writer leaves the field out while it is unset. The application holds a stored width to the range it can draw: at least 64 points, and at most the editor's width less 240 points, so the timeline keeps room. It is view state, like a track's width: changing it marks the set as changed and makes no undo step, and an undo leaves it as it stands. The frozen format-24 and format-25 readers refuse the field.

## The frozen format-24 reader

`file/v24.rs` reads exactly what format 24 holds. It keeps its own copy of each stored type a later format changes, and of every type above it up to the file's root, and reads the rest through the live model. Today the copies run from the file down to the message lane: the file, `Project`, `Track`, `Slot`, `Clip`, `Lane` and `MessageLane`, and a track's devices (the device and its kind).

**The rule:** a field added to a live type later in format 25 must still be refused by the v24 reader. A set that says `version: 24` and holds a field only format 25 knows is refused with the field named, never loaded with it dropped or accepted. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v24.rs`, with every type between it and the root that isn't copied yet, then change the live type. A copy keeps its fields and serde attributes for good; only its `upgrade` step changes, to carry the format-24 shape into the live model. A live type with no copy yet reads a version-24 file as the live type does, so it would take the new field without complaint.

`crates/qtable-engine/tests/fixtures/format-24/` holds sets the format-24 writer saved (the `version: 24` line stays as it is), and tests load each through the frozen reader, compare it with the same text read as the current format, and plant an unknown field in each copied struct.

## The frozen format-25 reader

`file/v25.rs` reads exactly what format 25 holds, on the same terms as the format-24 reader. Today its copies run from the file down to the track: the file, `Project` and `Track`, the types a stored width is likeliest to reshape, and a track's devices (the device and its kind). A track's clips it reads through format 28's copies (`Slot28` and the types under it), so it takes the expression text the format-28 reader takes, and quotes what that reader quotes; the rest below a track (an envelope, a hit's values) it reads through the live model.

**The rule:** a field added to a live type later in format 26 must still be refused by the v25 reader, and by the v24 reader, which keeps its own copies. A set that says `version: 25` and holds a field only format 26 knows is refused with the field named. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v25.rs` (and into `file/v24.rs` where that reader reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

`crates/qtable-engine/tests/fixtures/format-25/` holds sets the format-25 writer saved (the `version: 25` line stays as it is), and tests load each through the frozen reader, compare it with the same text read as the current format, and plant an unknown field in each copied struct. A `width` planted in a track or in Main, or a `lane_label_width` planted in the project, which the current reader takes, shows that the reader reads the track and the project through its own copies.

## The frozen format-26 reader

`file/v26.rs` reads exactly what format 26 holds, on the same terms as the format-25 reader. Its copies run from the file down to the track, with format 26's own fields: the file, `Project` (with `lane_label_width`), `Track` (with `width`) and a track's devices (the device and its kind). A track's clips it reads through format 28's copies, as the format-25 reader does, and the rest below a track through the live model.

**The rule:** a field added to a live type later must still be refused by the v26 reader, and by the v25 and v24 readers. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v26.rs` (and into `file/v25.rs` and `file/v24.rs` where those readers read the type through the live model), with every type between it and the root that isn't copied yet, then change the live type. A rule that lets a set hold what an older format refused (format 27's controls) is kept for the older formats too: `file.rs` applies the old rule to what each frozen reader reads.

`crates/qtable-engine/tests/fixtures/format-26/` holds sets the format-26 writer saved (the `version: 26` line stays as it is), among them `widths.ron`, which holds a track's, Main's and the lane-name width. Tests load each through the frozen reader, compare it with the same text read as the current format, plant an unknown field in each copied struct, and read an unranged Toggle and Enum on a number under each older header.

## The frozen format-27 reader

`file/v27.rs` reads exactly what format 27 holds, on the same terms as the format-26 reader. Format 27 stores the same shapes as format 26, so its copies are the same: the file, `Project` (with `lane_label_width`), `Track` (with `width`) and a track's devices (the device and its kind). A track's clips it reads through format 28's copies, as the format-25 reader does, and the rest below a track through the live model. It keeps format 27's controls: an unranged Toggle or Enum on a number loads.

**The rule:** a field added to a live type later must still be refused by the v27 reader, and by the v26, v25 and v24 readers. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v27.rs` (and into each older reader that reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

`crates/qtable-engine/tests/fixtures/format-27/` holds sets the format-27 writer saved (the `version: 27` line stays as it is), among them `widths.ron` and `unranged-choices.ron`, which holds an unranged Toggle and Enum on a number. Tests load each through the frozen reader, compare it with the same text read as the current format, plant an unknown field in each copied struct, and plant one in the project and a track of each older format's `messages.ron`, which every frozen reader refuses.

Format 28 is the format that Triggers and target references store into (decided 2026-12-20, so that both ship on one format). Its Triggers device kind is a variant of the stored device kind, so each frozen reader (formats 24 to 27) reads a track's devices through its own copies of the device and its kind, and refuses a Triggers device in a set whose header names its format.

## The frozen format-28 reader

`file/v28.rs` reads exactly what format 28 holds, on the same terms as the format-27 reader. Format 28 shipped in release 4.5.0 with the Triggers device kind, and takes a target reference as text inside a stored expression. Its copies run from the file to the device kind: the file, `Project`, `Track` and a track's devices (the device and its kind, Triggers included), so the next format can add to a track or a device, or to a device kind, with this reader refusing it. Format 29 brought copies of a clip's types and of a message lane and a Triggers row (below); a Control Surface and the definitions it reads through format 29's copies (below); what has no copy it reads through the live model, and the first change to one of those types brings its copy here.

**The rule:** a field added to a live type later must still be refused by the v28 reader, and by the v27, v26, v25 and v24 readers. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v28.rs` (and into each older reader that reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

`crates/qtable-engine/tests/fixtures/format-28/` holds format-28 sets (the `version: 28` line stays as it is). The format-28 writer saved six of them, `triggers.ron` and `message-references.ron` among them; `path-variables.ron`, `unranged-choices.ron` and `widths.ron` are the format-27 fixtures with the header changed, since format 28 changed no shape they hold. Tests load each through the frozen reader, compare it with the same text read as the current format, plant an unknown field in each copied struct, and plant one in the project and a track of each older format's `messages.ron`, which every frozen reader refuses.

Format 29 gave a hit its chance, so the copies now run down a clip too: `Slot28`, `Clip28`, `Lane28` and `Event28`, a hit without `chance`. The format-24 reader reads its hits through `Event28`, and formats 25 to 27 read clips through `Slot28`, so each of them refuses a hit that holds `chance`. The copies of a message lane and a Triggers row (`MessageLane28`, `TriggerRow28`) quote each bare set item that the grammar of 2026-12-21 would read as arithmetic or a reference (`pick(1/4, 1/8)`, `pick(hit.wav, a)`), then parse the text by the live grammar.

Format 29 is the format release 4.6.0 stores into (decided 2026-12-21, so that its stored changes ship together), and the frozen readers for formats 24 to 28 refuse what it added.

From format 29 the device that formats 24 to 28 stored as `kind: Target((…))` is stored as `kind: Surface((…))`: the Target device became the Control Surface (decided 2026-12-21). The fields inside are unchanged, and so are `target_path`, the parameter its variables answer under, and an envelope lane's `target:`, which names what a lane drives on any device. The frozen readers turn `Target` into `Surface` on the way in, and a device or definition named "Target", the name a new one had, opens named "Control Surface"; a name the user typed stays. Format 29 takes no alias: a version-29 file holding `Target((` is refused, so each format has one spelling.

From format 29 a track's `devices` may stand in any order (decided 2026-12-21). The stored shape is unchanged. Up to format 28 a chain had to keep its devices in category order (Particles, then Targets, as Control Surfaces were called then, and Triggers, then Monitors), which stays a valid order, so a format-24 to format-28 set opens with each chain as it was saved. Placement stays: a Control Surface, a Triggers device or Particles only on a track that holds clips, a Monitor (from format 32 a Delivery and a Remap too, and from format 34 an LFO) on any chain. The order is the order a track's messages pass the chain in: a Monitor on a track shows the clip's own messages and what the devices stored before it send, so moving a device across it changes what it shows and nothing else. A Delivery and a Remap act on the same messages a Monitor in their place would show, so moving a device across one of them changes what is sent.

## The frozen format-29 reader

`file/v29.rs` reads exactly what format 29 holds, on the same terms as the format-28 reader. Format 29 shipped in release 4.6.0. Its copies follow the two chains format 30 changed: from the file to a Control Surface (the file, `Project`, `Track`, the device, its kind and the Surface), and down a definition (the definition, its events and parameters, and their arguments). What has no copy, a clip and its hits and messages among them, it reads through the live model, and the first change to one of those types brings its copy here.

No format from 24 to 29 changed a Control Surface or a definition, so the readers for formats 24 to 28 read both through these copies, and each refuses `variable` and `send_at_play`. A set from any of them opens with no argument taking a variable and `send_at_play` true. The names that formats 24 to 28 gave a new device ("Target") are still changed as those sets open; in format 29 that name was typed, so it stays.

**The rule:** a field added to a live type later must still be refused by the v29 reader, and by the older ones. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v29.rs` (and into each older reader that reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

`crates/qtable-engine/tests/fixtures/format-29/` holds sets the format-29 writer saved, and `abletonosc-track.ron`, an AbletonOSC preset laid out by hand (the `version: 29` line stays as it is). Tests load each through the frozen reader, compare it with the same text read as the current format, check that it saves with only its header changed, plant an unknown field in each copied type, and give each frozen reader a set that holds `variable` or `send_at_play`, which it refuses. `v30-argument-variables.ron`, beside that directory, holds both, and the current writer saves it byte for byte.

## The frozen format-30 reader

`file/v30.rs` reads exactly what format 30 holds, on the same terms as the format-29 reader. Format 30 shipped in release 4.7.0. Its copies follow the three chains format 31 changed: from the file and `Project` down a definition to its events' and parameters' arguments, down a track, its slots and clips to an envelope's points, and to a mapping and what it drives. What has no copy, a device or a message lane among them, it reads through the live model, and the first change to one of those types brings its copy here.

It keeps an argument's `variable` and a Surface's `send_at_play`, and refuses `joint`, a point's `rest` and `way`, and a mapping to a `Handle`, as every older reader does.

**The rule:** a field added to a live type later must still be refused by the v30 reader, and by the older ones. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v30.rs` (and into each older reader that reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

`crates/qtable-engine/tests/fixtures/format-30/` holds sets the format-30 writer saved (the `version: 30` line stays as it is). Tests load each through the frozen reader, compare it with the same text read as the current format, check that it saves with only its header changed, plant an unknown field in each copied type, and give each frozen reader a set that holds `joint`, which it refuses. `v31-joint-controls.ron`, beside that directory, holds one, and the current writer saves it byte for byte. `v31-handle-mappings.ron` does the same for a mapping to a `Handle`, `v31-paths.ron` for an `Xy`'s lane, `v31-colour-lane.ron` for a `Colour`'s, and `v31-colour-type.ron` for colours held by one argument. The types those add their values to have no copy in the older readers, so `refuse_colours` in `file/v30.rs` looks for a colour in every set read under an older header.

## The frozen format-31 reader

`file/v31.rs` reads exactly what format 31 holds, on the same terms as the format-30 reader. Format 31 shipped in release 4.10.0. Its copies follow the two chains format 32 changed: the file, `Project`, a track, and a track's devices (the device and its kind); and a mapping with what it drives. The format-30 reader reads a track's devices through the same copies. What has no copy, a definition or a clip among them, it reads through the live model, and the first change to one of those types brings its copy here.

**The rule:** a field added to a live type later must still be refused by the v31 reader, and by the older ones. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v31.rs` (and into each older reader that reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

`crates/qtable-engine/tests/fixtures/format-31/` holds sets the format-31 writer saved (the `version: 31` line stays as it is). Tests load each through the frozen reader, compare it with the same text read as the current format, check that it saves with only its header changed, plant an unknown field in each copied type, and give each frozen reader a set that holds a Delivery, a Remap or a mapping to `SendAll`, which it refuses. `v32-processors.ron`, beside that directory, holds all three, and the current writer saves it byte for byte.

Format 33 gave a Triggers row a field, so this reader and the format-29 and format-30 readers read a Triggers device through format 32's copy of it (below).

## The frozen format-32 reader

`file/v32.rs` reads exactly what format 32 holds, on the same terms as the format-31 reader. Format 32 shipped in release 4.12.0. Its copies follow the one chain format 33 changed: the file, `Project`, a track, a track's devices (the device and its kind), and a Triggers device with its rows. A row kept one shape from format 29 to format 32, so the readers for formats 29 to 31 read a Triggers device through the same copies; format 28's has its own. What has no copy, a definition, a clip or a mapping among them, it reads through the live model, and the first change to one of those types brings its copy here.

**The rule:** a field added to a live type later must still be refused by the v32 reader, and by the older ones. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v32.rs` (and into each older reader that reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

`crates/qtable-engine/tests/fixtures/format-32/` holds sets the format-32 writer saved (the `version: 32` line stays as it is). Tests load each through the frozen reader, compare it with the same text read as the current format, check that it saves with only its header changed, plant an unknown field in each copied type, read a Triggers preset of each format from 28 on, and give each of those readers a row that holds `on_stop`, which it refuses. `v33-stop-rows.ron`, beside that directory, holds two such rows, and the current writer saves it byte for byte.

## The frozen format-33 reader

`file/v33.rs` reads exactly what format 33 holds, on the same terms as the format-32 reader. Format 33 shipped in release 4.14.0. Its copies follow the one chain format 34 changed: the file, `Project`, a track, and a track's devices (the device and its kind). What has no copy, a definition, a clip, a mapping or a Triggers device among them, it reads through the live model, and the first change to one of those types brings its copy here.

**The rule:** a field added to a live type later must still be refused by the v33 reader, and by the older ones. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v33.rs` (and into each older reader that reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

`crates/qtable-engine/tests/fixtures/format-33/` holds sets the format-33 writer saved (the `version: 33` line stays as it is). Tests load each through the frozen reader, compare it with the same text read as the current format, check that it saves with only its header changed, plant an unknown field in each copied type, and give each frozen reader a set that holds an LFO, which it refuses. `v34-lfo.ron`, beside that directory, holds one, and the current writer saves it byte for byte.

## The frozen format-34 reader

`file/v34.rs` reads exactly what format 34 holds, on the same terms as the format-33 reader. Format 34 shipped in release 4.15.0. Its copies follow the one chain format 35 changed: the file, `Project`, a track, a slot and a clip. The format-31, format-32 and format-33 readers, whose clips were the same, read theirs through the same copies. What has no copy, a device, a definition, a lane or a mapping among them, it reads through the live model, and the first change to one of those types brings its copy here.

**The rule:** a field added to a live type later must still be refused by the v34 reader, and by the older ones. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v34.rs` (and into each older reader that reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

A parameter's `send_mode` is a value of a type every reader reads through the live model, so a check refuses Off in a set of format 24 to 34 (`v34::refuse_send_mode_off`).

`crates/qtable-engine/tests/fixtures/format-34/` holds sets the format-34 writer saved (the `version: 34` line stays as it is). Tests load each through the frozen reader, compare it with the same text read as the current format, check that it saves with only its header changed, plant an unknown field in each copied type, and give each older format a parameter on Off, which it refuses. `v35-send-mode-off.ron`, beside that directory, holds one, and the current writer saves it byte for byte. They do the same with a clip's `script` and `v35-clip-script.ron`.

## Send Mode Off (format 35)

A parameter's `send_mode`, in its definition, is `Continuous`, `OnRelease`, `Stream` (Every Frame) or, from format 35, `Off`. A parameter on Off holds its values, takes envelopes, mappings and an LFO's rows, and is read by `{surface.key}`; it sends nothing. Its `path` is kept and checked as any other's.

## A clip's script (format 35)

A clip may hold a `script`, a text beside its `events` and `lanes`:

```ron
script: "-- hats\nx.x. /hat {surface.place}\nx... /kick 1",
```

- It is kept word for word, blank lines and comments included, and a clip with none leaves it out. An empty text is none.
- Any text is a valid one. A set whose script has a mistake in it, or is in a language the build doesn't play, opens and saves with the text as it was.
- No field says which language it is in: the text does. A first line of `lua` (or `-- lua`) makes it Lua, and a text that names no language is rows, qtable's own notation.

Format 35 stores the text. A build that plays none of it keeps it.

## The LFO (format 34)

An LFO is a modulator: it moves controls anywhere in the set, sends nothing itself and changes no message. Any chain takes one. A field at its default is left out of the file, so a new one is `Lfo(())`.

```ron
kind: Lfo((
    wave: Triangle,
    sync: Set,
    rate: Quarter,
    phase: 90.0,
    rows: [
        (
            id: 1,
            target: (parameter: (track: (1), device: Chain((7)), key: "place"), field: ("x")),
            depth: 0.25,
        ),
    ],
)),
```

- `wave`: `Sine` (the default), `Triangle`, `SawUp`, `SawDown` or `Square`.
- `sync`: what it keeps time with. `Clip` (the default) counts beats from the last launch on its track, or from Play before there has been one; `Set` counts beats as the set's bars do; `Free` counts seconds from Play.
- `rate`: how long one turn is in `Clip` and `Set`: `EightBars`, `FourBars`, `TwoBars`, `Bar` (the default), `Half`, `Quarter`, `Eighth` or `Sixteenth`.
- `free_rate`: turns a second in `Free`, 0.01 to 20 (default 1). No clip's lane plays it.
- `phase`: where in the wave it starts, 0 to 360 degrees (default 0).
- `rows`: the controls it moves, at most 256, each at most once.
  - `id`: the row's own number, from 1, no two alike. It names the row's Depth, the parameter `depth-1` for the row with id 1, which a lane, a mapping or a hand moves as they move `wave`, `rate` and `phase`.
  - `target`: the number it moves, as a mapping names one, on any track. A row whose control an edit takes away goes with it. A row whose target can't be moved, or isn't there, is kept and moves nothing; so is a row on another modulator's number.
  - `depth`: how far it moves the control, in the control's own units; below zero the other way up. It goes no further than the control's range is wide.
  - `polarity`: `Around` (the default), as far either way of where the control stands, or `OneWay`, from there to `depth`.
  - `curve`: how the way between bends, -1 to 1, as an envelope's segment does (default 0).
  - `on`: `false` for a row that moves nothing for now (default true).

What a control is moved to is never stored: the set holds where a hand left it.

The format holds the fields of later steps now, so that it moves once: the waves `Jump`, `Glide` and `Wander`, `spread` (default 0) and `repeats` (default true). A build whose step hasn't shipped refuses a set that gives one of them a value of its own, and says it needs a newer build.

## Delivery and Remap (format 32)

[processors.md](processors.md) says what the two are for. A Delivery and a Remap are processors: they act on the messages that reach them, whatever sent those, so any chain takes one, a group's, an output's and Main's too. A field at its default is left out of the file, so a new one of either is `Delivery(())` or `Remap(())`.

```ron
kind: Delivery((
    messages: "/p/*/pos",
    hits: Filter,
    key_arguments: 1,
    pass_again: 2.5,
    resend: true,
    sent: 2,
    gap_ms: 10.0,
)),
```

- `messages`: which messages the device acts on; every other passes. An address picks itself and every address beneath it, and OSC's wildcards `*`, `?`, `[0-3]`, `[!0-3]` and `{a,b}` work inside a part. The address is the one that reaches the device, Paths included, after any Remap before it. Left out, it picks everything.
- `hits`: `Pass` (the default) or `Filter`, what happens to a hit that repeats the last message. Under `Filter` these still pass: a hit without arguments (a lone Nil or Impulse is one), a generator's End, and a generator's hit whose only argument names its point.
- `changes_only`: whether a value that repeats the last one let through is dropped (default true).
- `key_arguments`: how many of a message's first arguments say, with its address, what the value belongs to: 0 (the default) to 4. Give a Particles device in its per-point form 1, and in its frame form 0, since a frame begins with a count. An End makes the Delivery forget its point whatever this says; with 0 only the last message of all the points is remembered, so only that one can be forgotten.
- `pass_again_on` (default true) and `pass_again`, in seconds from 0.1 to 10 (default 1): a repeat passes once that long has gone by.
- `resend` (default false): a value that goes on is said again, `sent` times in all, 2 to 4 (default 3), at least `gap_ms` milliseconds apart, 5 to 500 (default 40).
- Where it stands matters: it compares messages as they reach it, and remembers only those. So it goes on the Output when several things send to one address, and to the right of a Remap in the same chain.
- The value `FilterAndResend` of `hits` is stored for a later step, and refused until then.

A mapping may drive a Delivery's Send All with `control: SendAll(track: (1), device: (7))`, naming the track the device is on. A set whose mapping names no Delivery there is refused.

```ron
kind: Remap((
    messages: "/pad/xy",
    rows: [
        (argument: 1, name: "X", output: (0.0, 1920.0), as_type: Int),
        (argument: 2, name: "Y", output: (1080.0, 0.0), as_type: Int),
    ],
)),
```

- `messages`: as a Delivery's.
- `outside`: `Clamp` (the default) or `Extend`, what becomes of a number outside a row's In range.
- `rows`: at most 16, each for one argument of the message.
  - `argument`: which one, counted from 1. No two rows take the same.
  - `name`: what the source calls the number, at most 64 characters.
  - `input` and `output`: the In and Out ranges, start then end, each `(0.0, 1.0)` when left out. An Out start above its end turns the range round. No bound goes past 1000000000 either way.
  - `reach`: Out Start and Out End as they were last typed, where a knob or a hand has moved either since; left out where they stand as typed. Automation moves both between these two. Where the two are equal, it moves them between there and 0, or from 0 to 1 where both are 0.
  - `curve`: how the way between them bends, -1 to 1, as an envelope's segment does (default 0).
  - `as_type`: `Same` (the default), `Int` or `Float`, the type the number leaves as.
  - `open`: `true` for a row whose range nobody has set (default false). Every number passes it as it came, whatever `outside` says; `as_type` and `address` still work. Its `output` is then the same as its `input`, a range to start from that the device shows in grey, and it has no `reach` and no `curve`: a set where they differ is refused. A knob or a hand that moves one of its numbers makes it `false`. While a clip of the track has a lane on one of them, the row works as if it were `false`.
  - `address`: a part added to the address the message leaves for, such as `"/x"`, where the number then goes alone; at most 255 characters. Left out, the number stays in the message. A message with nothing left in it isn't sent.
- Each row is a parameter, `number-1` for the message's first argument, whose fields `out-start`, `out-end` and `curve` a lane or a mapping can move. They are read at each message's own beat. Moving one sends nothing: the next message leaves by it.
- `send_as`: what takes the place of the part of the address that `messages` names, in front of what lies beneath it; at most 255 characters. Left out, the address stays as it came; `"/"` takes the picked part away. It may hold one variable's name in braces, as often as you like (`"/{t}"`).
- `variable`: the path variable `send_as` names, stored as a Control Surface stores one: `(key: ("t"), name: "t", values: ..., value: ...)`. A set is refused where one of the two is there without the other, or their names differ. It answers as the parameter `target_path`, as a Surface's variables do, so a lane or a mapping moves it, and it is read at each message's own beat.

The format holds the fields of the later steps now, so that it moves once (decided 2026-12-29). A build whose step hasn't shipped refuses a set that gives one of them a value of its own, and says it needs a newer build.

## The Triggers device (format 28)

A clip track's chain may hold a Triggers device, a list of whole OSC messages that clips play and a hand or a mapping fires:

```ron
kind: Triggers((
    path: "/debug",
    entries: [
        (key: ("t1"), path: Relative("/id"), arguments: [Int(0)]),
        (key: ("t2"), name: "Blackout", path: Absolute("/lx/blackout"), arguments: [Int(1)]),
    ],
)),
```

- `path` is the device's Path, which each relative row sits under after the track's: `/debug` and a row `/id 0` send `/debug/id 0` (under the output's and track's paths). It holds no brace: variables belong to a Target Path. The writer leaves it out while empty.
- `entries` holds the rows in list order, at most 128. Each has a `key`, lowercase letters, digits, `_` or `-`, fixed when the row is made and unique in the list; a hit names it as `definition: (device: ..., key: ...)`, as it names a Surface's event, and so does a mapping's `Event` control. Reordering the rows re-points nothing.
- A row's `path` and `arguments` store as a clip's message lane's do (see "Clip-owned messages" above): `Relative` or `Absolute`, and at most 16 finite, typed values. A row with no `arguments` sends a bare address. A row may hold expressions, as a message lane does (`/{pick(0..3)}/go {rand(0, 9)}`); they store as typed.
- `name` is optional, shown instead of the message when set, and left out while empty.
- `on_stop: true` (format 33) makes the row fire when its track stops playing, as well as when a clip, a hand or a mapping fires it. Left out when off. A set from an older format opens with it off in every row.
- A hit of a row holds no `arguments` and no variable pins: the row holds the message, so a change to it changes what every hit sends.
- Two rows may hold the same message.

Fill expands a list in the new-row field before rows are stored: a brace group fills only when it
holds `..` or a comma outside brackets and quotes. Other groups go to the message parser; lone names
such as `{intro}` and `{box}` are refused as plain values that need no braces. Fill stores only the resulting
messages, with no change to the stored shape. See [Expressions](expressions.md#other-braces).

See `crates/qtable-engine/tests/fixtures/v28-triggers.ron`, which the current writer saves byte for byte.

A Triggers row may hold a Surface reference from format 29 (below): it reads the track its device sits on, at a clip hit's beat or at the moment of a press. A build before format 29 refused one, and calls a set that holds one newer.

## Surface references in messages (format 28)

From format 28 a message lane's argument may read a value instead of drawing one (decided 2026-12-20). Format 28 spelled it `{target.opacity}`; from format 29 the word is `surface.` (decided 2026-12-21, with the device's new name), and `target.` still reads. `{surface.opacity}` sends what the clip's track's Control Surface would send for its parameter keyed `opacity`, and `{surface.pos.y}` the argument keyed `y` of a parameter with several ([References](expressions.md#references) tells what it reads). It stores as the text between the braces, beside the other expressions:

```ron
arguments: [Float(0.0), Expr("surface.opacity"), Int(3000)],
```

- The text is `surface.` (or `target.`, the word format 28 shipped with, which every later format still reads and keeps as typed, decided 2026-12-21), a parameter's key, and for a parameter with several arguments `.` and the argument's key: lowercase letters, digits, `_` and `-`. A hyphen belongs to the key (`surface.gain-2`). A key is the one `key:` a parameter or argument stores (see "Control Surfaces and their definitions"), which renaming or reordering leaves alone, so a reference survives both.
- In format 28 it stood alone as a whole argument. From format 29 it may sit anywhere in an expression that a number may, in an argument (`Expr("surface.cutoff * 0.5")`, `Expr("pick(0, surface.opacity)")`) or in an address (`/{clamp(round(surface.box), 0, 48)}/on`), and stores inside the expression's text as typed (decided 2026-12-22). Quoted, `"surface.opacity"` is a name like any other. A set refuses one malformed (`surface.`, `surface.a.b.c`, an uppercase key), with the message the Message field gives.
- An expression round one is parsed when the set opens without asking its track what the parameter's type is; one the track can't work with (arithmetic on a parameter that sends text, an address part that could be negative) opens as a message that reads nothing does, counted and sending nothing.
- Its type is the argument's own, converted as the Surface converts it: a Float sends a Float, a Toggle on an Int an Int 0 or 1, a Bool `T` or `F`, an Enum the chosen option's value. A Text argument can't be read.
- It names a parameter of the Surface on the clip's own track, looked up by key across the track's Surfaces. It resolves to nothing when no Surface there has the key, when two do, or when a parameter with several arguments is named without one. Typing such a reference is refused; one that comes to name nothing later (its parameter or argument removed, its Surface deleted, its clip moved or pasted to a track without the key) stays as typed and only the message line reading it sends nothing; the lane can be retyped keeping it, while a reference the retyping adds is checked as any typed one. A set holding one opens as any other.
- No new field or variant comes with it; format 28's bump covers it, so a build before format 28 calls the set newer rather than invalid. The frozen readers for formats 25 to 27 parse expressions by the live grammar, once they have quoted the bare set items an older set typed as names (see "The frozen format-28 reader"), so they take a reference typed by hand into a file of their format, as the format-25 reader takes a `step`; the format-24 reader keeps its own copy of the message lane, which holds no expression, and refuses one. No older writer saved a reference, because every older parser refused `{target.opacity}` ("braces in a message hold a function").

From format 29 the text may name the Surface as well, by its device's name in quotes (`Expr("surface(\"Layer B\").opacity")` in the file, `\"` being RON's own escape; accepted 2026-12-21, built 2026-12-22): the device's `name` exactly, with a `\` before a quote or a backslash in it, and no space outside the quotes. It resolves on that Surface alone, and to nothing when no Surface on the track has the name or when two do. Renaming a Surface in qtable rewrites these texts on its track (decided 2026-12-22), so a file edited by hand needs the same change in both. No new field or variant comes with it, and no older writer saved one, since every older parser took `surface(…)` for a function it didn't have.

From format 29 the text may also be `path.`, or from format 30 `var.` (decided 2026-12-23), and the **name** of a variable of the Surface on the clip's own track (`Expr("path.box")`, `/{path.box}/debug/id`; decided 2026-12-22): the variable's `name`, not its `key`, as the Target Path's braces hold it. It is lowercase letters, digits, `_` and `-`. Renaming a variable in qtable rewrites these texts on its track, so a file edited by hand needs the same change in both. It resolves to nothing when no Surface there has the name or when two do, and a variable whose values mix numbers and names can't be read in an argument; such a message opens and sends nothing, as above. No new field or variant comes with it, and no older writer saved one, since every older parser refused `path.` in braces. A bare set item spelled that way in an older set (`pick(path.wav, a)`) opens quoted. `var.` reads what `path.` does, each stays as typed, and a build before format 30 calls a set that holds one newer rather than invalid.

From format 29 a Triggers row's arguments may hold one too, stored the same way (`arguments: [Expr("surface.opacity"), Int(2000)]`) and under the same rules; it reads the Surface on the track its device sits on, and a row is counted with the message lanes that read nothing. No new field or variant comes with it. The frozen format-28 reader (the one older format with Triggers) reads a row through its own copy, `StoredTriggerRow28`, but reads the expressions in it with the live parser, so it takes a row reference typed by hand into a format-28 file; no older writer saved one.

See `crates/qtable-engine/tests/fixtures/v28-target-references.ron` and, for a row, `v29-row-references.ron`, which the current writer saves byte for byte.

## Changing the format

- **Any new stored field or enum variant bumps `FORMAT_VERSION`**, even one with a default that the writer omits. An older build can't tell a new field from a typo: it either rejects the file or, worse, drops the field on its next save. So does a rule that lets a set hold what an older build refuses, as format 27's controls did: without the bump, the older build calls the set invalid instead of newer.
- Add the previous format's frozen reader and a fixture its writer saved in the same change, before the bump. A fixture written by the previous format's writer shows that old sets still load and save as they did. A bump changes only the `version:` line of each current fixture and example, and leaves the frozen fixtures alone.
- Add every new stored type to `STORED_TYPES` in `crates/qtable-engine/tests/strict_stored_fields.rs`. That test plants an unknown field in each struct of every fixture and example and expects the load to refuse it.
- Note the bump in CHANGELOG.md. A release's heading records its format (see [releasing.md](releasing.md)).

## Message blocks (format 29)

From format 29, a clip's message lane and a Triggers row may store up to 16 nonblank lines. A block
holds a list of typed message parts, setter text or comment text:

```ron
Message((
    key: ("m1"),
    lines: [
        Comment("-- cue and its light"),
        Setter("surface.cue += 1"),
        Message((path: Relative("/cue/go"), arguments: [Expr("step(1..8)")])),
        Message((path: Absolute("/log"), arguments: [Float(1.0)])),
    ],
))
```

A Triggers entry uses the same `lines` field alongside its existing `key` and optional `name`.
A lane or row of one message keeps its existing `path` and `arguments` fields and writes no `lines`; one of a
single setter or comment writes `lines`.
The two spellings are exclusive: a stored lane or row cannot hold both. Each message keeps its OSC
types, including Floats and quoted Strings. Comments begin with `--`, hold at most 1024 characters, stay as typed and send nothing.
A setter stores as its text, as it reads in the field; what it writes while a clip plays is never stored.
Blank lines are dropped while parsing text. A set with invalid lines or more than 16 lines is refused.

Every message line sends in order on each hit, under its own relative or absolute address. Draws
and counts are shared across the hit's lines. A reference that cannot be read skips only its line.
See [Expressions](expressions.md#several-lines) and `crates/qtable-engine/tests/fixtures/v29-message-blocks.ron`.
The frozen format-28 reader retains the former lane and row shapes and refuses `lines`; formats 25
through 27 also keep the single-message lane shape. Their existing expressions still read as before.

## Arithmetic in expressions (format 29)

From format 29 an expression may do arithmetic (decided 2026-12-21): `+`, `-`, `*`, `/` and `%` over
numbers and calls, with brackets, calls inside calls and set items that are expressions:
`Expr("60 + pick(0, 3, 7, 10)")`, `path: Relative("/{pick(0..3) + 1}/go")`. Bools may form a set
(`pick(true, false)`). It stores as the text typed, as every expression does, so no field or variant comes
with it. What it means, and what an address may hold, is in [Expressions](expressions.md#arithmetic).

Some text that read as a name before reads as arithmetic now: `pick(1/4, 1/8)` was two names and is now two
Floats. In an address, format 28 read `pick(1-2, 5)` as the text 1-2 or 5; format 29 reads `1-2` as
arithmetic and refuses it there, since it reaches -1. The readers for formats 25 to 28 quote
each bare set item whose reading changed, as the set opens, so it sends what it sent: `pick(1/4, 1/8)` opens
as `pick("1/4", "1/8")` and saves so in format 29. A bare item that starts with a scope word and a dot
(`hit.wav`), kept now for reads, is quoted the same way. Text that reads alike in both grammars keeps its
bytes, so the format-25 and format-28 fixtures still save byte for byte; a quoted pick draws anew once, since
a draw follows its spelling. A format-29 file is read by the new grammar alone, so `pick(1/4, 1/8)` in it is
arithmetic, and a build before format 29 refuses such a set as newer.

Format 29 also brings the functions of numbers (decided 2026-12-14, built 2026-12-22): `min`, `max`, `clamp`,
`scale`, `round`, `floor`, `ceil`, `int`, `float` and `abs`, and the maths, `sin`, `cos`, `tan`, `sqrt`,
`pow`, `exp`, `log`, `pi()`, `mix` and `sign` (built the same day), as in `Expr("round(scale(rand(0, 1.0), 0, 1, 40,
127))")`, and `rand` taking any two numbers as its bounds (`Expr("rand(0, pick(1, 10))")`). They store as the
text typed too, so they add no field or variant. No set from format 28 or earlier holds them: that grammar
refused a function it didn't know and read no bracket inside a call's items.

So does `chance(percent)` (decided 2026-12-21, built 2026-12-22), a Bool, and its `true` form `truechance`:
`Expr("chance(25)")`, or `/{chance(50)}/x` in an address. Every function that draws has a `true` form, made by
the prefix; `step` and the functions of numbers have none, and a set holding `truestep` is refused when it
loads ("step draws nothing, so it has no true form").

`hit.n` (decided 2026-12-21, built 2026-12-22), the count of hits, stores as typed too: `Expr("hit.n + 1")`,
`/{hit.n % 8}/on`. A build before format 29 read no `hit.n` between braces, and a set item spelled
so in format 28 or earlier (`pick(hit.n, a)`) opens quoted, `pick("hit.n", a)`, so it still sends the name.

The time reads `clip.phase`, `clip.beat`, `set.beat` and `set.tempo` (decided 2026-12-21, built 2026-12-22)
store as typed too: `Expr("sin(clip.phase)")`, `/{round(clip.beat) % 16}/on`. A set item spelled so in format 28
or earlier (`pick(clip.phase, a)`) opens quoted, as `hit.n` does.

So do `ms(beats)`, `sec(beats)` and `beats(ms)` (decided 2026-12-21, built 2026-12-22), musical time to clock
time and back at the send's tempo: `Expr("ms(0.75)")`. The set holds the beats typed, never the milliseconds.

A draw name (decided 2026-12-16, built 2026-12-22) stores as typed too: `Expr("pick(0..3; a)")`. Format 28
read a `;` as part of a bare name, so the readers for formats 25 to 28 quote a bare set item that holds one,
as they quote the items above: `pick(a;b, c)` opens as `pick("a;b", c)`.

## A hit's chance (format 29)

From format 29 any hit, a Surface event's, a message lane's or a Triggers row's, may hold `chance`: a
whole percentage from 0 to 100, how likely the hit is to fire each time its turn comes:

```ron
(position: 1.0, message: ("m1"), chance: 25)
```

A hit without it fires every time, as every hit did up to format 28, and the writer leaves it out at
100. A value above 100 is refused. The frozen readers for formats 24 to 28 refuse the field. See
[A hit's chance](expressions.md#a-hits-chance) for how a hit draws.
