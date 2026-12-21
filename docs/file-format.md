# The set file format

A set (a project) saves as RON text, by convention with the `.ron` extension. The first lines of the file name its format:

```ron
(
    version: 27,
    project: ( ... ),
)
```

`FORMAT_VERSION` in `crates/qtable-engine/src/file.rs` holds the number the current build writes. The header is read before the body, so a build that doesn't know a format reports "unsupported project format version N" and never tries to read it.

## What a build reads and writes

- A build reads the formats its release notes say it reads. Up to format 16 every release read every older format, through a frozen reader per format that walked a set forward one format at a time. Format 24 read only itself (formats 17 to 23 existed only in development builds, and no set in production use needed carrying forward, decided 2026-12-06). From 2026-12-15 a release carries a public format forward: format 25 read format 24 through a frozen reader, format 26 (release 4.3.0) read formats 24 and 25, format 27 (release 4.4.0) read formats 24, 25 and 26, and format 28 reads formats 24 to 27 through frozen readers (`file/v24.rs` to `file/v27.rs`) as well as its own format 28. It refuses a set from format 23 or earlier with "unsupported project format version N", and reads a set from format 24 to 27 as a set it then saves as format 28. A later format that must open older sets brings a frozen reader for each format it reads.
- No build reads a newer format than its own `FORMAT_VERSION`.
- No build writes an older format. Saving a set always writes the current one. Keep a copy first if you may want to open it with an older build.
- Format 12 was the first public format.
- A later format may add a device kind. Format 16 added the Particles device, and format 28 the Triggers device.
- A later format may remove something a track stored. Format 15 removed the Mixer device.

## Targets and their definitions

From format 17 a set keeps each Target's definition (its events and parameters, their paths, and the type, control, range, options and default of each argument) once, in the project's `definitions` list. Each definition has an `id` and a `name`. A Target device holds an instance of one:

```ron
kind: Target((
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
- `path` is the Target Path, which the instance keeps, so two Targets on one definition may send to different places. An empty path isn't written.
- `values` holds the current value of each argument, by entry key, then argument key: a number for every control but Text (an Enum's option index, a Toggle's 0 or 1), and a string for a Text argument. An argument with no value here reads as its default, and a Target holding no values doesn't write `values`. A value of the wrong kind for its argument's control, or one for an entry or argument the definition lacks, is an error.

From format 18 a definition, each event and parameter, and each argument may also hold:

- `description`: plain text about the receiver, the entry or the argument. Info View shows it as written; no markup or link in it is interpreted. An empty one isn't written.
- on an event with no arguments, `trigger_encoding`: `Bare` (the default, not written), `Nil` or `Impulse`. A bare event sends an empty argument list. `Nil` sends one OSC `N` argument and `Impulse` one `I`; they are argument tags, not an empty list, which is why a receiver that expects one does not take the bare message. An event with arguments must be `Bare`.
- on an entry imported from a receiver, `source`: `origin` (the receiver's full path and canonical type), `source_type` (the type as the receiver spelled it) and `category` (`Import`, the default and not written, or `User` when someone chose event or parameter).
- on an imported argument, `source`: its `unit`, `extended_type` and `clipmode` when the receiver gave them, `synthetic_bounds` (`Min` and `Max` for the range ends qtable supplied) and `seed_source` (`Observed` when the receiver reported the starting value, `Synthesized` when qtable chose it).

From format 19 a definition made a template (`MakeRelative`) also holds `source`, with `mount`: the receiver path its relative entries sit under (`/strings`). An entry with a relative path that came from a receiver holds its origin's `full_path` relative to that mount (`/p/gain`), so a refresh can read any sibling subtree of the same shape. A Target using such a definition holds the mount, or another subtree's path, as its own `path`. An empty mount isn't written, nor is a `source` that no one set.

From format 20 an imported definition's `source` may also hold `snapshot`, the record of what the receiver sent:

- `url`: the URL the tree was requested from, as `http://host:port/path`.
- `pick`: the subtree of that tree the user imported, as its address; not written when the whole tree was imported.
- `tree`: the tree reply's text exactly as received. `host_info`: the `?HOST_INFO` reply's text exactly as received; not written when that request failed.
- `fetched_at`: when the tree was fetched, in seconds since the Unix epoch; not written when the client didn't know.

