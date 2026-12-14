# The set file format

A set (a project) saves as RON text, by convention with the `.ron` extension. The first lines of the file name its format:

```ron
(
    version: 24,
    project: ( ... ),
)
```

`FORMAT_VERSION` in `crates/qtable-engine/src/file.rs` holds the number the current build writes. The header is read before the body, so a build that doesn't know a format reports "unsupported project format version N" and never tries to read it.

## What a build reads and writes

- A build reads the formats its release notes say it reads. Up to format 16 every release read every older format, through a frozen reader per format that walked a set forward one format at a time. Format 24 reads only itself (formats 17 to 23 existed only in development builds): it refuses a set from format 23 or earlier with "unsupported project format version N", and has no reader that converts one (decided 2026-12-06, while no sets in production use needed carrying forward). A later format that must open older sets brings a frozen reader for each format it reads.
- No build reads a newer format than its own `FORMAT_VERSION`.
- No build writes an older format. Saving a set always writes the current one. Keep a copy first if you may want to open it with an older build.
- Format 12 was the first public format.
- A later format may add a device kind. Format 16 added the Particles device.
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
- `values` is a list of parts, in order: `Range(first, last)`, the whole numbers from `first` to `last`, both included, and `Name("all")`, one name, a valid path part without `..`. The values are the parts' values in the order written: `[Range(0, 49), Name("all"), Name("g1")]` holds 0 to 49, then `all`, then `g1`. The first value is the default. A list holds at least one part and at most 256 names. A single `Range` may span any whole numbers; any other list holds at most 1024 values in all, since it is listed value by value. No two values send the same text: a range holding 5 and the name `5` collide, and are an error. Format 23 made this one shape; formats 21 and 22 stored `Range(first, last)` or `Names([...])`, and are refused.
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

## Changing the format

- **Any new stored field or enum variant bumps `FORMAT_VERSION`**, even one with a default that the writer omits. An older build can't tell a new field from a typo: it either rejects the file or, worse, drops the field on its next save.
- Add the new format's frozen reader and its fixture in the same change. A fixture written by the previous format's writer, before the bump, shows that old sets still load and save as they did.
- Add every new stored type to `STORED_TYPES` in `crates/qtable-engine/tests/strict_stored_fields.rs`. That test plants an unknown field in each struct of every fixture and example and expects the load to refuse it.
- Note the bump in CHANGELOG.md. A release's heading records its format (see [releasing.md](releasing.md)).
