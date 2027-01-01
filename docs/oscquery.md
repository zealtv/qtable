# Serving a namespace qtable imports well

A guide for people who write a receiver (a synth, a sampler, a lighting or video server) and want qtable's
Control Surfaces for it to come out right with no hand-editing. qtable reads an [OSCQuery](https://github.com/Vidvox/OSCQueryProposal)
namespace and builds a Control Surface from it: its events (timed hits), its parameters (held values), the range and
name of every argument, and an Output to send to. This page says what qtable reads, what it makes of each
attribute, and what makes an import good. It describes the import in this version of qtable, checked against the code and,
for the example at the end, against `qtable import --dry-run`.

qtable only reads. An import sends the receiver two HTTP GET requests and no OSC, and qtable doesn't follow
the receiver afterwards: no WebSocket, `LISTEN` or `PATH_*` messages. To pick up a change, import again.

## How qtable finds and asks

- **Finding.** In the Browser, a receiver that advertises `_oscjson._tcp` over mDNS lists itself under
  Receivers (qtable uses the service's lowest IPv4 address and its port, or `127.0.0.1` when one of the
  addresses is the computer's own; a service with only IPv6, or port 0, shows nothing). A person can also type `host:port`, or a URL with a path to read only that part of the tree.
  `qtable import <set> <url>` does the same from the command line.
  If you also announce plain OSC (`_osc._udp`), give both services the same instance name, so that Receivers shows
  you once, as the row that opens. Under two names you show twice until your namespace is read; then `HOST_INFO`'s
  `OSC_PORT` tells qtable the two are one.
- **Asking.** `GET <path>` for the tree, and `GET /?HOST_INFO`. Plain `http://` only: no TLS, redirects,
  compression or keep-alive. The tree must answer `200` within 10 seconds, with at most 8 MiB and JSON nested no deeper than
  about 30 levels of nodes (`HOST_INFO` has the same limits). A failed `HOST_INFO` still imports the tree, but
  with no Output.
- **Keeping.** The set stores the tree and `HOST_INFO` exactly as received, with the time, as a record: the whole
  reply as readable text, even where one part of it was picked. Unknown attributes stay in that record and change
  nothing else.

## `HOST_INFO`

| Key | What qtable does with it |
| --- | --- |
| `NAME` | Names the Surface's definition and the new Output (first non-blank line, 64 characters). Without it, `host:port`. |
| `OSC_IP`, `OSC_PORT` | Where the Output sends. A name or IPv4 address, and a port from 1 to 65535. **Always give `OSC_PORT`:** without it qtable uses the *HTTP* port, which is rarely the OSC one. **Give `OSC_IP` only when OSC goes to a different host than HTTP:** without it qtable uses the host it fetched from, which is right whichever interface the client reached you on. A receiver that answers on several interfaces can't know which address a client used, so a fixed `OSC_IP` breaks any client that came in another way (`127.0.0.1` fails for remote clients; a network address fails for a client on the same machine). |
| `OSC_TRANSPORT` | `UDP`, or absent. `TCP`, or anything else, gives no Output (the import still makes the Surface, and says why; the receiver's row can't be added as an Output either). qtable sends UDP over IPv4 only, so an IPv6 address or `0.0.0.0` gives no Output either. |
| `EXTENSIONS` | qtable reads every attribute it finds, advertised or not, but notes any optional attribute the tree uses that `EXTENSIONS` doesn't list as `true`. List `"ARGUMENT_NAMES": true` if you serve it. |
| the rest (`WS_IP`, `WS_PORT`, …) | Kept in the record, unused. |

## Methods: where an entry comes from

A node is a **method** when it has a `TYPE` or no `CONTENTS`; it makes an entry at its `FULL_PATH`. A node
with `CONTENTS` is a container, and qtable walks into it. An empty container needs `"CONTENTS": {}`: a node
with neither `CONTENTS` nor `TYPE` counts as a method with no type, and is left out.

- `FULL_PATH` on a method must be a slash-led OSC address, and must equal the path its parents' `CONTENTS`
  names spell. A container may leave it out. A method that disagrees, or a second method at an address already
  described, is left out and reported: qtable never rewrites an address.
- `TYPE` says what qtable sends. It sends `f`, `i`, `s`, `r` (a colour), `T` and `F` (a boolean, either letter), up to 16
  arguments, and three forms with no arguments: an empty string (a bare message), `N` (nil) and `I` (impulse).
  Anything else is left out whole: `d`, `h`, `S`, `c`, `b`, `m`, `t`, `[…]` arrays, or `I` and `N` beside
  other tags. A method with no `TYPE` is left out too: qtable doesn't guess a signature.
- `ACCESS` (absent means writable): `2` and `3` can be sent to. `0` and `1` are left out, since a value that
  can only be read has nothing to send. Any other value is left out as invalid.

### Event or parameter

An **event** is a hit a clip fires at a time. A **parameter** is a value qtable holds, shows as a control,
automates and sends again when Play starts. So a parameter must start from the receiver's own value, never
one qtable made up from the range:

| The method | Becomes |
| --- | --- |
| no arguments (`""`, `N`, `I`) | an event |
| arguments, and `VALUE` gives a legal value for every one | a parameter (with a note if `ACCESS` is `2`, since a write-only method that reports a value is odd) |
| only `T`/`F` arguments, `ACCESS` not `2` | a parameter, with or without `VALUE`, since the tag is itself the value |
| any other arguments, `ACCESS` `2`, no usable `VALUE` | an event |
| any other arguments, other `ACCESS`, no usable `VALUE` | an event, marked in Info View as a guess: the receiver may hold a value it didn't report |

A `VALUE` counts as usable when each argument has a value of its type, inside its `RANGE` or among its `VALS`.
A `VALUE` outside them is replaced by qtable's own seed and the method becomes an event, with a note. So:
**report `VALUE` on every method that holds one, and `ACCESS` `2` on the ones that are fire-and-forget.**

## What each attribute becomes

**`VALUE`** is an array with one entry per argument (`{}` or `null` means no value yet). It becomes the
argument's starting value, marked as the receiver's. A one-argument method may give the bare value. The value of an `r` is a
string, `"#RRGGBBAA"`, or `"#RRGGBB"` for a colour with nothing see-through.

**`RANGE`** is an array with one object per argument (`null` for none), or one object for all of them. Each
object may have `MIN`, `MAX` and `VALS`. A `RANGE` array of the wrong length, or an entry that isn't an object,
leaves the whole method out.

| An argument with | Becomes |
| --- | --- |
| `f` or `i`, `MIN` and `MAX` | a slider over that range (`i` from 0 to 1 is a toggle that sends 0 and 1) |
| `f` or `i`, `VALS` | a list of choices in your order, repeats kept once, at most 64 |
| `MIN` equal to `MAX` | one choice |
| `f` or `i`, one end only, or none, on a parameter | a number box; the missing end comes from the wire type (32-bit float or integer) and is marked as qtable's |
| `f` or `i`, none, on an event | a number box with no range |
| `s`, `VALS` | a list of choices |
| `s`, nothing | a text field, on an event. A string **parameter** without `VALS` is left out: qtable holds strings only as choices. |
| `T` or `F` | a toggle |
| `r` | a colour with a picker. It needs no `RANGE`: every colour is legal |

Float bounds are rounded inward to a 32-bit float; integers must fit 32 bits. Left out, with a reason: a bound
of the wrong kind, `MIN` above `MAX`, `VALS` that is empty, of the wrong kind, outside the bounds or longer than
64, two `VALS` that are one 32-bit float, string `MIN`/`MAX`, and a boolean restricted to one value. Nothing is
narrowed, truncated or coerced: qtable leaves out a form whole, rather than a single argument, because that
would shift every later position.

**`DESCRIPTION`** on the imported node becomes the definition's description. On a method it becomes the
entry's description, which Info View shows when the pointer rests on the entry. An overload without its own
takes its method's. (There is no per-argument description: name the arguments with `ARGUMENT_NAMES`, below.)

**`EXTENDED_TYPE`, `UNIT`, `CLIPMODE`** are per-argument strings (an array with one entry per argument, or one
string for all). qtable keeps them with the argument and doesn't use them to scale, clip or send anything. A hint of the
wrong shape is ignored with a note. `EXTENDED_TYPE` has two uses. It names an argument that has no `ARGUMENT_NAMES` entry:
`color.rgba.r|g|b|a`, `color.rgb.r|g|b` and `position.cartesian.x|y|z` read `R`, `G`, `B`, `A`, `X`, `Y` or `Z`. And on a
parameter, these hints put several arguments on one control:

| Hints on neighbouring arguments, in this order | One control |
| --- | --- |
| `position.cartesian.x`, `.y` | an XY pad |
| `color.rgb.r`, `.g`, `.b` | a Swatch, a colour with a picker |
| `color.rgba.r`, `.g`, `.b`, `.a` | a Swatch that sends its alpha too |
| `color.rgba.r`, `.g`, `.b`, with no `.a` after them | a Swatch |

Each of the arguments must be an `f` or an `i` with its own `MIN` and `MAX`, which say what the control's ends send: 0 to 1 or 0 to
255, say. Without them, with `VALS`, with an `i` from 0 to 1 (a toggle), or out of order, each argument keeps a control of its
own, and so do the two of a bare `ff`. Such a control sends all its arguments in one message, as separate sliders do, and a clip automates it with one lane.
The control can be changed after the import. No hint chooses a Span, the control for a low and a high.

**`CRITICAL`** asks for reliable delivery, which UDP can't give. The method imports and Info View says so.

**`TAGS`, `HTML` and unknown attributes** change nothing; they stay in the record.

## Argument names: `ARGUMENT_NAMES`

Without it, an imported argument reads "Arg 1", "Arg 2", and so on, and the Surface's face, the Surface
editor and the clip editor show those. With it, they show your names.

`ARGUMENT_NAMES` is **not part of the OSCQuery proposal**. It is qtable's own addition, drafted for the
proposal; as of 2026-12-09 the proposal's README has no per-argument names. A client that doesn't know the
attribute ignores it, as OSCQuery allows for any optional attribute. If the proposal adopts it under another
spelling, this page and qtable will follow.

The shape is the one `UNIT` has, without its shorthand:

- an array with **one entry per type tag, in order**: a short human-readable name, or `null` for an argument
  with no name. A blank string counts as `null`. A method with no arguments needs none (`[]` is fine);
- **no single-string shorthand**: names are meant to differ, so a bare string is a wrong shape;
- on a method and on **each overload**, for that form's own `TYPE`. An overload inherits nothing from its
  method, since a different type tag string is a different argument list;
- names are labels for people, not keys or addresses, and needn't be unique, though they read best when they are;
- a `null` entry keeps qtable's own name for that argument; an array of the wrong length, or holding something
  that isn't a string or `null`, is ignored whole, since qtable can't say which name belongs to which argument.
  The import goes on, and Info View says "ARGUMENT_NAMES of the wrong shape was ignored".

```json
{
  "FULL_PATH": "/synth/note",
  "TYPE": "iif",
  "ACCESS": 2,
  "RANGE": [{"MIN": 0, "MAX": 127}, {"MIN": 1, "MAX": 127}, {"MIN": 0, "MAX": 10}],
  "ARGUMENT_NAMES": ["pitch", "velocity", "seconds"]
}
```

## `OVERLOADS`: other forms at one address

A method that takes different argument lists (`/gain` with one float, or a float and a fade time) lists the
extras in `OVERLOADS`. qtable imports the **method's own form** and *lists* the overloads: a person ticks the
ones they want (the count chip beside the node's type in the Browser; `--form /gain:ff` on the command line),
and a ticked overload becomes an **event** at the same address, whose leading arguments start from the
parameter's current value where they can hold it, so firing it untouched doesn't send zeros. Overloads nobody
ticked add nothing. So **put the form people use most on the method itself.**

If the method's own form can't be imported (an unsupported type, say), its first usable overload stands in for
it, unasked, and is judged as the method's own form would have been. Rules for an overload:

- it needs its own `TYPE`, different from the method's and the other overloads' (`T` and `F` count as equal);
- it may leave out `ACCESS` and `DESCRIPTION` and take its method's, and `CRITICAL` holds for every form;
- it takes **no** `VALUE`, `RANGE`, `UNIT` or `ARGUMENT_NAMES` from the method: give it its own;
- it must not hold `CONTENTS` or `OVERLOADS`, and a `FULL_PATH` on it must equal its method's.

## Identical siblings

A receiver with several identically shaped siblings under one parent (a mixer's `/ch/1`, `/ch/2`, … `/ch/32`,
or a pair such as `/layer/a` and `/layer/b`) can import one of them **relative** to itself: the definition's entries
sit under that node (`gain`, not `ch_1_gain`, as the entry's key), and the Surface's Target Path says which sibling
it drives. In the Browser, right-click a sibling:

- **Import Relative** makes a Surface whose Target Path is that sibling, `/ch/3`. Type `/ch/7` there and it drives
  channel 7.
- **Import Relative with Variable** makes one Surface that reaches them all, to send one stream of events across
  many siblings from one track (a chase over `/box/0` to `/box/48`). The Target Path is `/box/{box}`, and the
  variable's values are the siblings that hold the same addresses in the same forms, `0..48`, starting on the one
  you clicked. Siblings shaped differently are left out and named, and so is one whose name
  a value can't hold (`1..2` would read as a range).

On the command line, `--pick /box/0 --relative` does the first, and `--variable box` beside it the second.

Each hit pins a box in the clip editor's **Variables** group, or follows the variable's control, which an envelope can step
through every value in order; a parameter under that path sends to whichever box the variable holds when it sends.
To choose the values yourself, import one sibling relative, press + Var, set its Values and type the Target Path as
`/box/{var}`. Values may mix ranges and names, separated by commas and taken in the order written: `0..48, all, g1`
reaches the 49 boxes, then `/box/all` and `/box/g1`, which suits a receiver that also answers to group addresses. The
import takes the siblings in the order the tree lists them, so list numbered siblings in number order:
`0, 1, 10, 11, 2` makes several short ranges where `0, 1, 2, 10, 11` makes two.

Change the values later, and a MIDI or key mapping on the variable keeps the ones its Min and Max stood for. One that
is gone gives way to the nearest place in the new list. If none of the values from Min to Max is left, the mapping
covers the whole new list, the same way round.

One Surface holds one value per parameter. To hold a different value per sibling, give each a track: on the command
line, `--pick /ch/1 --relative` with a `--track name=/ch/N` for each places one Surface per track, all sharing one
definition. Each Surface starts from the `VALUE` its own sibling reports at the same relative address and type, where
the picked sibling's argument can hold it; anything else keeps the picked sibling's value. A track whose node is
shaped differently is refused, naming it.

So: **keep siblings identical in names, types and ranges, and report each sibling's own `VALUE`.**

## What a good import looks like

1. Every method has `FULL_PATH` and `TYPE`; empty containers have `"CONTENTS": {}`.
2. `ACCESS` is `3` for values and `2` for fire-and-forget methods.
3. Every value you hold is in `VALUE`, as an array with one entry per argument.
4. Every numeric argument has `MIN` and `MAX`; choices are `VALS`. A string value has `VALS`.
5. Every argument has an `ARGUMENT_NAMES` entry, and every method a `DESCRIPTION`.
6. Alternate argument lists are `OVERLOADS`, each with its own `TYPE`, `RANGE` and `ARGUMENT_NAMES`.
7. `HOST_INFO` has `NAME`, `OSC_IP`, `OSC_PORT` and `"OSC_TRANSPORT": "UDP"`, and `EXTENSIONS` lists what
   the tree uses.
8. The tree stays under 8 MiB and answers in well under 10 seconds, over plain HTTP, and advertises
   `_oscjson._tcp` so it shows up unasked.

## An example

A receiver at `http://127.0.0.1:5999/` whose `?HOST_INFO` says `OSC_IP` `127.0.0.1`, `OSC_PORT` `9000`:

```json
{
  "FULL_PATH": "/",
  "CONTENTS": {
    "synth": {
      "FULL_PATH": "/synth",
      "CONTENTS": {
        "gain": {
          "FULL_PATH": "/synth/gain",
          "TYPE": "f",
          "ACCESS": 3,
          "VALUE": [0.8],
          "RANGE": [{"MIN": 0, "MAX": 1}],
          "ARGUMENT_NAMES": ["level"],
          "DESCRIPTION": "Output level",
          "OVERLOADS": [
            {
              "TYPE": "ff",
              "RANGE": [{"MIN": 0, "MAX": 1}, {"MIN": 0}],
              "ARGUMENT_NAMES": ["to", "duration_ms"],
              "DESCRIPTION": "Fade to a level"
            }
          ]
        },
        "note": {
          "FULL_PATH": "/synth/note",
          "TYPE": "iif",
          "ACCESS": 2,
          "RANGE": [{"MIN": 0, "MAX": 127}, {"MIN": 1, "MAX": 127}, {"MIN": 0, "MAX": 10}],
          "ARGUMENT_NAMES": ["pitch", "velocity", "seconds"],
          "DESCRIPTION": "Play a note"
        },
        "panic": {"FULL_PATH": "/synth/panic", "TYPE": "", "ACCESS": 2}
      }
    }
  }
}
```

qtable makes one parameter, `gain` (a 0 to 1 slider starting at 0.8, its argument named "level"), and two
events: `note` (three named arguments, each with its range) and `panic` (a bare message). It lists `gain`'s
`ff` overload as one to tick, and proposes an Output to `127.0.0.1:9000`.
