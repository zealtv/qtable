# Processors: Delivery and Remap

A processor makes no messages of its own. It sits in a chain and works on those that pass it.

- **Remap** changes what a message says and where it goes. A pad that sends 0 to 1 leaves as pixels.
- **Delivery** decides how often a message goes, and says it again where that helps.
- **The Monitor** changes nothing. It shows what reaches it.

[examples/processors.qtable](../examples/processors.qtable) shows both at work, one idea to a scene.

Drag one from **Processors** in the Browser (⌥⌘B) into any chain: a track's, a group's, an output's or Main's. Dropped in the empty space right of the last track, it gets a new track of its own.

## Which messages reach it

```text
the clip's own messages ─▶ Surface ─▶ Remap ─▶ Particles ─▶ Monitor     the track's chain
                                                               │
                                                               ▼
                                                        its group's chain    the inner group first
                                                               ▼
                                                          Main's chain
                                                               ▼
                                                       the output's chain ─▶ the receiver
```

Read it from the left. Here the Remap gets the clip's own messages and the Surface's, but not those of Particles, which
come in after it. The Monitor sees them all, with the Remap's changes made.

So where you put a processor says what it works on:

- **On a track**: what comes from its left.
- **On a group**: everything its tracks send.
- **On Main**: everything in the set.
- **On an output**: everything that goes to that receiver.

On a group, Main or an output every message comes in at the left, so only the order of the processors matters there.

A track that sends to two outputs sends each message twice, once to each. A processor on it meets both, and a Delivery
remembers each output apart.

## Which one do I want?

| You want | Use |
| --- | --- |
| A control of your own Surface in the receiver's units | Its **Min** and **Max**. The face and the clip's lane then show those units too |
| Another range for one venue or one receiver, or for a Surface you'd rather not edit | A **Remap** on that track, group or output |
| Another range for typed messages, Triggers rows or Particles | A **Remap**. For one message you typed, an expression does it too: `/x {surface.x * 1920}` |
| Fewer messages from a control that jitters | Its **Threshold**. A Delivery drops only exact repeats |
| No messages from a control that others only read | Its **Send Mode**, Off. It keeps its value, and `{surface.key}` reads it |
| Fewer repeats from anything else | **Changes Only**, on a Delivery |
| Every control's value said again on a clock | The output's **Refresh** |
| A change said again straight away, in case it got lost | **Resend**, on a Delivery |
| Everything said once more, now | **Send All**, on a Delivery |
| A control that moves by itself, round the value you give it | An **LFO**, which isn't a processor: it moves the control before anything is sent, and goes on any track ([modulators.md](modulators.md)) |
| A limit on traffic | The output's **Frame Rate** and **Budget** |
| One track that plays several receivers in turn | A variable in the Surface's Target Path. **Send As**, on a Remap, where the messages come from other devices, or from several |

A Surface's parameter already sends only when its value changes, unless its Send Mode is Every Frame. With nothing but
such controls on a track, Changes Only has next to nothing to do.

## Picking messages

Both devices have a field called **Messages**, at the left when the device is open (▶ on its title bar). Empty, it picks
everything that arrives. Whatever it doesn't pick passes untouched.

The arrow in the field lists what has arrived, the newest first, each address with its last values. Choose one, or type a path:

| Typed | Picks |
| --- | --- |
| `/pad` | `/pad`, `/pad/xy`, `/pad/z` and all else beneath, but not `/pads` |
| `/p/*/pos` | `/p/1/pos`, `/p/left/pos` |
| `/p/?` | `/p/1` and `/p/a`, but not `/p/12` |
| `/p/[0-3]` | `/p/0` to `/p/3`. `/p/[!0-3]` picks the others of one character |
| `/{kick,snare}` | those two |

A wildcard never crosses a slash. The path is the whole address as it arrives, with the Paths of the track and the output in
front and after any Remap to the left. The line under the field says how many of the addresses that arrived it picks.

## Remap

### A pad to pixels

A pad on a Surface sends `/pad/xy 0.42 0.71`. The receiver wants pixels, 1920 by 1080, counted from the top.

1. Put a Remap to the right of the Surface and open it.
2. Move the pad, then choose `/pad/xy` from the Messages list. Two rows appear, X and Y. **In Start** and **In End** are filled
   from the pad's own range, 0 to 1.
3. On X, type 0 for **Out Start** and 1920 for **Out End**.
4. On Y, type 1080 and 0. A start above its end turns the range round.
5. Set **As** to Int on both.

The line at the foot now reads `sends /pad/xy 806 313`, which is what left.

Closed, the face shows each number as it came in, where it stands in its range, and as it left.

### The rows

A row takes one number of the message. Choosing a message from the list makes a row for each of its numbers, and **+ Number**
adds one. To delete a row, right-click it and choose **Delete**. Text, colours and Booleans pass as they are, and so does a number with no row.

