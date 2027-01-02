# Scripts: rows in a clip

A clip can hold a script: a page of text that plays while the clip does. You write it in **rows**. A row is a rhythm you can
read, with the message it sends at its end.

```
x... x... x... x...   /kick 1
```

Four kicks to the bar: each `x` is a hit and each `.` a rest.

![The Script tab of a playing clip: a beat and a fill by name, then rows for a kick, a snare and a hat, each with the message it sends, and the step each row has reached lit](images/beat-script.png)

[examples/scripts.qtable](../examples/scripts.qtable) shows rows at work, one idea to a scene. Open it with
`./qtable-gui examples/scripts.qtable`, launch a scene, then double-click its clip. qtable also comes with
[eight scripts](#scripts-in-the-browser) to drop on a track.

## A first beat

1. Double-click an empty slot to make a clip.
2. In the Detail View, choose the **Script** tab, after Overview. Once a script is all the clip holds, it opens there.
3. Type five lines:

   ```
   -- a first beat
   x... x... x... x...   /kick 1
   .... x... .... x...   /snare 1
   x.x. x.x. x.x. xxxx   /hat 0.5
   x . . .               /bell 1
   ```

4. Press **Apply**, or ⌘↩ (Ctrl-Return on Linux). The first script in an empty clip also switches the clip's **Loop** on, so that it goes on
   playing. With Loop off, a script stops where the clip ends.
5. Launch the clip.

Every row lasts one bar, and its steps share the bar equally. The kick has 16 steps, so each is a sixteenth; the bell has four, so
each is a beat. Spaces between drum marks are only for the eye.

The message is what you would type in a [message lane](expressions.md): an address, then its values. It goes under the Paths of the track and
its output as any message does. A line that starts with `--` is a comment.

### What a line can be

| Line | Is |
| --- | --- |
| `marks words /message` | a row. Most need no words |
| `  /message` | set in by a space or two: [one more message](#marks) for the row above |
| `surface.key = value` | in place of a message: a row that [moves a control](#controls) |
| `name = marks` | a row with [a name](#names), to use as one step of another |
| `control`, a name and a value | a [control](#controls) the script reads, and where it starts |
| `-- words` | a comment. It can also end a line |
| `lua` | as the first line: the script is Lua, which doesn't play yet |

## Finding the syntax

You needn't remember any of this. Two places in the window tell it.

- **The Info View** says what the word under the pointer is, or the one at the cursor, whichever moved last: what it does, and a line that
  uses it. Of a control it says the value it has on the track. With the pointer past the end of a line, it says what kind of line that is. Press **?** outside the text to show or hide it.
- **Reference**, in the Browser after Scripts, lists everything that can be typed. Under **Rows** are the kinds of line, the marks and the
  words; under **Expressions**, what goes inside braces. Press ⌘? in the script (Ctrl-? on Linux) to go to the word at the cursor, or
  right-click a word and choose **Show in Reference**.

In the Reference, Up and Down go through the rows, and the Info View tells each one. **Return**, or a double-click, types the row: an
example goes on a new line under the cursor's row and the lines set in under it, selected, and a name such as `rand(` goes in at the cursor, with its `{` if the message
needs one, or in place of the name that stands there, whole or begun. Nothing of it is heard until you Apply. ⌘C copies the example, and Escape goes back to the text. A dim row does nothing in a
script yet.

## Marks

| Mark | Is |
| --- | --- |
| `x` `X` `o` | a hit, a loud one, a soft one |
| `?` | a hit that plays half the time |
| `.` | a rest |
| `_` | the step before it, held one step longer |
| `d` `f#` `bb3` | a note, in small letters. `bb3` is B flat in octave 3, and `c3` is note 60 |
| `Dm7` `Bb` | a chord, with a capital |
| `c.754` | a chord spelled out: C, then 7, 5 and 4 semitones up, each from the note before |
| `1` `0.25` | a number |
| `0>1` `0~1` | a ramp, straight or smooth |

Only drum marks run together. Put a space between all the others.

The message asks for what it needs of the mark, in braces:

| In the message | Gives | For |
| --- | --- | --- |
| `{hit.level}` | 0.7 for `x`, 1 for `X`, 0.3 for `o`, and 0.7 for everything else | every mark |
| `{hit.length}` | how long the step lasts, in beats, holds included | every mark |
| `{hit.n}` | how many hits the row has played since the launch, from 0 | every mark |
| `{hit.note}` | a note's number | notes, chords, and numbers [in a key](#chords-and-counting) |
| `{hit.value}` | the number, or where the ramp has got to | numbers and ramps |

```
Xoxo   in 2                 /hat {hit.level}
d f a _ g f e _   in 4      /note {hit.note} {ms(hit.length)}
```

`ms` turns beats into milliseconds at the set's tempo. Everything else an expression can do works here too: see
[Expressions](expressions.md).

A row can send several messages. Put the others on lines of their own below it, set in by a space or two:

```
x . x .
  /light 1
  /smoke 0.2
```

## How long a row lasts

`in` says how many beats the whole row takes. Without it, a row lasts one bar.

```
x... x... x... x...   /kick 1
x . .   in 3          /bell 1
d f a c4   in 8       /note {hit.note}
```

**Each row goes round at its own length,** counted from the launch. The bell comes every three beats, against a kick in four. The clip's own loop doesn't
start the rows again, and neither Half Speed nor Double Speed changes them.

The words of a row go between its marks and its message, in any order. What comes after the message's address is sent: `x /fade in 4`
sends `in` and `4`.

| Word | Does |
| --- | --- |
| `in 8` | the row lasts 8 beats. `in 1/2` and `in 2.5` work too |
| `swing 1/3` | every second step starts late, by a third of a step |
| `chance 70` | each hit plays 70 % of the time |
| `octave 2` | the octave of notes that don't say theirs. It is 3 if you leave it out |
| `key d minor` | what numbers count in |
| `over changes` | numbers count from the chords of the row called `changes` |

`in`, `swing`, `octave` and `key` can also stand on a line of their own. Each then holds for every row below it.

**Swing counts steps, not hits.** To swing eighths, write eight steps in four beats:

```
xxxxxxxx   in 4   swing 1/3   /hat 1
```

## Names

Give a row a name and you can use it as one step of another:

```
beat = .... x... .... x...
fill = .... x... ..x. xxxx
beat beat beat fill   in 16   /snare 1
```

Four steps in 16 beats: three bars of `beat` and one of `fill`. A named row brings its marks and nothing else, and plays by itself only if it has a
message of its own. Name a row above the line that uses it.

A name can't be anything that reads as a mark, so not `a` or `b`, which are notes, nor `A` or `B`, which are chords. `verse` and `part1` are fine.
Nor can it be a word that rows or messages use: `in` `swing` `chance` `key` `over` `octave` `control` `on` `after` `voice` `abs` `true` `false` `surface` `target` `var` `path` `hit` `clip` `set` `track` `mixer` `lua`.

## Several in one step

Brackets put several marks into one step, evenly. `*` puts in several of the same mark.

```
x (x x) x (x x x)   in 4   /wood 1
```

```
x*5   in 4   /wood 1
x*7   in 4   /bell 1
```

The second is five against seven over the same four beats.

## Chords and counting

A chord sends its row's messages once for each of its notes, lowest first, all on one beat.

```
Dm7 Bb F A7   in 16   /chord {hit.note} {ms(hit.length)}
```

The names qtable reads are a capital alone for a major chord, or a capital with `m`, `7`, `m7`, `maj7`, `6`, `m6`, `9`, `m9`, `maj9`, `add9`, `sus2`,
`sus4`, `dim`, `dim7`, `m7b5` or `aug`. For any other chord, or another note in the bass, spell it out: `e.534` is A minor over E.

**Numbers count up a scale.** In `key d minor`, 1 is D, 2 is E, 3 is F, and 8 is D again:

```
key d minor
1 3 5 8   in 4   /note {hit.note}
```

The scales are `major`, `minor`, `dorian`, `phrygian`, `lydian`, `mixolydian` and `locrian`.

**`over` counts from a chord instead.** 1 is the root of whichever chord is sounding, and 5 is its fifth, so a bass follows the chords:

```
key d minor
changes = Dm7 Bb F A7   in 16   /chord {hit.note} {ms(hit.length)}
1 . 1 5   in 4   over changes   octave 1   /bass {hit.note} {ms(hit.length)}
```

A number that the chord doesn't have, such as 2 or 4, comes from the key.

## Ramps

A ramp is one hit that goes on sending, from its first number to its last, until its step ends. `_` makes it longer:

```
0~1 _ _ 1~0   in 16   /filter {hit.value}
```

Up over three bars, and down in one. Both numbers are always sent exactly. In between, a ramp sends at the output's Frame Rate, 30 times a
second unless you have changed it.

## Chance

```
x... x... x... x...                 /kick 1
.... x..? .... x.??                 /snare 1
xxxx xxxx xxxx xxxx   chance 70     /hat 0.5
xxxx xxxx xxxx xxxx   chance {rand(20, 90)}   /shaker 0.5
```

Each `?` and each hit under `chance` is drawn again every time round and at every launch, as [a hit's chance](expressions.md#a-hits-chance) is. A chord
comes whole or not at all.

After `chance`, braces hold any expression that gives a number: a control, `chance {surface.busy}`, or a draw, `chance {rand(20, 90)}`, which is
made afresh for each hit. Names are offered as you type, as in a message. Among the marks an expression means nothing, and Apply
refuses it.

## Random values

`pick`, `rand`, `shuffle` and `chance(…)` draw a value at random: see [Expressions](expressions.md#functions). **Each row draws its own.** Here the
two notes go their own ways, though their messages are spelled alike:

```
x . x .   /bass {pick(36, 41, 43)}
x x x x   /bell {pick(36, 41, 43)}
```

Each time a row plays its messages, the same spelling in them is one draw. Both messages here go to the same lamp:

```
x   in 1
  /lamp/{pick(1..8)}/on 1
  /lamp/{pick(1..8)}/colour {pick(red, blue)}
```

**To make rows draw together, give the draw a name:** a `;` and a word, before the closing bracket.

```
x . x .   /bass {pick(36, 41, 43; root)}
x x x x   /bell {pick(36, 41, 43; root)}
```

On each beat where both rows play, they send the same note. A name also links a row with the clip's message lanes. It links nothing from one beat to
another.

- **With `shuffle`, a name shares the order and not the place in it.** Each row goes through the order by its own count of hits, so two rows with
  different rhythms can send different values on one beat.
- **Each note of a chord draws its own,** and `chance` is asked once for the whole chord. So a draw in a chord's `chance {…}` needn't agree with the
  same draw in its messages. On a hit of one note it does.

Launched the same way after you open the set again, a script draws the same values. Editing a row gives it new ones, and leaves the other rows' as they
were. Two rows typed exactly alike draw apart too, but changing one of them can give the other new values.

## Controls

A row can read the controls of its track's Control Surface, so that you can play the script by hand. A `control` line at the top says which,
and where each starts:

```
control busy 70 0..100
control tone 0.5

xxxx xxxx xxxx xxxx   chance {surface.busy}   /hat {surface.tone}
```

The script plays at once, with 70 and 0.5. To get something to turn, press **Add controls**, beside Apply. It makes the controls that
the track lacks, on the track's first Surface or on a new one, and changes none that is there. It is one undo step. They are made with Send Mode
Off: the script reads them, and they send nothing themselves.

| Line | Add controls makes |
| --- | --- |
| `control tone 0.5` | a number from 0 to 1 |
| `control busy 70 0..100` | a number in the range you give, whole if all three numbers are |
| `control double off` | a switch |
| `control shape saw, sine, square` | a list, which starts at the first |
| `control pos 0.5 0.5` | a pad, read as `{surface.pos.x}` and `{surface.pos.y}` |

In the marks, only `chance` can read a control. In a message, anything in braces can.

**A row can move a control too.** In place of a message, write what the control becomes:

```
control busy 20 0..100

10~100   in 16   surface.busy = hit.value
xxxx xxxx xxxx xxxx   chance {surface.busy}   /hat 0.5
```

The hats fill in over four bars. This one needs Add controls first: a row can't move a control that isn't there. Until then the hats stay at 20.

**On one beat the clip's lanes go first, then the rows from the top.** So a row sends what the rows above it have just set, and the old value
of what a row below it sets:

```
control count 0 0..100

x   in 1   /before {surface.count}
x   in 1   surface.count += 1
x   in 1   /after {surface.count}
```

Once the track has the control, the first beat sends `/before 0` and `/after 1`, the next `/before 1` and `/after 2`. Put a row that sets a
control above the rows that read it.

[In a clip's script](expressions.md#in-a-clips-script) says who has the control when a hand, an envelope or an LFO wants it as well.

## Apply, and when you hear it

What you type isn't heard until you **Apply** it. A bar marks each line you have changed.

- **In a clip that is playing,** the new text comes in on the clip's launch quantisation, the next bar unless you have changed it. The
  beats count on, so a row of four bars carries on from where it was. Apply blinks until then.
- **A mistake** is refused, and the last text that worked plays on. The line is outlined, and the status bar says what is wrong and what to write.
- **Loop** goes on with the first script you apply in a clip that has no events or envelopes, and one undo takes back both. A clip that has
  them keeps its Loop as it is, and so does every later Apply, so a Loop you switch off stays off. Comments alone don't switch it on.
- **An edit you haven't applied** stays with its clip until you quit. Saving the set doesn't save it, and says so.

⌘/ (Ctrl-/ on Linux) turns the lines you have selected into comments, and back: a quick way to mute a row.

**Highlight**, beside Add controls, lights the text as it plays: the step each row has reached, each hit, and each message as it goes. A
line you have changed stays dark until it is heard. Highlight is one switch for every clip.

A clip that holds a script has three short lines at its right end in the grid. On an orange square, they say that the script doesn't play.

A clip's script and its lanes play together.

## Scripts in the Browser

Open the Browser (⌥⌘B). **Scripts**, after the devices, lists the ones you keep and a folder of examples:

| Script | Plays |
| --- | --- |
| Beat with a Fill | kick, snare and a swung hat, with a fill in the fourth bar |
| Build-up | hats that fill in over four bars: a row moves the control they read |
| Busy Hats | hats that a control thins out |
| Chords and Bass | four chords, and a bass that follows them |
| Filter Sweep | a repeated note under a slow curve |
| Five Against Seven | two counts over the same bar |
| Melody | two bars of notes |
| Moving Chords | four chords spelled out, each close to the one before |

- **Drag one onto an empty slot** to make a clip with its name, one bar long with Loop on.
- **Drag one onto a clip** to replace that clip's script and nothing else. In an empty clip, Loop goes on with it, as with Apply.
- Or select the slot, and double-click the script or press Return.

Each opens with a comment that says what to change first. They send to plain addresses, such as `/kick` and `/note`: change those to your receiver's.

To keep a script of your own, right-click its text in the Script tab and choose **Save as Preset**. Apply the script first: the item is dimmed
while it has an edit that isn't applied. It is saved under the clip's name, in
`Documents/qtable/User Library/Scripts`. The file is the text and nothing else, so any editor opens it. Sort the files into folders in the Finder, as
you do [device presets](presets.md#where-presets-live).

## Limits

| | At most | Past it |
| --- | --- | --- |
| Messages a second from one clip's script | 1,000 | the rest are dropped, the lower rows first |
| Messages a second from all the set's scripts | 1,000 | each busy script gets an equal share |
| Messages at once from one clip's script | 256 | the rest are dropped, the lower rows first |
| Messages for one row | 16 | refused when you Apply |
| Steps in one row, with its names, brackets and counts opened out | 4,096 | refused |
| Steps in one script, counted the same way | 65,536 | refused |
| Brackets and names inside each other | 16 deep | refused |

What a row sets counts as a message, and so does each send of a ramp. A ramp that would go over the limit is dropped whole. The status bar says
how many were dropped, once a launch. The clip's lanes aren't counted, and nothing of theirs is dropped.

## What rows leave to Lua

Rows repeat, and chance varies them. They can't decide one thing from another, remember what they played, or work out a rhythm by a rule. That
is for Lua, a programming language, which comes later. A script whose first line is `lua` is kept as you typed it and saved with the set, but this version doesn't play it.

`on`, `after` and `voice` are kept for later too, and do nothing yet.