It is a record of one moment, not the receiver's present state, and nothing edits it. A set keeps it once per definition however many Targets share the definition.

From format 21 a Target may declare path variables, and place each in its Target Path with braces:

```ron
kind: Target((
    definition: (1),
    path: "/kites/{box}",
    variables: [
        (key: ("box"), name: "box", values: [Range(0, 48)]),
        (key: ("group"), name: "group", values: [Name("strings"), Name("brass")], value: String("brass")),
        (key: ("seat"), name: "seat", values: [Range(0, 49), Name("all"), Name("g1")]),
    ],
)),
```

- `variables` belong to the instance, never to the definition, so Targets sharing a definition each choose their own. Each has a `key`, fixed when it was made, and a `name` (lower-case letters, digits, `_` and `-`); both differ from the Target's other variables'. A Target with none doesn't write `variables`.
- `values` is a list of parts, in order: `Range(first, last)`, the whole numbers from `first` to `last`, both included, listed from `first` to `last` (from format 26 `last` may be below `first`: `Range(48, 0)` lists 48 down to 0, and nothing in the stored shape changes), and `Name("all")`, one name, a valid path part without `..`. The values are the parts' values in the order written: `[Range(0, 49), Name("all"), Name("g1")]` holds 0 to 49, then `all`, then `g1`. The first value is the default. A list holds at least one part and at most 256 names. A single `Range` may span any whole numbers; any other list holds at most 1024 values in all, since it is listed value by value. No two values send the same text: a range holding 5 and the name `5` collide, and are an error. Format 23 made this one shape; formats 21 and 22 stored `Range(first, last)` or `Names([...])`, and are refused.
- `value` is the variable's own current value, one of its `values`: what its control on the Target's face holds. It isn't written at the first value. Hits that pin no value, the bang and parameters under the variable path take it, unless automation moves the variable. A parameter resolves its address each time it sends, at that send's beat; a change of `value` sends nothing by itself.
- `path` may hold `{name}` for any variable the Target declares: `/{box}`, `/kites/{box}/in`, `/box{n}`. A brace that names no variable, or one left unclosed, is an error. No other path takes braces: from 2026-12-10 a set whose track, group or output Path, event or parameter path, or Particles message address holds a `{` or `}` is refused on load, with a message naming the path (before then such a set loaded and sent the brace as text). Format 21 is unchanged. When a message is sent, each brace is replaced by its variable's value as text (plain digits for a range), so no brace reaches the wire. An absolute entry path ignores the Target Path, and its variables with it.

A hit may pin a value for each variable of its Target, by key:

```ron
(position: 0.5, definition: (device: (3), key: ("debug-id")), arguments: [], variables: {("box"): Int(2)}),
```

`Int(n)` pins a number in any of the variable's ranges and `String("brass")` a name. A hit that pins none of a variable takes the Target's value: the variable's `value`, or the value an envelope gives it at the hit's beat; a hit that pins none at all doesn't write `variables`. A pinned key the Target doesn't declare, or a value outside its variable's set, is an error. A pinned value forms the address and is never sent as an argument.

A Target's variables also answer as one parameter, `target_path`, with one argument per variable named by its key, so an envelope lane or a mapping can move a variable: `target: (device: Chain((3)), parameter: "target_path", field: ("box"))`. Its values are a single range's numbers, or for any other variable each value's index in order (`[Range(0, 3), Name("all")]`: 0 to 3 for the numbers, 4 for `all`). No entry may take the key `target_path`.

Every device's Device On (a Target's, a Monitor's or a generator's such as Particles) answers the same way, as the parameter `device_on` with one argument `value` (1 on, 0 off), so a lane or a mapping can switch the device: `target: (device: Chain((3)), parameter: "device_on", field: ("value"))`. The device's `active` holds its stored value. No entry may take the key `device_on`.

An Enum argument holds 1 to 64 options, for an event and for a parameter alike.