- **In Start, In End**: what comes in. They are filled once, from the range the source declares. They don't follow the source
  afterwards.
- **Out Start, Out End**: what leaves. In a new row they are the same as In Start and In End.
- **Curve**: how the way between them bends, -1 to 1. 0 is straight; above it the way starts slowly, below it fast.
- **As**: the type it leaves as. **Same** keeps an Int an Int and a Float a Float. **Int** rounds to the nearest whole number.
- **Address**: an address of its own ([below](#a-number-at-an-address-of-its-own)).

**Outside**, at the left, is for all the rows. **Clamp** stops a number at the end of the Out range; **Extend** carries on past it in a
straight line.

**A new row changes nothing until you set its range.** Where the source declares no range, as with a typed `/freq 440`, the row shows a
likely one in grey, here 0 to 1000 on both sides, and every number passes as it came, on Clamp too. Type or drag any of the four numbers, or Curve,
and the row is set: the grey numbers become its own, with the one you changed. **As** and **Address** work on a grey row and leave it
grey. Undo brings the grey back.

A knob or a key that moves Out Start, Out End or Curve sets the row as your hand does. A clip's lane on one of them sets it for as long as
any clip on the track has such a lane, playing or not; delete the lane and the row is grey again.

### Moving a range while you play

A clip, a knob or your hand can move Out Start, Out End and Curve. Out Start and Out End then move **between the two numbers you
last typed**: with 0 and 1920 typed, a knob takes Out End anywhere from 0 to 1920, and no further. To give it more room, type the wider
number first and turn it down afterwards. Typing sets the room anew.

Moving a bound sends nothing. The next message leaves by it.

A clip's lanes reach the devices of its own track. A Remap on a group, an output or Main takes a knob or your hand.

### What the meters show

Score draws a number in the range it left in: between the two Out numbers you last typed, whatever moves them. So a pad sent as pixels
still moves in its whole square, and a number at an address of its own is one line. Where no one range is right, because a track sends to
two outputs and only one has a Remap, or a clip turns the Remap on and off, the number stands on the scale Score has for any number.

### Send As: another address

With Messages `/0` and **Send As** `/3`, `/0/tilt/gain` leaves as `/3/tilt/gain`. Send As takes the place of the part that Messages
picks, and what lies beneath it stays.

- With Messages empty, Send As goes in front of every address.
- `/` as Send As takes the picked part away.
- To change only the address, leave the rows as they are. A row changes nothing until you set it.

**With a variable.** Write a name in braces: `/{t}`. The device now has a control called `t`, with **Values** beneath the rows to say
what it may be: `0..3`, or a list of names such as `left, right, strings`. A clip's lane steps it, and so does a knob or a key. So one track can play
`/0`, then `/1`, then `/2`. Change the Values later, and the knob keeps the ones it was set to; if none of
them is left, it covers the whole new list, the same way round.

Stepping `t` sends nothing by itself. Each message goes to the address that `t` holds at its own beat.

### A number at an address of its own

Some receivers want X and Y apart. Give X's row the **Address** `/x` and Y's `/y`, and `/layer/pos 806 313` leaves as
`/layer/pos/x 806` and `/layer/pos/y 313`.

The part goes on the end of the address the message leaves for, after Send As. A number without an Address stays in the message, with
whatever else it holds. A message with nothing left in it isn't sent. If the output has **Bundle** on, the parts leave together in one
datagram, where one can hold them.

## Delivery

The line at its foot counts the last second: `62 in · 9 out`. Copies count as out. A clip, a knob or your hand can switch Changes Only,
Pass Again and Resend, and move Pass Again's time, Sent and Gap.

### Changes Only

A parameter on Every Frame says `/gain 0.5` thirty times a second. Through a Delivery the first goes on, and then one a second
until the number changes. The other twenty-nine are held back.

**Changes Only** is on when you add the device. A value goes on if it differs from the last one that did, at the same address and to
the same output. Only an exact repeat is held back: 0.5 and 0.50001 are two values, and so are 1 and 1.0, an Int and a Float.

**Pass Again** lets a repeat by after all once a second, or after the time you set, from 0.1 to 10 seconds. If the network lost the value, that puts it right.
It sends nothing itself: it needs a source that goes on repeating. Switched off, no repeat goes on.

If qtable couldn't send a message at all, because the network had gone, the next repeat goes on without waiting.

What Play and the output's Refresh say again always goes on.

### Hits

A hit is a message fired at a moment: by a clip, a pad, a note or a key. Every kick is the same as the last one, and you want them all,
so **Hits** stands on **Pass**.

A message typed in a clip is a hit too, even `/gain 0.5`. If your clips say the same thing over and over and you want that thinned, set Hits
to **Filter**. Hits are then held back as values are. A hit with no values, such as `/cue/go`, still always goes on.

### Key Arguments: many things at one address

Particles sends every point to one address, with the point's number first:

```text
/pt 1 2.50 4.00 1.00 1
/pt 2 7.25 3.10 1.00 1
```

To a Delivery that looks like one thing that never stops changing. And while any one point moves, Particles says them all, those
that stand still too. (It goes quiet by itself only when every point stands still.)

Set **Key Arguments** to 1, and the first number counts as part of
the address: each point now has a last value of its own, and one that stands still is held back as any
repeat is.

Leave it at 0 where the address alone says what the message is about. That includes a Particles whose Message Form
is Frame, since it sends all its points in one message.

When a point leaves, Particles sends its **End**. A Delivery always lets an End by, and forgets that point, so nothing it says later
brings the point back. It knows the point by the first number of the message, so keep the id first.

### Resend

With **Resend** on, a value that goes on is sent again: three times in all, 40 ms apart, unless you set **Sent** (2 to 4) and **Gap** (5 to
500 ms). A copy leaves with the output's next frame, so the gap can come out a little longer.

A newer value takes the place of the older one's copies. While a fader moves faster than the Gap there are none, and the value
it comes to rest at is the one said again.

**It helps when messages get lost**, above all with a broadcast over Wi-Fi. There, a message that fails is gone, and nobody asks for it again.

**It can't help with everything:**

- It doesn't copy hits. A second `/cue/go` would be a second go.
- It doesn't cure lateness. Wi-Fi to a single address usually repeats what it lost by itself, so messages there tend to come late rather
  than never.
- It is over in a moment. For a receiver that was away longer, use the output's Refresh, Pass Again or Send All.

As of December 2026 Resend hasn't been tried on a real network that loses messages. The tests show what leaves qtable, not what arrives.

### Send All

Your receiver has restarted and knows nothing. Press **Send All**: every value the Delivery remembers goes out once more, even with
Changes Only off. In MIDI Map Mode or Key Map Mode, click the pad, then press the note or key that should do it.

- It remembers what has passed it, so put it on the output if you want everything that goes there.
- It says values, not hits. A message typed in a clip isn't among them.
- It gives way to what you are playing. Clips, pads, launches and knobs go first, and it starts at most about 20 ms after you press it.
- It says only addresses your set still uses. Change a track's Path, or a Send As, and each value it remembers goes to the new
  address, whether a clip or your hand moved it last. Nothing goes to the old one.
- An address that is only not in use at the moment counts as used. With `/{t}` in Send As it says `/0`, `/1` and `/2`, wherever `t`
  stands. Take 2 out of the variable's values and `/2` is left out.
- It says each value as the receiver last heard it. Move an Out End, and the values that went out before keep their numbers until
  their source sends again. Only one whose address changes as well, or that another Remap now takes, is worked out anew.
- If two values now go to one address, it says the newer.
- It leaves out muted tracks, devices that are off or deleted, and points that have ended.
- With Key Arguments 0 it knows only the last point of a Particles.
- It says at most 256 values in a frame. With thousands, a clip hit due meanwhile can come some milliseconds late.

## Things that may surprise you

- **A Delivery goes to the right of a Remap.** It compares what reaches it. To the left it would hold back a value that a moved
  bound, or a new Send As, has made different. To the right it also drops the repeats that rounding to Int makes.
- **When several things send to one address, put the Delivery on the output.** On one track it can't know that another track has said something
  else there since, and may hold back or say again the wrong value.
- **Choosing Particles' `/pt` in a Remap makes a row for the id as well.** It is grey, and the ids pass as they came. Leave it so: once you set
  its range, Clamp makes one point of all the ids past its end.
- **A mute ends the copies.** Those still to come when you mute a track are dropped, and unmuting doesn't bring them back. The Delivery still
  remembers what the receiver last heard.
- **Under a Budget, copies go last.** One that finds no room is skipped. The Budget counts a value before a Delivery sees it, so one that is
  then held back has used its room.
- **Moving a Delivery makes it forget**, and so does anything that passes while it is off. The next value at each address then goes on. Stop and
  Play don't make it forget.
- **Changing a track's Path sends nothing by itself.** The next value goes to the new address even if it repeats the last one, since
  nothing has been said there yet. Send All says them all there at once. The receiver may still hold what it heard at the old address.
- **A Delivery whose Messages names the old address no longer finds the values at the new one.** Send All leaves them out, and once
  you change Messages as well it knows only what has passed since. An empty Messages has no such gap.
- **A Monitor shows what reaches its place, on any chain.** Put one before a Delivery and one after it to see what was held back. The Monitor in the left
  column shows what left qtable.

## What it costs

Measured on one Mac (an M2) in December 2026, a processor added 0.5 to 2.8 millionths of a second to each message, and in ordinary sets no
clip hit left more than a tenth of a millisecond late.
