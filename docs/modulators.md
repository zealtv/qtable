# Modulators: the LFO

A modulator moves controls for you. It sends nothing itself: the controls it moves send, from their own devices, to their own
addresses.

qtable has one, the **LFO**: a wave that takes a control up and down round the value you gave it. The value stays yours.
Turn the control while the wave runs, and the wave goes on round the new value.

[examples/modulators.qtable](../examples/modulators.qtable) shows it at work, one idea to a track. Open it with
`./qtable-gui examples/modulators.qtable` and press Play.

## Moving a slider

1. Right-click the slider and choose **New LFO**, under **Modulate with**. An LFO lands straight after the slider's device, and
   moves it by a quarter of its range to each side.
2. Press Play. An LFO moves only while the set plays.
3. On the LFO, set **Wave** and **Rate**, and beside the slider's name how far it goes, its **Depth**.

An LFO can move any slider, dial or number box in the set, on any track: a Surface's, those of Particles, Remap and Delivery, either
number of a pad, either end of a span, each part of a colour that is sent as several numbers. It can't move a switch, a list of options, text,
a path variable or another modulator.

## Joining more

One LFO can move many controls, and several LFOs can move one: what they do adds up. A second LFO on a track is named **LFO 2** when it's made, a third
**LFO 3**, and each keeps its name until you rename it. Start from whichever end is at hand.

- **From the control**: right-click it. **Modulate with**, at the end of the menu, has **New LFO** and each LFO in the set that doesn't move it yet, those
  on its own track first. A pad has a list for X and one for Y.
- **From the LFO**: click the sine at the right end of its title. The **Mod** tab opens in the left column and lists what the LFO moves, and under that
  the controls you could add, track by track. Double-click one to add it. A device with more than four has a row for all of them at once.
- **With both in view**: while the Mod tab is about an LFO, ⌘-click a control to add it (Ctrl-click on Linux). With ⌘ held, the control under the
  pointer has an orchid frame if the click will add it, and a grey one with a bar through it if it can't. On a pad or a span, click the number you want:
  X or Y, the low end or the high. The status bar says what was added, or why nothing was.

You can also drag an LFO from **Modulators** in the Browser onto any chain. It moves nothing until you add a control. Where it sits in
the chain changes nothing about what it moves; with Sync at Clip, the track it is on matters ([below](#sync-what-it-keeps-time-with)).

## The Mod tab

Select an LFO and the tab lists what it moves. It stays on that LFO while you play the set, launch clips and turn controls, and the sine on the LFO's title is
lit as long as it does. Select another LFO, or another device by its title, to leave it; **×** beside the tab's title leaves it too. With no LFO there, select a control to
list what moves it, and what could. With neither, the tab lists every modulation in the set.

- Click a row to go to its control, which gets a frame, and to set its Depth, Polarity, Curve and On at the foot of the tab. The up and down arrow keys step
  from row to row in the same way.
- Press a control that the LFO moves, or click its bar on the LFO, and its row is selected.
- A control with one modulation has that row selected for you.
- **Hold** keeps the list on what it is about while you select other things. The field under it filters the rows by name.
- Delete removes the selected row.
- Delete a control, its device or its track, and each LFO elsewhere that moved it loses that row. The status line says how many went,
  and one undo brings everything back.
- While the tab is about an LFO, each track that holds something the LFO moves has a sine on its header.

## How far, and which way

Each control an LFO moves has settings of its own:

- **Depth**: how far it goes, in the control's own units. Below 0 it goes the other way: down where the others go up.
- **Polarity**: **±** goes to both sides of your value. **+** starts at your value and goes one way, up, or down with a Depth below 0.
- **Curve**: how the way between the two ends bends, -1 to 1. 0 leaves the wave as it is.
- **On**: off, the control returns to your value and the row keeps its settings.

Depth stands on the LFO too, beside the control's name. All four are in the Mod tab, and a right-click on a control's row on the LFO switches it
**Off** or **On** or removes it.

A control never leaves its range. If your value stands near an end, the wave goes flat there: move the value towards the middle, turn the Depth
down, or use **+**.

Wave, Rate, Phase and each Depth can be moved in turn, by a clip's lane, a knob or a key, though not by another LFO. The Rate in turns a second takes a knob or a key but no lane. A lane that takes a Depth up from 0
brings a movement in gradually.

## Sync: what it keeps time with

**Sync** and **Phase** are under the wave.

| Sync | The wave |
| --- | --- |
| **Clip** | Starts again at each launch on the LFO's own track. Before the first launch it counts from Play. When the clip stops, it runs on |
| **Set** | Keeps to the set's bars, whatever you launch |
| **Free** | Runs by the second, whatever the tempo. **Rate** is then in turns a second |

A new LFO is at Clip. A group, an output and Main have no clips, so put the LFO at Set or Free there.

**Phase** says where in its turn the wave starts, in degrees. Two LFOs with one Rate, a quarter of a turn apart (0 and 90), take a pad round in a circle:
one on X and one on Y.

## Stop

Stop holds the wave where it is, and each control stays where the wave had taken it. Play sets it going again. To bring the
controls back to your own values, switch the LFO off.

## What a moved control shows

![The sliders, dials, pads and spans of a Control Surface, each with a small sine at its corner, a band for how far the LFO takes it and a line where it stands now.](images/modulated-controls.png)

- **A sine** at the corner: an LFO is joined to it. The sine is orchid while the LFO moves the control, and takes the control's own ink while the LFO, or this
  control's row on it, is off. **Click the sine** to see in the Mod tab what moves the control. A drag that starts on the sine turns the control as always.
- **A band**: how far the control goes.
- **A line**: where it stands now. On a dial and a pad it is a dot.

The bar and the number are your value, or the clip's. What was sent reads in the line at the foot of the Surface, with the pointer
on the control. The Info View says which LFO moves the control, how far, and where it stands now.

A number box with no range has only the sine.

Right-click a moved control for **Show in Mod**, and for **Go to** and **Remove from** each LFO that moves it.

A Monitor names the LFO beside the control: `LFO → Lights · Dimmer`. Click the message to go to the control.

## When nothing moves

- The set is stopped. An LFO moves only while it plays.
- The LFO is off, or the control's row is: the sine isn't orchid.
- The Depth is 0.
- The slider was made a switch or a list since. The LFO keeps the row, greyed, and moves it again if you change it back.
- The track is muted, or the control's device is off: the control moves on screen and nothing is sent.
