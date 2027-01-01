# Device presets

A preset is one device saved to a file: a Control Surface, Particles, Triggers or a Remap, set up the way you left it. Load it onto any track, in any set.

## Saving one

Right-click the device's title bar and choose **Save Preset**. There is no dialog: the preset takes the device's name, so rename the device first (⌘R) to choose another. If the name is taken, the new one gets a number (`Seat 2`), so a save never replaces a preset. The Browser opens and selects it.

A Monitor and a Delivery have no presets, so their menus have no Save Preset.

## What a preset holds

| Device | What is saved |
|---|---|
| Control Surface | Its events and parameters, with their descriptions and controls; its Target Path and variables; its current values |
| Particles | Its settings: how points move, the bounds and units, the addresses it sends to, the seed and the id offset |
| Remap | The messages it picks, its rows with their ranges, curves, types and addresses, Outside, and Send As with its variable |
| Triggers | Its rows and its Path |

Every preset also holds the device's name, its on/off switch, and each Output its track sends to: the name, host and port, Path and latency. A track that sends to Main names no Output.

It leaves out what belongs to the set: clips, envelopes, MIDI and key mappings, and the track's own Path. A Control Surface imported from a receiver keeps what it needs to be refreshed, but not the receiver's whole reply.

## Loading one

Open the Browser (⌥⌘B). ▶ beside a device, or the Right arrow, opens its folders and presets. Then do one of these:

- drag the preset onto a track, or to a place in a track's chain;
- drag it to the empty space right of the last track, for a new track with the preset's name;
- select a track, and double-click the preset or press Return.

On a Mac with `qtable.app` installed, you can also double-click a `.qpreset` file in Finder, wherever it is. It goes on a track of its own in the set that is open: the empty track of a new set you haven't changed, otherwise a new track at the end, with the preset's name. Several at once get a track each. The file stays where it is, and isn't added to your library.

One undo takes it back. You get a copy: changing the device later doesn't change the file, and changing the file doesn't change devices you already loaded.

**Where it sends.** For each Output the preset names, qtable uses your set's Output with that name. If there is none, but the track already sends to Main and Main has the same host and port, Main does the job and nothing is added, so nothing is sent twice. Otherwise it uses an Output with the same host and port, and if there is none of those either, it adds the preset's own. The track keeps any Outputs it already had, unless it follows its group: then it takes the preset's Output alone, and stops sending where the group does. A grouped track that Main already covers goes on following its group. An Output that was already in your set keeps its settings, its Path included, and that Path goes in front of the preset's relative addresses. The status bar names the Output: "Loaded bopOS › Seat on Kick: 2 entries, sending to bopOS (127.0.0.1:9001)".

**Loading sends no values.** Each value goes out when its control next moves, and all of them go out when you press Play. These still send by their own rules, as they would from a device you made by hand:

- turning on a track that was off sends every value on it;
- while playing, a parameter set to Every Frame, an envelope, and a Particles device's points all send;
- an Output with Refresh on resends its values at its interval.

A Control Surface whose **Send at Play** is off, which a preset keeps, sends less: Play sends none of its values, turning its track on sends none, and Refresh repeats only what its controls have already sent.

**Two copies of a Particles preset** start from the same seed and number their points from the same id offset, so they send the same points under the same ids. Change the seed or the id offset on one of them.

## Where presets live

In a folder tree in your Documents folder, one folder per device:

```
Documents/qtable/User Library/Presets/
    Control Surface/
        bopOS/
            Seat.qpreset
        Lighting desk.qpreset
    Particles/
    Remap/
    Triggers/
```

The Browser shows these folders as they are on disk. To rename, delete or sort presets, do it in the Finder: right-click a row in the Browser and choose **Show in Finder**, or click the folder button at the top of the Browser. When you come back to qtable, the Browser lists the folders again. qtable makes the folders the first time you save a preset or ask to see one of them.

Set `QTABLE_LIBRARY_PATH` to keep the library somewhere else ([environment.md](environment.md)).

**A dim row can't load.** Point at it with the Info View open (press ?) to see why. Either qtable can't read the file, or the file holds another kind of device: a Particles preset in the Control Surface folder, for example. qtable reads a file when you first point at it or select it, so a bad one isn't dim until then.