From format 27 an event's Float or Int argument with no `range` may take the Toggle or Enum control (decided 2026-12-19): neither shows nor uses a range. Formats up to 26 refused it, and so does the frozen reader of each: a set that says `version: 24`, `25` or `26` and holds one is refused with "control is not allowed for this argument type and range". The frozen format-27 reader takes one. Format 27 adds no stored field for it; the bump only makes a build that reads format 26 report the set as newer, by its header, rather than as invalid. A parameter's number argument still needs a range.

Every definition must be used by at least one Target in the set: a set holding a definition no Target uses fails to load. A new Target, and each copy of a Target, gets a definition of its own.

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

## Unknown fields are errors

Every stored type rejects a field it doesn't know (`#[serde(deny_unknown_fields)]`). A hand-edited typo such as `delay:` for `delay_ms:` fails to load with the field named, rather than loading as the default.

One exception: formats 5 to 8 and 14 (and 9 to 13, which read through format 14's shapes) skip a track's `mixer_device`, the Mixer device that format 15 removed, without checking it. Whatever it holds, even an unknown or malformed field, is dropped, so such a set loads where a stricter reader would refuse it. Format 15 and later reject a `mixer_device` field.

Spellings the format has accepted stay accepted (for example `stop_button` for a slot's `has_stop_button`).

## Clip-owned messages (format 24)

A clip's mixed `lanes` list may hold `Message((key: ("m1"), path: Relative("/cue"), arguments: [Float(0.5)]))`.
The key is local to the clip and stays fixed when the message changes. Relative paths inherit the destination,
group and track paths; `Absolute` paths skip them. Message lanes hold at most 16 finite, typed values and no
two lanes in a clip may hold the same message.

A message hit uses `(position: 0.0, message: ("m1"))`, naming a lane in that clip, with no arguments or path
variable pins. Target hits keep their `definition: (device: ..., key: ...)` spelling. Exactly one of
`definition` and `message` must be present. See `examples/messages.ron` for a set with no device.

## The Clip Activator (format 25)

A clip may hold `active: false`, Live's Clip Activator turned off (the Live Object Model's `Clip.muted`). A clip without the field is active, and the writer leaves it out while it is, so a set with every clip active saves as it did in format 24 apart from its `version:` line. A deactivated clip keeps its slot, colour and contents but plays nothing: launching it, or a scene holding it, stops its track at the launch point; follow actions pass over it. The frozen format-24 reader refuses the field. See `crates/qtable-engine/tests/fixtures/v25-clip-activator.ron`.

## Expressions in messages (format 25)

From format 25 a message lane may hold expressions, worked out at each send (decided 2026-12-15). Each is a
function call in braces, stored as the text typed between them:

- In the path, inside the address text: `path: Relative("/{pick(0..48)}/debug/id")`. The address part it
  fills must be a whole number of 0 or more or a name with no space or OSC-reserved character; every value
  it could give is checked when the set loads, as when the message is typed.
- As a whole argument, beside the four typed values: `arguments: [Expr("rand(0.2, 0.8)"), Int(1)]`. Its
  OSC type is fixed by its text: whole numbers send an Int, a Float among them a Float, names a String.

The functions are `pick(set)`, `shuffle(set)` and `rand(a, b)`, with `truepick`, `trueshuffle` and
`truerand`, and from format 26 `step(set)` (decided 2026-12-16), which has no `true` twin. A `shuffle` takes up to 1024 values; a set over that is refused when it loads. A set lists whole numbers, ranges (`0..48`), Floats
(arguments only) and names, comma-separated, each value once; a `step`'s set may list a value more than once. From format 26 a range may be typed high to low
(decided 2026-12-16): `48..0` holds the values of `0..48`, listed from the first typed to the second, and as another
spelling it draws apart from `0..48`. `rand(5, 1)` takes its bounds in either order too: an Int from 1 to 5, or for
a Float `rand(0.8, 0.2)` from 0.2 up to just under 0.8; equal Float bounds hold nothing and are refused. An
expression stores as its text and `Range` keeps its shape, so no format bump comes with it. The frozen format-25
reader reads through the live types, so it takes a backwards range typed by hand into a `version: 25` file; no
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
format-25 reader reads expressions through the live types, so it takes a `step` typed by hand into a
`version: 25` file; a build older than format 26 refuses one ("no function 'step'") unless the version line
refuses it first. `truepick`, `trueshuffle`
and `truerand` also mix in a seed the engine takes
from the system each time it starts, so they differ between sessions. See
`crates/qtable-engine/tests/fixtures/v25-message-expressions.ron`, and `examples/random-debug-id.ron` for a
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

`file/v25.rs` reads exactly what format 25 holds, on the same terms as the format-24 reader. Today its copies run from the file down to the track: the file, `Project` and `Track`, the types a stored width is likeliest to reshape, and a track's devices (the device and its kind). Everything else below a track (`Slot`, `Clip`, `Lane` and the message lane's expressions) it reads through the live model, so it accepts the same expression text the current reader does.

**The rule:** a field added to a live type later in format 26 must still be refused by the v25 reader, and by the v24 reader, which keeps its own copies. A set that says `version: 25` and holds a field only format 26 knows is refused with the field named. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v25.rs` (and into `file/v24.rs` where that reader reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

`crates/qtable-engine/tests/fixtures/format-25/` holds sets the format-25 writer saved (the `version: 25` line stays as it is), and tests load each through the frozen reader, compare it with the same text read as the current format, and plant an unknown field in each copied struct. A `width` planted in a track or in Main, or a `lane_label_width` planted in the project, which the current reader takes, shows that the reader reads the track and the project through its own copies.

## The frozen format-26 reader

`file/v26.rs` reads exactly what format 26 holds, on the same terms as the format-25 reader. Its copies run from the file down to the track, with format 26's own fields: the file, `Project` (with `lane_label_width`), `Track` (with `width`) and a track's devices (the device and its kind). Everything else below a track it reads through the live model.

**The rule:** a field added to a live type later must still be refused by the v26 reader, and by the v25 and v24 readers. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v26.rs` (and into `file/v25.rs` and `file/v24.rs` where those readers read the type through the live model), with every type between it and the root that isn't copied yet, then change the live type. A rule that lets a set hold what an older format refused (format 27's controls) is kept for the older formats too: `file.rs` applies the old rule to what each frozen reader reads.

`crates/qtable-engine/tests/fixtures/format-26/` holds sets the format-26 writer saved (the `version: 26` line stays as it is), among them `widths.ron`, which holds a track's, Main's and the lane-name width. Tests load each through the frozen reader, compare it with the same text read as the current format, plant an unknown field in each copied struct, and read an unranged Toggle and Enum on a number under each older header.

## The frozen format-27 reader

`file/v27.rs` reads exactly what format 27 holds, on the same terms as the format-26 reader. Format 27 stores the same shapes as format 26, so its copies are the same: the file, `Project` (with `lane_label_width`), `Track` (with `width`) and a track's devices (the device and its kind). Everything else below a track it reads through the live model. It keeps format 27's controls: an unranged Toggle or Enum on a number loads.

**The rule:** a field added to a live type later must still be refused by the v27 reader, and by the v26, v25 and v24 readers. So before adding a field to a stored type, removing one or reshaping one, copy its present shape into `file/v27.rs` (and into each older reader that reads the type through the live model), with every type between it and the root that isn't copied yet, then change the live type.

`crates/qtable-engine/tests/fixtures/format-27/` holds sets the format-27 writer saved (the `version: 27` line stays as it is), among them `widths.ron` and `unranged-choices.ron`, which holds an unranged Toggle and Enum on a number. Tests load each through the frozen reader, compare it with the same text read as the current format, plant an unknown field in each copied struct, and plant one in the project and a track of each older format's `messages.ron`, which every frozen reader refuses.

Format 28 is the format that Triggers and target references store into (decided 2026-12-20, so that both ship on one format). Its Triggers device kind is a variant of the stored device kind, so each frozen reader (formats 24 to 27) reads a track's devices through its own copies of the device and its kind, and refuses a Triggers device in a set whose header names its format.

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