## Presets that ship with qtable

They sit in the same folders as yours, and the Info View marks each one "Shipped with qtable". They live inside the application, so there is no file to show. To change one, load it, edit it and save your own. A file of yours with the same name in the same folder takes a shipped preset's place, so you can also correct one yourself.

### AbletonOSC

Three Control Surfaces that drive Ableton Live 11 or later through [AbletonOSC](https://github.com/ideoforms/AbletonOSC), a free add-on you install in Live. It listens on port 11000; for Live on another machine, change the host of the Output the preset adds.

| Preset | What it does |
|---|---|
| Song | Play, continue, stop; launch scenes; tap tempo, locators, Capture MIDI and Session Record; the tempo, metronome, loop and launch quantisation |
| Track | A track's volume, pan, one send, mute, solo and arm; stop its clips; select it |
| Clip | Launch or stop a clip or a slot; stop a track; select a slot; mute or transpose a clip |

- **Numbers count from 0.** Live's track 1 is 0 here, and so is scene 1.
- **One number picks the track.** Every entry of the Track preset goes to the track its variable `track` names, so change that one number to aim them all at another track. `{track}` beside an entry's name says so. Clip has `track` and `scene`, for every entry that needs them. Changing one sends nothing: the next control you move, or event you press, goes to the new place.
- **Play sends nothing.** All three have Send at Play off, so Live keeps its own settings when you load one or press Play. A value goes out when you move its control, and an event when you press it or a clip hits it. qtable's controls don't show what Live has, so Live's value jumps to qtable's the first time you move one.
- **They only send.** qtable doesn't read Live's state back.

Their addresses come from AbletonOSC's README as of 2025-11-19, and were checked in Live 12.1.1 on 2026-12-23. One is unproven: Live took Capture MIDI's message, but no captured clip was seen. Each preset's Info View says what it was last checked against. If AbletonOSC changes an address later, a preset goes on sending to the old one and nothing on screen says so.

qtable isn't affiliated with Ableton or with AbletonOSC.

### Resolume

Three Control Surfaces that drive [Resolume](https://resolume.com) Avenue or Arena 7. In Resolume's Preferences, under OSC, turn on OSC Input; it listens on port 7000. For Resolume on another machine, change the host of the Output the preset adds.

| Preset | What it does |
|---|---|
| Composition | Launch a column, the next or the one before; disconnect all; tap tempo and resync; the tempo, master, opacity, volume, speed and crossfader |
| Layer | Launch a layer's next or previous clip, clear or select the layer; its master, opacity, volume, speed, transition time, bypass and solo |
| Clip | Launch or select a clip; its opacity, playback position and speed; its position, scale and rotation |

- **Numbers count from 1**, as Resolume's do: layer 1 is the bottom one.
- **One number picks the layer.** Every entry of the Layer preset goes to the layer its variable `layer` names. Clip has `layer` and `clip`, and Composition has `column`, for Launch Column alone. Changing one sends nothing: the next control you move, or event you press, goes to the new place.
- **Tempo, speed, volume, position, scale and rotation read in Resolume's own units**: beats a minute, decibels, pixels, per cent and degrees. Resolume takes such a number after the letter `a`, so each of these messages has two arguments, and the Surface has a variable `unit` whose one value is `a`. The other controls send 0 to 1.
- **A press sends the number 1**, from a variable `press` whose one value is 1. Resolume needs no 0 after it. Leave `press` and `unit` as they are.
- **Leave the Path of the track and of the Output empty.** Layer, Clip and Launch Column use the Target Path, and a Path above it would come before `/composition`.
- **Play sends nothing, and they only send.** Send at Play is off, as in the AbletonOSC presets, and qtable doesn't read Resolume's state back. Resolume's value jumps to qtable's the first time you move a control.

Their addresses come from [Resolume's list of OSC addresses](https://resolume.com/support/en/osc), read 2026-12-30, and were checked in Resolume Avenue 7.29.0 the same day. A positive Position Y moves the clip down.

qtable isn't affiliated with Resolume.

## Editing the file

A `.qpreset` is a small set, in the same text format as any other ([file-format.md](file-format.md)). The **Open** button takes one, and **Save** writes it back to the same file. The Browser offers the first device on the first track and ignores anything else in the file.