- `path` is the device's Path, which each relative row sits under after the track's: `/debug` and a row `/id 0` send `/debug/id 0` (under the output's and track's paths). It holds no brace: path variables belong to a Target Path. The writer leaves it out while empty.
- `entries` holds the rows in list order, at most 128. Each has a `key`, lowercase letters, digits, `_` or `-`, fixed when the row is made and unique in the list; a hit names it as `definition: (device: ..., key: ...)`, as it names a Target's event, and so does a mapping's `Event` control. Reordering the rows re-points nothing.
- A row's `path` and `arguments` store as a clip's message lane's do (see "Clip-owned messages" above): `Relative` or `Absolute`, and at most 16 finite, typed values. A row with no `arguments` sends a bare address. A row may hold expressions, as a message lane does (`/{pick(0..3)}/go {rand(0, 9)}`); they store as typed.
- `name` is optional, shown instead of the message when set, and left out while empty.
- A hit of a row holds no `arguments` and no path-variable pins: the row holds the message, so a change to it changes what every hit sends.
- Two rows may hold the same message.

See `crates/qtable-engine/tests/fixtures/v28-triggers.ron`, which the current writer saves byte for byte.

A Triggers row holds no reference (below): a row also fires by hand, by a note or by a key, with no clip's track behind it. A set whose row holds one is refused on load.

## Target references in messages (format 28)

From format 28 a message lane's argument may read a value instead of drawing one (decided 2026-12-20): `{target.opacity}` sends what the clip's track's Target would send for its parameter keyed `opacity`, and `{target.pos.y}` the argument keyed `y` of a parameter with several. It stores as the text between the braces, beside the other expressions:

```ron
arguments: [Float(0.0), Expr("target.opacity"), Int(3000)],
```

- The text is `target.`, a parameter's key, and for a parameter with several arguments `.` and the argument's key: lowercase letters, digits, `_` and `-`. A hyphen belongs to the key (`target.gain-2`). A key is the one `key:` a parameter or argument stores (see "Targets and their definitions"), which renaming or reordering leaves alone, so a reference survives both.
- It stands alone as a whole argument. A set refuses one that holds it in a path, in a function's set (`pick(0, target.opacity)`; quoted, `"target.opacity"` is a name like any other), with a name after it, or malformed (`target.`, `target.a.b.c`, an uppercase key), with the message the Message field gives.
- Its type is the argument's own, converted as the Target converts it: a Float sends a Float, a Toggle on an Int an Int 0 or 1, a Bool `T` or `F`, an Enum the chosen option's value. A Text argument can't be read.
- It names a parameter of the Target on the clip's own track, looked up by key across the track's Targets. It resolves to nothing when no Target there has the key, when two do, or when a parameter with several arguments is named without one. Typing such a reference is refused; one that comes to name nothing later (its parameter or argument removed, its Target deleted, its clip moved or pasted to a track without the key) stays as typed and its hits send nothing; the lane can be retyped keeping it, while a reference the retyping adds is checked as any typed one. A set holding one opens as any other.
- No new field or variant comes with it; format 28's bump covers it, so a build before format 28 calls the set newer rather than invalid. The frozen readers for formats 25 to 27 read expressions through the live types, so they take a reference typed by hand into a file of their format, as the format-25 reader takes a `step`; the format-24 reader keeps its own copy of the message lane, which holds no expression, and refuses one. No older writer saved a reference, because every older parser refused `{target.opacity}` ("braces in a message hold a function").

See `crates/qtable-engine/tests/fixtures/v28-target-references.ron`, which the current writer saves byte for byte.

## Changing the format

- **Any new stored field or enum variant bumps `FORMAT_VERSION`**, even one with a default that the writer omits. An older build can't tell a new field from a typo: it either rejects the file or, worse, drops the field on its next save. So does a rule that lets a set hold what an older build refuses, as format 27's controls did: without the bump, the older build calls the set invalid instead of newer.
- Add the previous format's frozen reader and a fixture its writer saved in the same change, before the bump. A fixture written by the previous format's writer shows that old sets still load and save as they did. A bump changes only the `version:` line of each current fixture and example, and leaves the frozen fixtures alone.
- Add every new stored type to `STORED_TYPES` in `crates/qtable-engine/tests/strict_stored_fields.rs`. That test plants an unknown field in each struct of every fixture and example and expects the load to refuse it.
- Note the bump in CHANGELOG.md. A release's heading records its format (see [releasing.md](releasing.md)).
