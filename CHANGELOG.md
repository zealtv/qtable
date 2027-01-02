# Changelog

One entry per release, newest first. "Format" is the project file version the release writes. Releases up to format 16 read all older formats; format 24 read only itself; format 25 read formats 24 and 25; format 26 read formats 24, 25 and 26; format 27 read formats 24 to 27; format 28 read formats 24 to 28; format 29 read formats 24 to 29; format 30 read formats 24 to 30; format 31 read formats 24 to 31; format 32 read formats 24 to 32; format 33 read formats 24 to 33; format 34 read formats 24 to 34; format 35 reads formats 24 to 35. See docs/releasing.md for how releases are made. Entries before v3.12.0 were written while qtable was developed privately: before each version shipped, the maintainer tried it by hand in "tour" rounds, and older entries mention them.

## v4.16.1 (2027-01-02) — format 35

Each row of a script makes its own random choices, and the help holds still as you point along a row.

### What's new

- Two rows with the same `pick`, `rand`, `shuffle` or `chance(…)` now choose apart. To have them choose together, give the choice a name in both: `{pick(1..9; k)}`.
- The Info View changes only when the pointer reaches something new, and tells a function from its name to its closing bracket.

### Fixed

- Braces among a row's marks no longer take an expression's colour in a script that is set in throughout.

### Before you upgrade

- Scripts with random choices play other values than they did in v4.16.0. Rows that matched because they were spelled alike need a name to match again. Message lanes and Triggers play as they did.

### Details

- **Each row of a script makes its own random choices.** In v4.16.0, `x /a {pick(1..9)}` and `x /b {pick(1..9)}` always sent the same number on the same beat, because they are spelled alike. Now they choose apart, and so do two rows typed exactly alike. The messages a row sends together still share a choice. **Scripts with `pick`, `rand`, `shuffle` or `chance(…)` in them play other values than they did**, and then the same ones each time, as before. To link two rows again, give the choice a name in both: `{pick(1..9; k)}`. Messages in lanes and in Triggers play as they did.
- **The Info View holds still as the pointer crosses a row.** It changed at every space, from the word to the row and back. Now a space tells the word before it, so the help changes only at a new word. A function is told from its name to its closing bracket, its commas and numbers with it, where they told the braces. Point past the end of a line for the line itself.
- In a script whose every row is set in by a space or more, braces among the marks no longer have an expression's colour. They hold none there, and Apply refuses them.

## v4.16.0 (2027-01-02) — format 35

Scripts: a clip can hold a page of text that plays, a line for each rhythm with the message it sends.

![The Script tab of a playing clip: a beat and a fill by name, then rows for a kick, a snare and a hat, each with the message it sends, and the step each row has reached lit](https://raw.githubusercontent.com/zealtv/qtable/v4.16.0/docs/images/beat-script.png)

### What's new

- **Write a rhythm as text.** In a clip's new **Script** tab, `x... x... /kick 1` plays. Rows take accents, chance, swing, notes, chords, scales and fades, and light up as they play.
- **Help where you type.** The Info View tells the word at the cursor. Command-? (Ctrl-? on Linux) opens a Reference of everything you can type, in scripts and in messages.
- **Scripts in the Browser.** Eight come with qtable. Drag one onto a clip or an empty slot, and save your own beside them.
- **Scripts and controls work together.** A script can read a track's controls and move them, and **Add controls** makes the ones it asks for.
- **Send Mode Off** keeps a control to yourself: it moves, and scripts and messages can read it, but it sends nothing.
- **Select on Launch** can be switched off in Settings, so launching a clip leaves your selection alone.
- **A guide and an example set**: docs/scripts.md and examples/scripts.qtable.

### Fixed

- In a set with a track that sends early, a clip sped up or shortened just before a scene's follow action no longer takes the place of that scene's clip.

### Before you upgrade

- Sets saved here are format 35, which v4.15.0 and older can't open. Keep a copy of any set you may need there. Sets from format 24 on open here as before.

### Details

### Added

- **Script**, a fourth tab of the clip editor: a page of text where a clip's rows are written, `x... x... /kick 1`, coloured by kind of word.
  - A clip that holds only a script opens on this tab, until you choose another for it.
  - Return makes a line; **Apply**, or Command-Return, puts the text in the set as one undo step. A bar marks each line that isn't applied. A mistake is found when you apply: its line is outlined, its word underlined, and the status bar says what is wrong.
  - The first script applied in a clip with no events or envelopes turns its Loop on, in the same undo step. A clip that has them keeps its Loop, and so does any later Apply.
  - An edit that isn't applied stays with its clip until you quit, and isn't saved. Save says so, and Quit, New and Open ask first, naming the clips. Revert to Applied, in the right-click menu, puts the applied text back.
  - **Add controls** makes the controls that the script's `control` lines name and the track lacks, at Send Mode Off, on its first Surface or a new one. It changes none that is there.
  - Inside a message, and in the braces after `chance`, the names that can be read there are offered as you type. An expression among the marks is refused with where it goes. Command-/ turns lines into comments and back.
  - A script reads a control as the track's Surface would send it, moved by envelopes and LFOs too. Where the track lacks the control, has two of the name, or has one of another kind (a switch for a number), the script plays on with the default in its `control` line; a control on another scale is used as it is. The status bar says so once, for all but a control the track simply lacks. One removed while the clip plays gives its default from the clip's next launch quantisation, and the status bar says that too.
  - A row sets a control with the line a message does, `surface.gain += 0.1`. It automates the control, as an envelope of the clip would: a hand holds it until Re-Enable Automation or the next launch while the script counts on unheard, an envelope of the same clip goes before it, and an LFO adds to it. So a hand doesn't reset a script's count, as it does a message's.
  - While the clip plays, its text lights up in step with what is heard, track delay included: the step each row has reached, each hit, and each message as it goes. A line you have changed stays dark until it sounds. **Highlight**, beside Add controls, switches this off for every clip, and is kept on this computer. While it is off, v4.15.0 and older can't read this computer's settings file, as with Select on Launch below.
- **The Info View tells the script's words.** Point at a mark, a word or a name in a script, or move the cursor to it, and the Info View says what it does, with a line that uses it. Of a control it says the value it has on the track, and of a row's name, the line that names it.
- **Reference** in the Browser, after Scripts: everything that can be typed in a script, in folders. Command-? in the text goes to the word at the cursor (Ctrl-? on Linux), and **Show in Reference** in its right-click menu to the word under the pointer. Return or a double-click types the row: an example on a line of its own, or a name at the cursor. Its right-click menu has **Insert at Cursor** and **Copy Example** (Command-C). Escape goes back to the text. What a script doesn't do yet is dim.
- **The same in a message.** In the Message field and a Triggers row, the Info View says what the word at the cursor does, and Command-? opens the Reference at it. Return there types the row into the message, half typed as it is. What only a script's rows take is dim.
- **Scripts** in the Browser, after the devices: scripts kept as plain text files, `.qscript`, in `Scripts` in your library, in folders of your own.
  - Drag one onto a clip to replace its script and nothing else (an empty clip's Loop goes on, as with Apply), or onto an empty slot to make a clip with its name, one bar long with Loop on. In a clip that is playing, the new script comes in on the clip's launch quantisation. Return and a double-click use the selected slot. Each is one undo step and sends nothing. The Script tab opens on it, and the status bar names the controls the track lacks.
  - If the clip's Script tab holds an edit that isn't applied, Undo brings that back along with the old script.
  - **Save as Preset**, in the right-click menu of the script's text, saves it under the clip's name, once any edit is applied.
- **Eight scripts** come with qtable, in `Examples` under Scripts: Beat with a Fill, Build-up, Busy Hats, Chords and Bass, Filter Sweep, Five Against Seven, Melody and Moving Chords. Each opens with what to change first.
- A guide to scripts, docs/scripts.md, and an example set, examples/scripts.qtable.
- In the grid, three short lines mark a clip that holds a script. They stand on an orange square where the script doesn't play.
- Select on Launch, in Settings under a new Launch tab, on at first as qtable has always been. Switch it off and launching a clip, a group's slot or a scene, from the grid, by a key or by MIDI, leaves the selection and the Detail View as they were. A click on a launch square still takes the keyboard from a field you are typing in. The mapped Scene Launch still moves on to the next scene. While it is off, v4.15.0 and older can't read this computer's settings file: they leave it as it is and start with default settings, MIDI Remote off.
- **Send Mode Off**, beside Continuous, On Release and Every Frame: the control holds its value, takes envelopes, mappings and LFOs, and messages can read it (`{surface.gain}`), but it sends nothing itself, not when moved, at Play or at Refresh. Its path stays, dimmed. Taken off Off while playing, it sends its value once.

### Changed

- Inside an address, `ms(` and `sec(` are no longer offered as you type: no address takes them, since they may have no value.
- Sets are saved as format 35, which v4.15.0 and older can't open. Sets from format 24 on open here as before.

### Fixed

- In a set with a track that sends early, a clip sped up or shortened just before a scene's follow action no longer takes the place of that scene's clip on its track. Its own follow action, brought to before the scene's, now does nothing there.

## v4.15.0 (2027-01-01) — format 34

LFOs that move any slider, dial or number, a Mod tab to set them up in, and new tracks made by dropping things beside the last one.

![Controls that an LFO moves: sliders, dials, number boxes, pads and spans, each with a small sine at its corner, a band for how far it goes and a mark where it stands now](https://raw.githubusercontent.com/zealtv/qtable/v4.15.0/docs/images/modulated-controls.png)

### What's new

- **LFO**, a device that moves other controls up and down round the value you give them, in time with each clip, with the bars or by the second. One can move many controls, on any track.
- **The Mod tab** lists what each LFO moves. Command-click (Ctrl-click on Linux) a control to add it, or right-click one and choose Modulate with.
- **Drop a device, a preset or part of a receiver** right of the last track to give it a track of its own. Drop an app or a receiver there to add its Output.
- **Command-I and Command-T** add a scene and a track from anywhere in the window, and the grid's empty ground has a right-click menu for both.
- **A guide and an example set** for the LFO: docs/modulators.md and examples/modulators.qtable.

### Fixed

- A ramp that ends just before another control's step, or a clip's launch, on the same Output sends its last value.
- Renaming a track, and other small edits, hold up playback far less in sets with many envelopes.
- A held arrow key no longer puts a control's value back after you drag it, or changes the other end of a Span.
- After you add an Output from the Browser, the Detail View shows its settings.

### Before you upgrade

- Sets saved here are format 34, which v4.14.0 and older can't open. Sets from format 24 on open here as before.
- Return on a receiver's own row in the Browser now opens or closes it. To import the whole receiver, drag the row onto a track.

### Details

### Added

- LFO, a new kind of device that moves other devices' controls up and down round the value you give them. Right-click a slider, a dial or a number box and choose Modulate with, then New LFO or one the set has already. One LFO can move many controls, on any track, each by its own Depth, Polarity and Curve; a pad's X and Y are chosen apart.
- An LFO keeps time with each clip launch, with the set's bars or by the second, as a sine, triangle, saw or square. A Stop holds every control where it stands, and switching the LFO off gives each back its own value. Its Wave, Rate, Phase and Depths take envelopes and mappings, except the Rate in Hz, which takes no envelope.
- An LFO added from the Browser lands straight after the selected device.
- The Mod tab, beside Browser and Monitor, lists what modulators move. Click the sine on an LFO's title to list its controls and add more, track by track; select a control to see what moves it, or neither for every modulation in the set. Double-click a row with a + to join it; a device with more than four controls joins whole, in one undo step.
- Click a modulation, or step to it with the arrow keys, to go to its control, which gets a frame. Below the list, set its Depth, Curve and Polarity, switch it off, or remove it.
- The Mod tab stays on its LFO while you launch clips and turn controls, and the sine on that LFO is lit. Hold keeps it there whatever you select, and Filter finds a control by name anywhere in the set.
- While the Mod tab is about an LFO, Command-click (Ctrl-click on Linux) a control to add it. A frame under the pointer says first whether it will be added, and the status bar says what was done or why not. On a pad or a span, click the number you want.
- A second LFO on a track is named LFO 2 when it's made, and each keeps its name as others come and go. Two that still have one name, as in an older set, say what each moves first, as in LFO (Dimmer).
- Select a control that has one modulation and the Mod tab selects that row, with its Depth ready to set.
- Deleting a control, a device or a track that an LFO elsewhere moves says in the status line how many modulations went with it. One undo brings them back.
- A control's right-click menu ends with what modulates it: Show in Mod, Go to and Remove from for each LFO that moves it, and Modulate with, New LFO first.
- A control that an LFO moves shows it: a small sine at its corner, a band for how far it goes and a line where it stands now, while the bar and number stay yours. Click the sine to see in the Mod tab what moves it.
- The Info View says which LFO moves a control and how far, the line at a Surface's foot reads what was sent, and a Monitor names the LFO beside the control.
- A guide to the LFO, docs/modulators.md, and an example set, examples/modulators.qtable.
- Drop a device, a preset or part of a receiver right of the last track and it gets a track of its own, in one undo step. A device that makes messages, a preset and a receiver's part each name the track.
- Drop an app such as Resolume right of the tracks to add its Output. The words beside the pointer say what a drop will do, and stay readable at the window's right edge.
- Add a receiver as an Output without importing it: drag its own row among the Outputs or right of the last track, or right-click it and choose Add as Output. If the set has that Output already, you go to it. A receiver you haven't opened is asked for its address first.
- Right-click the empty ground of the grid, under the clips or right of the tracks, to insert a track, an Output or a scene.

### Changed

- The Browser and Monitor come back where they were scrolled when you return to their tab.
- A right-click menu taller than the window scrolls.
- Command-I adds a scene and Command-T a track, whatever is selected and wherever you are in the window. What you are typing is entered first. With only a track's title or Main's selected Command-I did nothing; now the scene goes last.
- Sets are saved as format 34, which older versions don't open. This version opens formats 24 to 34.
- An app dropped on a track selects the track and opens the Outputs on the one it now sends to.
- A preset opened from Finder names its new track.
- Return on a receiver's own row in the Browser opens or closes it, as a double-click does. It used to import the whole receiver onto the selected track; drag the row onto a track for that.
- Renaming a track, and other edits that touch no automated control, hold up playback far less in sets with many envelopes.

### Fixed

- A ramp that ends just before another control's step, or a clip's launch, on the same Output now sends its last value.
- Clicking a number on a Span selects it even if the pointer moves a little.
- A small wobble on a colour's brightness or alpha strip no longer takes the colour from the clip.
- An arrow key held on one end of a Span no longer sets the other end when you press that.
- Switching to another app in the middle of a drag, with an arrow key held, ends the drag.
- The outline of the selected control is whole at every zoom and at the edge of a list, as on an LFO's Depth.
- In Light, a Monitor's line that has just changed is a dark orange you can read.
- A held arrow key no longer puts a control's value back after you drag or double-click it with the mouse.
- Opening another set while a receiver is still being asked no longer puts its import in the new set.
- After you add an Output from the Browser, or go to one, the Detail View shows its settings instead of "No track selected.", and the arrow keys stay in the Browser.

## v4.14.0 (2026-12-31) — format 33

Clips at half or double speed, rows that fire when a track stops, and receivers such as Resolume straight from the Browser.

![qtable playing a small show: a meter on each strip, a clip's lanes beside its Half and Double buttons, and the track's devices below](https://raw.githubusercontent.com/zealtv/qtable/v4.14.0/docs/images/session-view.png)

### What's new

- **Half Speed and Double Speed** buttons make a clip take twice or half as long, even while it plays.
- **Fire on Stop**: a Triggers row can fire when its track stops, for a blackout or a fader back to zero.
- **Resolume and other apps that take OSC** show up under Receivers. Double-click one, or drag it to the Outputs, to get its Output.
- **Double-click a set in Finder** to open it (macOS).
- **Follow actions start clips early** on tracks set to send early, as launching by hand does.

### Fixed

- Dragging from the Browser keeps the grid where it is, scrolls it at the sides, and lands on the track under the pointer.
- Delete no longer removes whole tracks after the selected slot's scene or group has gone.
- Pasted clips no longer play the wrong Surface after an undo or a delete.
- A path variable keeps the value you gave it when you change its list.

### Before you upgrade

- Sets saved here are format 33, which v4.13.0 and older can't open. Sets from format 24 on open here as before.

### Details

### Added

- **Double-click a set in Finder to open it** (macOS, with `qtable.app`), with the usual question if the open set has unsaved changes. If that set is open already, it stays as it is and keeps playing. A `.qpreset` file loads onto a track of its own in the set that is open.
- **Receivers lists apps that take OSC but publish no OSCQuery namespace**, such as Resolume, when they announce their port on the network. Double-click one, or drag it to the Outputs, to make an Output at its address and go to it. Drag it onto a track to route the track there.
- **Half Speed and Double Speed**: two buttons in the clip box make a clip take twice or half as long. Every hit, envelope point, marker and loop moves, Unlinked envelopes included, in one undo step. A clip that is playing goes on from the same point at the new speed, and so does an undo.
- **Fire on Stop**: right-click a Triggers row to have it fire when its track stops playing, for a blackout or a fader back to zero. It goes once, after the clip's last hit, and not when another clip takes over. A small square marks the row.

### Changed

- **Follow actions start clips early on tracks set to send early**, as launching by hand does. The old clip ends as much sooner, and a scene's tempo is on time for those tracks. In a set with such a track, a clip you launch or stop by hand just before a scene's follow action now holds. Follow Actions turned off just before the beat still take the action back, but a message already sent early stays sent.
- A clip that doesn't loop now stops showing as playing at its end on a track that is muted, soloed away or without an Output. Before, it showed as playing until the track was heard again.

### Fixed

- Dragging from the Browser no longer sends the grid back to its first track. Held at a side of the tracks or the Outputs, the drag now scrolls them, so a device reaches a track that was out of sight. The drop lands on the track shown under the pointer, also when the grid is scrolled down, and no longer flickers to "Drop on a track" while you move.
- A selected group slot, and its open right-click menu, stays with its scene when scenes are added, removed, moved or undone, as a clip slot does.
- Delete no longer removes whole tracks after the selected slot's scene or group has gone.
- Pasting a clip after undoing or deleting the Control Surface it played no longer puts its hits or envelopes on another Surface that happens to have the same address.
- A path variable you moved by hand, or that a clip left at a value, keeps that value when you change the variable's list. If the value is gone, it goes to the nearest one, as envelope points do.

## v4.13.0 (2026-12-30) — format 32

Presets for Resolume, quicker ways to add controls and fill groups, and time selections that behave as in Live.

### What's new

- **Three Control Surface presets for Resolume**: Composition, Layer and Clip.
- **+ Param** has an arrow that lists the controls, so a new parameter can start as an XY pad, a Dial or a Swatch.
- **A group's slot** takes a paste, ⌘E for its row's stop buttons, and a right-click menu.
- **Dragging a time selection** on an envelope takes both its ends, and the line outside keeps its shape.
- **Send All** gives way to the clips, pads and knobs you are playing.
- **Large sets open faster**: a 6 MB import in under half a second instead of nearly nine.

### Fixed

- A mapping on a path variable keeps its values when you change the variable's list.
- The keys stay on the grid after a rename or a right-click menu, so ⌘D works straight away.
- Hits keep their time when two scene follow actions with tempos come close together.

### Details

### Added

- **+ Param ends in an arrow that lists the controls.** Choose Dial, XY, Swatch or another, and the new parameter has it from the start, in one undo step. **+ Param** itself still adds a slider at once.
- **Three Control Surface presets for Resolume**: Composition, Layer and Clip, checked in Resolume Avenue 7.29.0.
- **A group's slot takes more.** Paste puts clips into the group from its first track, folded or not; ⌘E takes the stop buttons of the row's empty slots, or gives them back; and a right-click opens a menu for the row's clips, colours included.

### Changed

- Dragging a time selection on a slider's, a colour's or a span's envelope takes both its ends, as in Live: the line within moves, and the line outside keeps its shape. A colour picked for a time selection leaves the fades outside alone where a point stands on its end.
- **Send All gives way to what you are playing**: clips, pads, launches and knobs go first. It goes out in the next gap, normally within about 20 ms of the press.
- **Large sets open faster.** A 6 MB import opens in under half a second instead of nearly nine, and a set of 0.9 MB in half a second instead of nearly two.
- An empty Overview says only "No events or envelopes yet."

### Fixed

- A MIDI or key mapping on a path variable keeps the values it was set to when you change the variable's list, on a Control Surface and a Remap. Undo brings its Min and Max back. If none of those values is left, or the old list had only one, it covers the whole new list.
- Pasting a clip after undoing Make Unique no longer puts its hits on another Surface that happens to have an event at the same address.
- On a slider's, a colour's or a span's envelope, dragging a time selection from the clip's very start no longer leaves a second point there.
- The first drag of the Detail View's top edge follows the pointer. Before, it moved a little less than the pointer did.
- Hits keep their time when two scene follow actions with tempos come close together. Before, some landed off the beat.
- A clip turned off while it waits to launch blinks as a queued stop until the playing clip stops, as in Live.
- The first envelope drawn or captured into a playing clip starts at the edit on a track with a delay. Before, the track could hear it early by up to that delay.
- After a stall, the count of late sends dropped leaves out hits on a device that is off.
- After you choose from a right-click menu on the grid, or type a name, a Path or a delay there, the keys still work on the grid: ⌘R, a name, Return, then ⌘D makes a copy. A click anywhere else ends the name and keeps it.

## v4.12.1 (2026-12-30) — format 32

Small fixes to the grid, the XY pad and what the Light theme shows.

### What's new

- The field you are in has a thicker outline, as in Live.
- A meter lets go of addresses that nothing sends any more after an edit.

### Fixed

- A drag that starts on an XY pad's numbers moves both values.
- A double-click on a clip or a scene no longer lands elsewhere when the first click moves the grid.
- A clip keeps the icon on its launch button when you select its track.
- Close in Settings has room around it.

### Details

### Changed

- **A meter lets go of addresses nothing sends any more.** After you change a Path, a route, a Remap's Send As or Address, or delete a device, a clip or a track, an address left behind gives its room in Score, Address bands and the meter's popup back ten seconds later. One that is only silent keeps its place, as before.
- **The field you are in has a thicker outline**, twice its edge at rest, as in Live. In Light it was hard to tell from the others.

### Fixed

- A double-click on a clip or a scene opens it even when the first click scrolls the grid. Before, the second click could land on another slot, or on what the taller Clip View had moved under the pointer: the track's stop square, a control of its strip or the divider.
- A clip whose track you select by its title keeps the icon on its launch button. It went blank before, and so did the stop square of an empty slot.
- Close in Settings has room above and below it.
- A drag on an XY pad that starts on one of its two numbers moves both values, and Spring then sends the defaults. Before, it moved that number alone, so with the handle at 0, 0 a drag begun just beside it left Y where it was. Click a number to select it, as before.

## v4.12.0 (2026-12-30) — format 32

Two devices that work on what passes: Remap changes messages on their way out, and Delivery decides which of them go.

![qtable playing a small show: a meter on each strip, a clip's lanes, and below them a Control Surface, a Remap and a Delivery](https://raw.githubusercontent.com/zealtv/qtable/v4.12.0/docs/images/session-view.png)

### What's new

- **Remap** scales the numbers of any message and sends them to another address if you like, on a track, a group, an output or Main.
- **Delivery** holds back values that repeat, says a value more than once for a network that loses messages, and says every last value again with **Send All**.
- **The Control menu** shows every control with a picture. Choosing XY, Swatch, Picker or Span adds the values it lacks.
- **Score** shows Particles' points moving inside their own bounds.
- **Two example sets**, `processors.qtable` and `small-show.qtable`, and a guide, [docs/processors.md](https://github.com/zealtv/qtable/blob/v4.12.0/docs/processors.md).

### Fixed

- At 100 % zoom the meters are sharp at every height of the window.

### Before you upgrade

The file format is now 32. This version opens sets saved by v4.1.0 and later, but **v4.11.0 and earlier can't open a set saved here**. Keep a copy of a set you may want to open in them. What your sets send doesn't change. One thing looks different: a Monitor in a chain now shows each message as it reaches that place, before it is sent.

### Details

### Added

- **Delivery**, a new device under Processors in the Browser, for any chain: a track's, a group's, an output's or Main's. With **Changes Only** a value goes on only when it differs from the last one that did, for each address and each output. Hits pass as they are, unless **Hits** says Filter. **Pass Again** lets a repeat by once a second, or after the time you set. **Key Arguments** is for a source that sends many things to one address, as Particles does: with 1, each point counts by itself. **Resend** says a value three times in all, 40 ms apart unless you set **Sent** and **Gap**, for a network that loses messages, as Wi-Fi does with a broadcast. No hit is sent twice. **Send All** says the last value of every address once more, for a receiver that has restarted; a note or a key may press it. After you change a Path or a Send As it says each value at its new address, and nothing at the old one. Put a Delivery to the right of a Remap, and on the output when several things send to one address. [docs/processors.md](docs/processors.md) has the rest: what a mute, a Budget and a particle's End do to it, and what Resend can't mend.
- **Remap**, a new device under Processors in the Browser, for any chain. It scales the numbers of the messages you pick, whatever sent them: a clip, a Surface, Particles, or a whole group. Choose an address from those passing, and each of its numbers gets a row with an In and an Out range, a curve, and the type it leaves as. A pad that sends `/pad/xy` from 0 to 1 can leave as whole pixels, 0 to 1920 and 1080 to 0. A new row changes nothing until you set its range: where the source declares none, the row shows a likely range in grey, and numbers pass as they came until you type or drag one of its numbers, or a clip or a mapping moves one. Clips and mappings can move Out Start and Out End, between the two numbers you last typed, and Curve. The meters show such a number in the range it left in: a pad sent as pixels still moves in its whole square.
- **Send As**, on Remap, sends what you pick to another address: with Messages `/0` and Send As `/3`, `/0/tilt/gain` leaves as `/3/tilt/gain`. Write a name in braces, as in `/{t}`, and the device shows a variable `t`, a whole number or a list of names, that a clip steps and a knob or key moves. So one track can play `/0`, then `/1`, then `/strings`. A change of the variable sends nothing; the next message goes to the new address.
- **Address**, on each row of a Remap, sends that number to an address of its own. With `/x` and `/y` on its two rows, `/layer/pos 806 313` leaves as `/layer/pos/x 806` and `/layer/pos/y 313`. A number with no Address stays in the message, with whatever else it holds; a message with nothing left in it isn't sent. With Bundle on, the parts of one message leave in one datagram, so X and Y arrive together.
- **An example set**, `examples/processors.qtable`, that shows Remap and Delivery at work, one idea to a scene: a pad to pixels, one Surface that plays four addresses in turn, X and Y at addresses of their own, a range a clip opens, a group's two tracks at once, repeats held back, one moving point among nine, and Send All on a key.
- **A small show**, `examples/small-show.qtable`: lights, drums, bass, keys, voices, film, particles and cues, with a clip whose lanes play a path, a colour and a range. The README's picture is of it.

### Changed

- **A Monitor in a chain shows each message as it reaches that place**, just before it is sent, where it used to pick its share out of what had already left. So one before a Delivery and one after it show what the Delivery held back, on a track, a group, an output or Main. What you may notice: after you move a Monitor, or a device across it, it keeps what had reached it and goes on from its new place, where it used to redraw its past as if it had always stood there. And when a message can't be sent (no network, say), a Monitor in a chain shows it all the same. The Monitor in the left column still shows what left the machine.
- **The Control menu of a number lists every control a number can have**, each with a small picture, in three blocks: those that play one number, those that play several (XY, Swatch, Picker, Span), and Variable.
- **Choosing XY, Swatch, Picker or Span adds the values it lacks.** On a new parameter, with its one value, choose XY and `/param` sends two. The row says beforehand how many values it adds, the new ones light up in the `sends` line, and one undo takes them away with the control. It takes the numbers that follow first, and a text or a toggle after them moves along. Where nobody named them, the values are called `x` and `y`, `low` and `high`, or `red`, `green` and `blue`. A new colour starts white, unless you have already moved its first number, and a new span open from its value to Max. Where the parameter would send more than 16 values, the row is dimmed and says so.
- **Score shows points moving.** A point's X and Y stand in the bounds of their Particles device, in cyan, as a Surface's numbers stand in their ranges. They used to stand on the scale made for any number, where a room of 0 to 10 was a nearly flat row. Of the points a device sends at once, Score still shows the last.

### Fixed

- At 100 % zoom the meters, and everything else drawn by hand, are sharp at every height of the window. At some heights they fell between two pixels and blurred. On a screen that isn't Retina, the level bar of Peak and flow had two soft sides.

## v4.11.0 (2026-12-29) — format 31

See what each strip sends, not only how much: a new meter called Score.

### What's new

- **Score**, a new kind of meter. It shows the last two seconds of a strip and draws each address by what it carries: hits, sliders, pads, colours, switches and words. Choose it in Settings, Display. It takes the place of Raster and scope.
- **Address bands** shows the colour an address sent last, and its bands stand in a new order, the same as Score's.
- **+ Var** shows where it writes: the new variable flashes in the Target Path. **Remove from Path** takes it out again and keeps the variable.
- **Settings** has its tabs down the left, and the arrow keys choose one.

### Fixed

- Tab and Shift-Tab after Return go to the next field and the one before. Tab used to land in the Tempo.
- Settings keeps the keyboard while it is open. Tab, Return and Delete used to reach what was behind it.
- With Address bands or Score, a right-click on a meter no longer blanks every meter.
- In Light, the selected argument stands out from the others.
- There is room between a Surface's controls and the line or buttons under them.

### Details

### Added

- **Remove from Path.** With a variable selected, this button takes its braces out of the Target Path and keeps the variable, for when you want it in an argument alone. Clicking the variable's value in a message's address and pressing Delete does the same.

### Changed

- **Score replaces Raster and scope.** The third kind of meter still shows the last two seconds of what a strip sent, newest at the right, but now draws each address by what it carries. One line runs across the box at the same height on every strip. Hits tick on it, and the numbers a hit carried stand over it as orange dots. Above it each slider, dial or number has a ribbon as thick as its value: cyan in the range its Surface declares, grey where nothing declares one. A colour is a stripe of itself along the top, and a switch is a box along the floor for as long as it is on. A scale never moves, so one huge value no longer flattens the rest: outside its range it shows as a white stem with a pip for each digit. If you had chosen Raster and scope, you get Score. A span is a window between two edges, and a message of several numbers is a dot for each. An XY pad has two lines under the line, X thick and Y thin, and beside them the pad itself with its handle where it was left. A word puts a flag on the line and is written in the top row for eight seconds. An address that sends more than 64 messages a second is faint grain, and so are the addresses past the sixteen with a place of their own.
- **Address bands shows a colour that was sent.** The foot of an address that carries a colour is the colour it sent last, under a thin grey line. The bands now stand left to right in the order Score reads top to bottom: colours first, then floods, groups of numbers, spans, single numbers, hits, words, pads and switches, by address within each, and "other" last.
- The meter's right-click popup writes a colour sent as one argument as `#FF8800`, or `#FF880080` where it isn't opaque: beside Latest, where it had a question mark, and under LAST, which was empty.
- + Var shows where it writes: the new `{var}` flashes at the end of the Target Path, and the status bar says so.
- Settings has its tabs in a column at the left. The Up and Down arrows choose one, as a click does.

### Fixed

- With Address bands or Score, a right-click on a meter no longer blanks every strip's meter, and nor does closing the popup. The popup now lists what the strip has already sent, as the meter beside it shows. With Peak and flow it still lists what is sent after it opens.
- On a busy Main, Output or group, every row of Score goes back the whole two seconds. The rows of a track playing many controls at once used to start 15 to 25 % in from the left.
- Tab after Return goes on to the next field, as Tab alone does. It used to land in the Tempo, so the next number you typed changed the tempo. Shift-Tab after Return goes back to the field before, where it switched between Clip View and Device View.
- While Settings is open, Tab and Shift-Tab go round its own tabs, options, Remote switches and Close, and each shows when it is reached. Tab used to reach the Tempo behind the window. Return, Delete, the arrows and typed numbers no longer reach the clip or control behind Settings either; Space still plays. The list of a track's routes keeps its keys in the same way.
- In Light, the selected argument stands out from the others: its edge is twice as thick, and its value in the message has a pale blue ground. So do the selected cell on a Surface's face, the chosen part of a Particles message, and the line down from the chosen point in a lane of an XY pad or a span.
- There is room between a Surface's cells and what stands under them: the `sends` line, or + Event, + Param and + Var. The line and the buttons are a little lower; the cells keep their size. The line on Particles and Triggers matches.

## v4.10.0 (2026-12-29) — format 31

Play a position, a colour or a range with one control, and automate it with one lane.

### What's new

- **XY pad.** One pad plays two values. Draw a path on it, and the clip follows the path.
- **Colour.** Pick a colour on the Surface, keep up to eight in a palette, and fade between colours in a clip.
- **Span.** One slider for a low and a high, with a bar between them to drag.
- **Colours in messages.** Type `#FF8800` in a message to send a colour.
- **An example set**, `examples/xy-colour-span.qtable`, that shows them one at a time, with things to try.

### Fixed

- In a narrow window, Linked and Unlinked under a clip's envelope stay whole.
- Long names in the mapping list keep their end in view.
- On a Mac, ⌘Q asks about unsaved changes. It used to quit at once and lose them.
- The values on the line at a device's foot stay in place while they change.

### Before you upgrade

The file format is now 31. This version opens sets saved by v4.1.0 and later, but **v4.9.0 and earlier can't open a set saved here**. Keep a copy of a set you may want to open in them. What your sets send doesn't change. One thing to know as you type: `#FF8800` without quotes is now a colour, where it was text. Messages you have already saved go on sending text.

### Details

### Added

- **XY pad.** Click a value in a parameter's message in the Surface's editor, and choose XY under Control: this value and the next go on one pad, and leave in one message. Press anywhere on it and the handle comes to the pointer. Set Press to Drag to move the handle from where it is, and Release to Spring to send both defaults when you let go. While a clip plays it, the pad shows the clip's path.
- **A pad's path in a clip.** The Envelopes tab shows the pad beside the lane, with the path drawn on it, and a row each for X and Y. Drag a point on the pad, or double-click the path to add one. Set a point's Path to Smooth and the path curves through it. In Draw Mode, draw on the pad beside the lane, and the path curves through what you drew: a time selection says how long it takes, and without one it takes the time your hand took. Drag one end of a path close to the other and it takes the same place, so that a smooth path closes; hold ⌘ to keep them apart. Insert Shape has Circle, Line and Figure of Eight for the whole path, and its other shapes for X or Y alone. What you draw or insert over a time selection has one box around it, to size it as a whole.
- **Smooth points follow their neighbours.** A smooth path takes its direction from the points beside each point. So adding or pasting points can move the path a little outside the range you wrote.
- **Colour.** Swatch and Picker under Control play three neighbouring numbers as one colour, or four with alpha. Picker stands open on the Surface, and Swatch is a bar that opens one. Model says whether the numbers are red, green and blue or hue, saturation and brightness, and each number's range sets its scale, such as 0 to 1 or 0 to 255. Click an empty chip of the palette to keep the colour you have, and any other chip to go to its colour.
- **Colour fades in a clip.** A colour's lane has a strip that shows the colours it sends, a row each for hue, saturation and brightness, and the picker beside them. A point's Fade says how its colour goes to the next: Direct, an even blend; RGB; or Wheel short and Wheel long, round the colour wheel. Drawing in one of the rows makes the fades it touches Wheel fades, and the status bar says how many.
- **Span.** Span under Control plays a low and a high on one range. Drag an end to move it, or the bar to slide both. Low never goes above high, whether you, a clip, a controller or a message sets it. In a clip, its lane is two lines with a band between them, and the band drags too.
- **One lane or a lane each.** The control's Lane setting says how clips automate it: one lane whose points hold every value, or a lane for each value, as before. Changing it converts the lanes your clips already have, and one undo takes that back. Your present sliders and their lanes stay as they are until you choose one of these controls.
- **Map a part of a control.** In MIDI and Key Map Mode, map X and Y of a pad; the hue, saturation or brightness of a colour, or one of its chips; and the low, the high or the slide of a span.
- **A colour as one value.** Set a value's Type to Colour to send it as OSC's own colour type, `r`, with alpha. Or give a String on a parameter the Swatch or Picker control, and it goes as text: `#RRGGBB`, or `#RRGGBBAA`. A hit's colour value has a swatch to click in the clip editor, and a Particles constant can be a Colour. The Monitor shows a colour as `#FF8800`, and text that reads like one in quotes.
- **Read and write colours in messages.** `{surface.glow}` sends the colour that a one-value colour named `glow` holds, and `surface.glow = #FF8800` sets it.
- **Pads and swatches from an import.** When an OSCQuery receiver marks neighbouring values as a position or a colour, they come in on an XY pad or a Swatch. docs/oscquery.md lists the marks.
- **An example set**, `examples/xy-colour-span.qtable`: nine scenes, sent to port 9000 on your own computer. Seven show one idea each, on a track of its own: a pad, a path, an empty path to draw on, a colour with alpha, the four fades, a span, and colours sent as one value. One plays a path, a circle, a colour and a span together, and the last has an empty Control Surface and clip for a control of your own.

### Changed

- **An unquoted `#FF8800` or `#FF8800CC` in a message is a colour.** It was text. This goes for the Message field, an empty slot, Triggers rows and pasted lines. To send the text, put it in quotes: `"#FF8800"`. Quotes keep the text as you spelled it. Messages saved by earlier versions go on sending text, and now show it in quotes. `#F80`, `#cue` and other words with a `#` are text as before.
- **Import takes OSCQuery's colour type.** A method typed `r` comes in as a Colour. It was left out before, or came in as four numbers where the receiver also offered that form.
- **An open list is as wide as its longest word**, so no choice in it is cut off.

### Fixed

- In a narrow window, the Device and Control choosers under a clip's envelope get narrower, so that Linked or Unlinked beside them stays whole. It was cut off at the edge.
- In the mapping list, a name too long for its column loses its middle and not its end, so that two values of one parameter can be told apart.
- The Monitor's Source column and a meter's list of messages no longer call every parameter of two values an XY. They name the one control that holds them all, such as XY or Span, and otherwise give the parameter's name alone.
- On the line at a device's foot that reads what it sends, each value has a box as wide as its longest value needs, and its digits stand in columns, so nothing on the line moves while a clip plays it. Where the line is short of room, numbers show three decimals, or two.
- On a Mac, ⌘Q, Quit in the app menu and Quit on the Dock icon ask to save unsaved changes, as the window's red button does. They used to quit at once, and the changes were lost. Logging out or shutting down with unsaved changes asks too: macOS stops the log out, and you log out again once you have answered.

## v4.9.0 (2026-12-27) — format 30

Choose how large qtable draws and whether it's dark or light, and pick names from a list as you type a message.

### What's new

- **Zoom.** Draw everything at 75, 100, 125 or 150 %, in Settings, Display.
- **A light theme.** Choose Dark or Light, in Settings, Display.
- **A list of names while you type.** In a message, a list offers the functions and what the track's Surface holds, with their values now.
- **Tab from name to name.** While you rename a clip, Tab goes on to the next clip in the scene.
- **Live's 70 colours in the clip's settings**, as in the right-click menus.

### Fixed

- A Group's stripes no longer lie over its launch button in the narrowest column.
- Fast typing keeps every letter: Return pressed together with the last key could lose it, or the whole line.
- In the Map Modes, the blue over the scenes stays inside the grid, and so do clicks on it.
- A stray brace in a message is refused with words that say what braces are for.

### Before you upgrade

The file format is still 30, so v4.8.0 opens sets saved here. Your settings are another matter: while the zoom isn't 100 % or the theme is Light, v4.8.0 and earlier can't read them. They start with default settings and MIDI Remote off. Set both back here first if you go back.

### Details

### Added

- **Zoom.** Settings (⌘,) has a Zoom choice in its Display tab: 75, 100, 125 or 150 %. It changes at once and scales everything in the window, and lines stay sharp at every step. The window keeps its size, so a larger zoom shows less at once, and the smallest size the window can have grows with it. The choice is kept on your computer, not in the set. At 75 % on a screen that isn't Retina, small text is hard to read, and the caret in a text field can vanish in places.
- **A light theme.** The Display tab also has Theme: Dark, as before, or Light, in the colours of Live's light theme. It recolours the whole window at once. Clips and tracks keep their own colours. The choice is kept on your computer, not in the set.
- **A zoom other than 100 %, or Light, makes a settings file that v4.8.0 and earlier can't read.** They say so in the status bar, start with default settings and MIDI Remote off, and leave the file as it is. Set the zoom to 100 % and the theme to Dark here, and they read it again.
- **A list of names while you type a message.** It opens after `{`, after a name's `.` and as you type a name, and offers the functions, the track's Surface values and variables, and the reads of hits and time. Each row shows its type and its value now, and Info View explains the lit one. Up and Down move, Return or Tab types the lit row, and Escape closes the list. It works in the Message field, in an empty slot typed into after `/`, in Triggers rows and in setters. See "The list of names" in docs/expressions.md.
- **Tab while renaming a clip** keeps the name and opens the next clip in the scene to rename, and Shift-Tab the one before. The selection goes along, empty slots are passed over, and the last clip leads back to the first.

### Changed

- **The clip's settings offer Live's 70 colours**, where they had five. The clip's own colour is ringed. A clip in one of the old five keeps it until you choose another.
- **Every event pad has its burst in the same place**, at the top right beside the name, and at the same size. A name too long for its pad ends in "…" before the burst, where it was cut off mid-letter. On a Triggers row the burst stands on the first line.
- **A value qtable refuses has a red frame twice as thick**, so that more than its colour sets it apart.

### Fixed

- A Group's stripes keep clear of its launch button in the narrowest column, where they lay half over it. A slim bar of the same colour stands in for them there, at the right.
- Keys typed very fast do what they do typed slowly. When Return came together with the last key, a name, a message or a Triggers row could lose its last letter or be left as it was.
- A stray brace in a message, as in `/a}b 1`, is refused with "a '}' closes no expression; braces in a message hold an expression: {pick(0..48)}". It pointed to the Target Path, which was no help there.
- Info View said that a Group's colour choice cycles through colours. It offers the same 70 as a track's, and now it says to choose one.
- In MIDI and Key Map Mode, the blue over scenes and clip slots stays inside the grid. With more scenes than fit, it lay over the track titles, the stop row and the mixer too, and a click on the mixer could choose a hidden scene. Track titles and launch buttons no longer wear it twice, so their names are easier to read.
- The programs in the download no longer hold the path of the home folder they were built in. It stood in the text of their crash messages.

## v4.8.0 (2026-12-24) — format 30

New faces for Control Surface, Particles and Triggers: bigger controls to play, and the message each one sends in plain sight.

### What's new

- **Control Surface is laid out to play.** Events are pads you hit anywhere, controls sit in a tight two-row grid, and most Surfaces take less room.
- **See what you send.** A line under each device's controls reads the message, value by value, for whatever you point at or last touched.
- **One panel to build a message.** Expand a Control Surface or Particles, click a part of the message, and change where it comes from.
- **Particles has a new face.** Drag the centre and spread on a larger picture, and pick a motion from tabs with dials of their own.
- **Triggers rows are pads.** Click anywhere on a row to fire it, and watch the scrollbar's ticks light for rows out of view.
- **The left column comes back as you left it**, open or shut, on the Browser or the Monitor.

### Fixed

- Delete and Rename in a device's right-click menu now act on that device. They could remove a selected entry or row, or rename another selected device.
- Text typed in a Control Surface is kept when you click elsewhere on the device.
- An open dropdown closes when you undo, redo or open another set.

### Before you upgrade

The file format is still 30, so v4.7.0 opens sets saved here. Your Control Surfaces are laid out anew when you open them; what they send is unchanged.

### Details

### Added

- **A Control Surface shows the message it sends.** While it is collapsed, a line under its controls reads what the control under the pointer sends, or else the one you last touched: its name, `sends`, the address, then a box for each value. Where a variable fills a value, the box names it. The line only reads; it never sends.
- **See every message of a Control Surface at once.** Expand it with nothing selected, and a list shows each event and parameter with its message as it stands now. Click a line to edit it.
- **Set Centre and Spread on the Particles picture.** Drag the cross to move the centre, or the square on the ring to change the spread; in Orbit they set its own centre and radius. Shift drags finely, a double click resets, and one undo takes back a whole drag.
- **Particles shows the message it sends**, on a line under its controls, with the most that goes out in a second. Point at a point in the picture, and the line reads that point's message with its values now. While nothing goes out, the line says why.
- **Rename and Delete in the right-click menu** of every event and parameter on a Control Surface, expanded or not. Delete also removes the entry's lanes, hits and envelopes from your clips, and removes the entry from every Surface that shares the definition. One undo brings it all back.
- **A Triggers device shows what each row sends.** While it is collapsed, a line under the rows reads the row under the pointer, or else the one you last clicked: its number, `sends`, the address, then a box for each value. A value read from the Control Surface shows its name and where it stands now. A value drawn at the send stays in braces.
- **Rename and Delete in the right-click menu** of every Triggers row, expanded or not.
- **See every Triggers row that fires, however long the list.** The scrollbar has a tick for each row. A tick lights white when its row fires, by hand, a note, a key or a clip, and fades within a second. Drag or click the scrollbar to scroll; it fires nothing.
- **A Triggers row that fired and had nothing to send is marked** with a red outline, and its tick turns red, until it next sends or you retype it. The status bar says why, as before.
- **The left column comes back as you left it**: open or shut, on the Browser or the Monitor, each at its width. qtable keeps this on your computer, not in the set.

### Changed

- **A Control Surface's face is a grid of two rows with no gaps**, so most Surfaces take less room. A control that stands alone may take
  both rows: a large dial or slider, a tall pad, a dropdown as an open list. Addresses with one event or parameter each share a heading,
  such as **TRACK · VIEW SET**. Your own Surfaces are laid out anew when you open them; what they send is unchanged.
- **Step a variable with − and +.** Each press takes its value before or after this one.
- **Events on a Control Surface are pads.** The event's name stands on the pad, and the whole pad sends it, where only a small icon did. Its values stand above. The pad flashes white as the event goes. Return sends the pad you last clicked again.
- **Triggers rows are pads.** While the device is collapsed, click anywhere on a row to fire it, where only its number did. It flashes white however it was fired, by a clip's hit too. Up to six rows grow to fill the device, and with four or fewer a named row shows its message as well. Expanded, the number is the pad and the text is for typing.
- **Type a new Triggers row at the foot of the device**, beside its Path, which has moved there from the title strip. The field stays in view however long the list, and an empty device opens with the keyboard in it. To lay a range of notes over the rows in MIDI Map Mode, click the heading above them, where the strip was.
- **Toggles show what they send.** A parameter's Toggle is a key with its name, a lamp, Off or On, and the value that goes out. An event's Toggle is a pair of values, one of them raised: it sends nothing until you hit the pad.
- **Marks name their variables**: `{track}` or `{track scene}` on an entry, in place of `{ }`. The names light up for the entry or variable you select, point at or touched last.
- **Each entry's name stands once, with no title strip.** With the Surface expanded, click a name to select the entry, double-click it to rename, or drag it to reorder. A name on a pad or a key is part of it while the Surface is collapsed, so clicking it plays.
- **The Control Surface's editor is one panel.** With an entry selected, it shows the message, and under each part where that part comes from: the Output, the Target Path, the entry's own path, a variable or a control. Click a part to change it. The Target Path and Send at Play stand at its left, and **+ Event**, **+ Param** and **+ Var** under the controls.
- **A new event or parameter opens with its path ready to type.** Opening the editor also scrolls the device into view.
- **Particles has a new face.** The picture is larger and stands first. Beside it, **Space** says where points start and what the ring means, **Points** has Count with − and + keys, Size and **Clear points**, and **Motion** has the four modes as tabs over dials of their own. Clear points stays down and says how to bring the points back. In Orbit, Space shows Orbit's own radius and centre, and hides Spread and Centre, which have no effect there. Your sets, envelopes and mappings are unchanged.
- **Particles' editor shows all three messages as they are sent**, and stands left of the face, which keeps its place beside it. Each of Update, Start and End has a line with an On key, its address and a box for each argument. Click an address or a box and its settings show below. The arrow keys go along a message and between them, Return types, and Delete removes the chosen argument; on an address or a name it does nothing. All 16 arguments of a long message fit on its line. The bounds, units, seed and id offset are at the left, and the panel says how many messages a second your settings make.
- **The ring in the Particles picture says what it does.** It is solid in Drift and Orbit, where the points stay with it. It is dashed, with the word **start**, in Bounce and Flock, where it only says where new points appear. The Late, Skipped, Overruns and Lost counts moved to the line at the foot.
- **The Monitor and the meter popup call an event's source its pad**: "Pad hit", where they said "Bang hit".
- **Dropdowns work from the keyboard once open.** Up and Down step through the options, Return chooses and Escape closes without changing anything. Nothing behind the list hears a key: Space doesn't play, and a mapped key doesn't fire. A click elsewhere only closes the list.
- **Tab to a number box, and it takes one number after another**, as a clicked one does: type, press Return, type again. The arrow keys step it, and Space plays. Tab from a number typed over a Particles slider goes on to the next box instead of starting again at the tempo.

### Fixed

- Info View said that an event's controls on a Control Surface set the defaults for new hits. They set what the event's pad sends, and now it says so.
- Text typed in an argument on a Control Surface's face is kept when you click the empty part of the grid. It stayed open, unset.
- A name, path or number typed in a Control Surface's editor is kept when you press a slider, dial, number box or dropdown on its face without pressing Return first. It was lost.
- A double click on a row of a right-click menu, or on an option of an open dropdown, no longer plays the Control Surface pad or key that stood under it.
- **Delete** in the menu of a device's title bar removes the device. With an entry or a path variable of an open Control Surface selected, or a row of an open Triggers, it removed that. The Delete key still does.
- **Rename** in that menu renames the device you right-clicked. With several devices selected it renamed the first of them.
- An open dropdown closes when you undo, redo or open another set. In the clip editor it could stay open and then change the clip that the undo put back.
- No small dark rectangle appears above the status bar when the pointer is over it, as when you drag a number box down there. It was an empty tooltip.

## v4.7.0 (2026-12-23) — format 30

Save your devices as presets, control Ableton Live with the ones that ship, and watch what qtable sends beside the grid.

### What's new

- **Presets.** Save a Control Surface, Particles or Triggers device, and load it from the Browser onto any track. Loading one sends nothing.
- **Presets for Ableton Live.** Song, Track and Clip control Live through AbletonOSC, with one number to choose the track.
- **Variables.** Messages on a Control Surface can share one number. A small `{ }` marks each entry that uses one.
- **A Monitor beside the grid.** It shows what the selected track, group, output or device sends.
- **Quicker typing and dragging.** Type at any slider or dial, enter one number after another, and drag clips past the edge of the grid.
- **Send at Play.** Switch it off and a Control Surface's values stay put when you press Play.
- **Import one node, drive its siblings.** Right-click a receiver's node in the Browser to import it with a variable in its address.

### Fixed

- A control that a message has just changed no longer sends its old value afterwards.

### Before you upgrade

Saving writes format 30, which v4.6.0 and older can't open. This release opens format 24 to 29 sets and saves them as format 30. New sets are named `.qtable`; your `.ron` sets still open and keep their names. Shift- and cmd-click no longer choose several of a receiver's nodes to drop at once.

### Details

### Added

- **A Monitor beside the grid.** The Browser's column has two tabs, **Browser** and **Monitor**. Monitor shows what the selected track, group, output or device sends, as a table or a log, and everything when a scene or Main is selected. **Hold** keeps it on one thing, and dragging the column wider adds columns: output, count, rate, source and age. Click a row to go to what sent it; right-click it to see or copy the whole message. It is a view, not a device, so nothing about it is saved with the set.
- **Import a receiver's node relative to itself, with a variable.** Right-click a row under Receivers in the Browser. **Import Relative** makes a Control Surface on the selected track whose Target Path is that node's address: change it, and the Surface drives another node like it. **Import Relative with Variable** does the same for every node like it at once, `/seat/{seat}` say, with a control that starts on the one you clicked; the status bar and Info View name the siblings left out for being shaped differently. An item that can't apply is greyed out, and Info View says why. Both open with the Surface's editor showing. A drag, a double-click and Return import as before, as the menu's **Import** does. On the command line, `qtable import … --pick /seat/3 --relative --variable seat` makes the same Surface. `--relative` is the new word for `--template`, which still works. See [docs/cli.md](docs/cli.md#importing-a-receiver).
- **Device preset files.** A `.qpreset` file is a small set holding one Control Surface, Particles or Triggers device, which an editor or qtable can open. Loading one adds a copy of the device to a track and routes the track to the Output it names: yours with that name, else the one with that host and port, else a new one. Where the track already sends to Main and Main has that host and port, Main does the job. It doesn't send the preset's values: each goes out when its control next moves, or at Play, and undo and redo send none either. Presets live in `Documents/qtable/User Library/Presets`, one folder per device; `QTABLE_LIBRARY_PATH` moves the library. See [docs/presets.md](docs/presets.md), and "Preset files" in [docs/file-format.md](docs/file-format.md).
- **Save Preset.** Right-click the title bar of a Control Surface, Particles or Triggers and choose **Save Preset**. It saves the device as it stands, with its values and the Output it sends to, under the device's name; rename the device first (⌘R) to choose another. A name already taken gets a number, so a save never replaces a preset. The Browser opens on the new one.
- **Presets for Ableton Live, through AbletonOSC.** Three Control Surfaces ship with qtable, in an AbletonOSC folder under Control Surface: Song (transport, scenes, tempo), Track (volume, pan, send, mute, solo, arm) and Clip (launch and stop). One number picks the track for every entry, and in Clip a second picks the scene. Loading one or pressing Play sends nothing: a value goes to Live when you move its control. They need [AbletonOSC](https://github.com/ideoforms/AbletonOSC) in Live 11 or later. See [docs/presets.md](docs/presets.md#abletonosc).
- **Send at Play.** A switch at the foot of a Control Surface's editor, beside Delete, and on as before. Off, pressing Play sends none of the Surface's values, and nor does turning its track or Output on, or giving it a new address: a value goes only when its control moves, so a receiver such as Live keeps its own settings. Envelopes, mappings and messages move controls as ever, Every Frame still streams, and Refresh repeats only what the Surface has sent, to where it sent it.
- **Presets in the Browser.** Control Surface, Particles and Triggers each open, with ▶ or the Right arrow, onto the folders and presets in your library. Drag a preset onto a track or into a chain, double-click it, or press Return; the status bar says what it loaded and where it sends. The Info View says what a preset holds and where its file is. A file qtable can't read, or one in the wrong device's folder, reads dim, says why, and loads nothing. Sort the files in the Finder: **Show in Finder** on a row's right-click menu, or the folder button in the Browser's header, takes you there, and the Browser lists them again when you come back. Open also takes a `.qpreset`, as the small set it is, and Save writes it back to the same file.
- **One box for a number that many messages share.** Choose **Variable** in an argument's Control menu and the argument sends a variable's value. Its own box leaves the face, and one box for the variable stands at the left, under VARIABLES. Do the same on another entry's argument of that name and it finds the same variable; the menu beside Control lists the Surface's others that fit, and **New Variable**. A hit follows the variable, or holds a value of its own, typed in the clip editor's **Variables** group. Changing the variable sends nothing by itself: the next thing you move goes out with it. The argument keeps its own control, value and hits' values, and has them again when you choose another Control. See [Variables](README.md#variables).
- **A mark on what a variable fills.** A small `{ }` at the right of an event's or parameter's title says that one of its arguments takes a variable. Select the variable, or click its box on a collapsed Surface, and the marks of the entries that use it light up. Point at the title and the Info View names the argument, the variable and its value now. A variable in the Target Path adds no mark, since it reaches every entry under that path.

### Changed

- **"Path variable" is now "variable".** It is no longer only for paths, so the face's PATH heading reads VARIABLES, the hit row's Path group reads **Variables**, and the menus, messages and undo names follow. Your sets are unchanged.
- **Messages write a variable `{var.box}`.** It was `{path.box}`, which reads the same and stays as you typed it: your sets open, send and draw as before. Copy Reference and the hints write `var.`, and renaming the variable follows both.
- **Type a value at any slider or dial.** Click it, then type: a field opens over its number with what you type, and Return or a click elsewhere sets the value. The dial or slider stays in view, at its value, until then. Particles sliders take typing now, as a Surface's do. A number past the range goes to the nearest end instead of being refused, Escape cancels, and the control stays selected, ready for another number or the arrow keys.
- **Number boxes take one number after another.** Click a box once, then type a number and press Return, as often as you like: each is its own undo step. After Return or Escape the box stays selected, the arrow keys step it, and Space plays. A click elsewhere lets go of it. Before, each number needed a click.
- **A number past a box's range goes to the nearest end** instead of being refused, as at a slider: on a Control Surface, in Particles, and for track delays, output settings, percentages, envelope points, variables and mapping ranges. A clip hit's number now stays within its argument's Min and Max, where it has them. A few boxes still refuse, such as a port, or a tempo of 0.
- **A dragged clip scrolls the grid.** Hold a clip, or several, at an edge of the slots and the tracks and scenes scroll under it, as they do for a dragged track or scene. Past the left or right side they scroll on, to the last track. Option still copies. Switching to another app lets the clip go where it was.
- **A setter's control speaks first.** When `surface.cue += 1` moves a control, the control's own message now goes before all the messages of that hit, on every output that sends on time or late. In v4.6.0 a late output sometimes sent it after them, and so could any output while another was part-way through sending its controls. The values sent again at Play go before the first hit in the same way. An output set to send early is unchanged: its control's message goes on the beat. See [Setters](docs/expressions.md#setters).
- **A set saves as `.qtable`.** A new set's name ends in `.qtable`, and the example sets are renamed to match. What the file holds is unchanged. Your `.ron` sets open as before, and Save keeps each one's own name; Save As offers a `.qtable` name.

### Removed

- **Dropping several of a receiver's nodes at once.** Shift- and cmd-click under Receivers now choose one row, as a plain click does. To drive many nodes of one shape from one track, right-click one and choose **Import Relative with Variable**. For a track per node, each with values of its own, use `qtable import --relative` with a `--track <track>=<path>` for each. Sets made with such a drop open and play as before.

### Fixed

- A control that a setter has just moved no longer sends its old value again. It could when a hand moved another control on the same output just before the beat, and the receiver was left with the old value.

## v4.6.0 (2026-12-22) — format 29

Messages that do more: they can change the controls they read, hold several lines, and work with maths, time and chance.

### What's new

- **Setters.** `surface.cue += 1` on a line of its own changes a control on the track, and `/cue/go {surface.cue}` under it sends the new number. Setters work in clips and in Triggers rows.
- **Several lines per hit.** One hit or row sends up to 16 messages, top to bottom, with comments beside them.
- **Maths, time and chance.** `/level {0.5 + 0.5 * sin(clip.phase)}`, `/{hit.n % 8}/on` and `/delay/time {ms(0.75)}` work as you'd read them, linked draws pick matching values, and every hit has a Chance, as notes have in Live 12.
- **Control Surfaces.** The Target device has a new name. Messages can read its values and path variables inside larger expressions, and can say which Surface they mean.
- **Devices in any order.** Any device goes in any gap of a chain, and a Monitor shows what comes before it.
- **A new example set.** [examples/surfaces.ron](https://github.com/zealtv/qtable/blob/v4.6.0/examples/surfaces.ron) shows these in seven scenes.

### Fixed

- A parameter keeps its value when qtable falls behind just as the tempo changes.
- A device's title stays on one line.

### Before you upgrade

Saving writes format 29, which v4.5.0 and older can't open. This release opens format 24 to 28 sets and saves them as format 29. Hits on the same beat now send from the top lane down, so lanes that hit together may send in a different order than before.

### Details

### Added

- **Several lines in a message lane or a Triggers row.** One hit can send up to 16 messages, top to bottom: `/cue/go {step(1..8)}` with `/lights/preset {step(1..8)}` under it sends both, with the same number in each. Shift-Return adds a line, several pasted lines stay lines, and Return commits them all. A line that starts with `--` is a comment and sends nothing. See [Several lines](docs/expressions.md#several-lines).
- **Arithmetic and functions of numbers in messages.** `/note {60 + pick(0, 3, 7, 10)}` sends a chord tone, and `/{pick(0..3) + 1}/go` goes to boxes 1 to 4. There are `+ - * / %` and brackets; `min`, `max`, `clamp`, `scale`, `round`, `floor`, `ceil`, `int`, `float` and `abs`; and `sin`, `cos`, `tan`, `sqrt`, `pow`, `exp`, `log`, `pi`, `mix` and `sign`, where `sin` counts whole cycles, not radians. See [Arithmetic](docs/expressions.md#arithmetic), [Functions of numbers](docs/expressions.md#functions-of-numbers) and [Maths](docs/expressions.md#maths).
- **A message can read where it falls in time.** `/level {0.5 + 0.5 * sin(clip.phase)}` follows one sine wave over each pass of the clip. `clip.phase` is how far through the loop the hit sits, `clip.beat` the beats since the launch, `set.beat` the set's own beat and `set.tempo` the tempo there. Typed without braces, such a word sends as text, and the status bar says so. See [Time reads](docs/expressions.md#clipphase-clipbeat-setbeat-settempo).
- **Lengths in beats, sent as clock time.** `/delay/time {ms(0.75)}` sends a dotted eighth in milliseconds at the tempo of the hit. `sec` gives seconds, and `beats` turns milliseconds back into beats. See [ms, sec and beats](docs/expressions.md#msbeats-secbeats-beatsms).
- **`hit.n` counts a lane's hits.** `/{hit.n % 8}/on` goes round boxes 0 to 7, one per hit, starting from 0 at each launch. See [hit.n](docs/expressions.md#hitn).
- **`chance(percent)` sends `true` some of the time.** `/strobe {chance(25)}` sends `true` on about one hit in four and `false` on the rest. `truechance` draws differently every session. See [chance](docs/expressions.md#chancepercent).
- **Draw names link or separate random draws.** `/{pick(0..3; a)}/colour {pick(red, green, blue, white; a)}` always sends red to box 0 and white to box 3, since both picks are named `a`. The same call with two names draws twice. See [When and how a value is worked out](docs/expressions.md#when-and-how-a-value-is-worked-out).
- **A hit's chance.** Each hit has a Chance, as each note has in Live 12: a whole percentage in the strip under the clip's lanes, after the hit's values, for a Control Surface event's hit, a message lane's and a Triggers row's alike. At 100 %, a new hit's chance, it sends every time; lower, it sends that often, drawn again on each pass and each launch. The draw is the set's, as `pick`'s is, so every output gets the same hits and the same launches after loading draw the same ones. A hit that doesn't fire sends none of its lines, and still takes its turn in its lane's `step` or `shuffle`. A Triggers row fired by hand, a note or a key always fires. Stored as `chance` on the hit from format 29, and left out at 100.
- **A Triggers row can read its track's Control Surface.** `/fade {surface.opacity} 2000` in a row sends what the Surface on the row's own track holds: at the hit's beat for a hit in a clip, at the moment of the press for a click, a note or a key. A row that names nothing on its track sends nothing and says so.
- **Surface values inside larger expressions.** A message can work with what its track's Control Surface holds, not only send it: `/filter {surface.cutoff * 0.5}`, `/level {pick(0, surface.opacity)}`, `/level {rand(0, surface.depth)}`, and in an address, `/{clamp(round(surface.box), 0, 48)}/on`. The whole expression is worked out at the hit's own beat, so a hand's move or an envelope is heard as it is for a value sent alone, and a draw inside it falls as the same call does elsewhere on the beat. An address asks for a spelling that can't go below 0 or give a Float, and offers one. A message whose parameter changes to a type it can't work with is flagged and sends nothing, as one whose parameter has gone does.
- **Path variables in messages.** `/{path.box}/debug/id` sends to the box the track's Control Surface points at, and `/box {path.box}` sends its value, read at the hit's own beat, so a hand's move or an envelope on the PATH cell steers message lanes and Triggers rows as it steers the Surface's own hits. It goes by the name the cell shows: renaming the variable renames it in the track's messages in the same undo step. Copy Reference on the PATH cell writes the text.
- **A message can name the Control Surface it reads.** Where two Surfaces on a track have the same parameter, `/mix {surface("Layer A").opacity} {surface("Layer B").opacity}` reads one from each, by the name on the device's title bar. Copy Reference writes that form where it was greyed out before, and a message refused for having two to choose from is told both spellings. Renaming the Surface renames it in its track's messages in the same undo step, and the status bar says how many.
- **Setters: a message lane or a Triggers row can write to its track's Control Surface.** `surface.gain += 0.1` on a line of its own nudges the control at each hit, `surface.blend = screen` chooses an option, `surface.strobe = not(surface.strobe)` flips a Toggle and `path.box = 12` points the Surface at another box. Lines run top to bottom, and the lanes of a beat from the top, so `/cue/go {surface.cue}` under `surface.cue += 1` sends the new number and one above it the old, the same to every output however late or early it sends. Each hit writes once, whatever the outputs, on a muted track too, and a late one is never lost. The control moves as it does under a hand: its parameter sends, and an envelope on it lets go until Re-Enable Automation. A write is no undo step and isn't saved with the set. An option that isn't there is refused as it is typed, with the ones that are. Info View says what a setter does and what its control holds now, and typing one over the clip's own envelope says so in the status bar. See [docs/expressions.md](docs/expressions.md#setters).
- **`not(x)`** turns `true` into `false` and back.
- **An example set of the above.** [examples/surfaces.ron](https://github.com/zealtv/qtable/blob/v4.6.0/examples/surfaces.ron) reads and writes Control Surfaces from clips and rows in seven scenes, one thing in each. The README says what each shows.
- **`rand` between two equal Floats** worked out at the send gives that number, so `{rand(0, surface.depth)}` with `depth` at 0.0 sends 0.0. `rand(1.0, 1.0)` typed outright is still refused.

### Changed

- **The Target device is now the Control Surface**, "Surface" for short: a set of controls for a receiver's events and parameters that a hand, a mapping or a clip drives, pointed at its Target Path. The Browser lists it as Control Surface and a new one takes that name; the status bar, Info View, refusals and undo say Surface ("used by 3 Surfaces"). A set from v4.5.0 or older opens with its Targets as Control Surfaces, and one still called "Target", the old default, is renamed; a name you typed stays. A message reads a Surface's value as `{surface.opacity}`, which Copy Reference now writes; `{target.opacity}` still reads the same and stays as you typed it. "Target Path" and "definition" keep their names, and the file stores the device as `Surface`.
- **Devices in any order.** Any device goes in any gap of a chain, dragged from the Browser or along the chain, and lands where the insertion bar shows: no drop inside a chain is refused or moved. A chain reads left to right, and a device sees what sits to its left: a Monitor on a track shows the clip's own messages and what the devices to its left send, so one placed straight after Particles shows Particles alone and one at the end shows the whole track, as before. Its Info View says what it shows and names the devices after it. A device added without a gap (a double-click in the Browser, a drop on a track's header, an import) lands after the last device that sends if it sends itself (first, if none does yet), else at the end. Sets from v4.5.0 and older open with their chains as saved and show the same.
- **The Browser lists devices by what they do**: **Sources** (Control Surface, Triggers, Particles) add messages, **Processors** (the Monitor) work on what passes. A source on a group, an output or Main is refused by its name ("Particles needs a track with clips"), and an empty chain there reads "Drop a device here from the Browser", since a Monitor goes on any chain.
- **Hits on one beat send top lane first.** A clip's hits that fall on the same beat go in the order the clip editor draws their lanes: the events of the track's devices in chain order, then the message lanes from the top. Before, they went in the order the hits had been added, which nothing on screen showed. So a set whose lanes hit together may send the same messages in a different order within that beat; their times and values don't change, `pick`, `shuffle`, `step`, `hit.n` and Chance draw as before, and hits stacked in one lane keep the order they were added in. To choose the order, drag the message lanes by their headers or the devices along the chain, while the clip plays if you like.
- **Numbers with an operator in a `pick`, `shuffle` or `step` are now arithmetic.** `pick(1/4, 1/8)` picks 0.25 or 0.125, where v4.5.0 sent the text `1/4` or `1/8`. A set from v4.5.0 or older opens with such text quoted for it, `pick("1/4", "1/8")`, so it sends what it did; those picks draw a new sequence once. Names such as `hit.wav`, and names that hold a `;`, are quoted for the same reason. See [In the set file](docs/expressions.md#in-the-set-file).
- **A brace group in the Triggers new-row field makes rows only when it holds a list**: a `..` or a comma, as in `/{0..48}/debug/id`. `/{pick(0..3) + 1}/go` stays one row with its expression, and a single value in braces, `/{intro}`, is refused: type it without them. See [docs/triggers.md](docs/triggers.md).
- **Format 29.** Saving writes format 29, which v4.5.0 and older can't open: they report the set as from a newer qtable. This build still opens format 24 to 28 sets, as written by v4.1.0 to v4.5.0, and saves them as format 29. The example sets carry format 29 and send the same messages as before.

### Fixed

- **A parameter keeps its value when qtable falls behind just as the tempo changes, by a scene or by hand.** If clips had ended in that moment, a control moved by hand could go back to following its envelope, and a value held after its clip had stopped could fall back to the stored one. v4.5.0 did this too.
- **A device's title stays on one line.** A name too long for a folded device wrapped onto the line below; it now ends in `…` where the room runs out. The name itself is kept whole.

## v4.5.0 (2026-12-21) — format 28

A Triggers release: a new device for lists of messages fired by clips, notes and keys, and messages that can send a Target's own values.

### What's new

- **Triggers device.** A list of whole OSC messages, one per row, that clips hit and a click, a note or a key fires. A brace group fills a row per value (`/{0..48}/debug/id` makes 49), and one note learned on the list's strip lays a range of pads across it.
- **Triggers in a clip.** One grouped lane of labelled hits that opens into a lane per row; rows take expressions.
- **Target values in messages.** `/event 0.0 {target.opacity} 3000` sends what the track's Target holds at that hit's beat. Copy Reference in a parameter's Argument menu writes the reference for you, and a message whose parameter has gone is flagged and warned about.
- **Multi-selection.** Drag selected clips across tracks, rename them together, and set their stop buttons at once; a group's slot selects its members' clips.

### Fixed

- Stop All Clips withdraws a scene's waiting tempo change.
- Releasing B while typing in a field no longer commits what has been typed so far.

### Before you upgrade

Saving writes format 28, which v4.4.0 and older can't open. This release opens format 24 to 27 sets and saves them as format 28.

### Details

### Added

- **Triggers device.** The Browser lists Triggers under the Target: a device for clip tracks that holds a list of OSC messages, one per row (up to 128), which clips hit and a click, a note or a key fires. It is told in [docs/triggers.md](docs/triggers.md), and [examples/triggers.ron](https://github.com/zealtv/qtable/blob/v4.5.0/examples/triggers.ron) holds 49 debug-id rows with a range of notes learned across them.
    - **Rows.** A row's message goes out under the device's own Path and the track's; a message that starts with `abs` ignores every Path. Collapsed, the device shows how many rows it holds and a scrolling table of them: each row's number is its fire button and lights as the row fires, and the Note column reads out the note or key mapped to the row. Expanded, the device's Path sits in its title strip, and a click on a row types its name and message in place. Typing a message in the last row and pressing Return adds a row and leaves the field ready for the next. Dragging a row moves it, Delete removes the selected row with its mappings, and the arrows move the selection; each is one undo step. The fire buttons are 14 points tall, below the 20 points other devices' controls keep, so seven rows show at once in a device's height.
    - **Fill.** A line holding a brace group of values fills a row per value, in the syntax path variables use: `/{0..48}/debug/id` makes 49 rows, `/debug/id {0..48}` makes 49 with a number each, and `/preset/load {intro, verse, chorus}` makes three. Pasting several lines into the field makes a row of each. Each fill is one undo step, and a fill that can't make its rows says why in the status bar.
    - **Notes and keys.** In MIDI or Key Map Mode every row's number lights and learns a note, CC or key for its row. In MIDI Map Mode the list's title strip lights too: click it, then press the pad for the first row, and each note above it fires the row that far down the list, as the list stands when the note arrives, so a moved or added row takes the pads with it; notes past the last row do nothing. The strip reads out the notes the range covers, each row its note (its own mapping first), and the mapping list shows the range as one row. Keys learn no range. Info View tells a row's message, the addresses it reaches and what else fires it.
    - **In a clip.** The list takes one lane: each hit reads its row's name or number, hits at the same moment stack, and the lane grows to its deepest stack; its header reads how many rows the clip uses and the selected hit's message. Its triangle opens it into a lane for each row of the list, under the list's lane, where hits are drawn, selected and moved as on any event lane. A double-click in the list's lane adds a hit of the row selected on the device, or else of the selected hit's row, and selecting a hit selects its row on the device.
    - **Expressions.** A row takes expressions as a clip's message lane does (`/{pick(0..3)}/go {rand(0, 9)}`), and Info View tells each one: a hit in a clip draws from where it falls, and a press, note or key from the row's own count of fires, which starts again when a set is opened.

- **Target values in messages.** A message in a clip can send what a parameter on its track's Target holds: `/event 0.0 {target.opacity} 3000`, or `{target.pos.y}` for one argument of several, named by key. Each hit sends what the Target would send at the hit's beat: the stored value, a hand's move made since, or the clip's envelope there, after the parameter's range and conversion and in its type. Right-click a parameter's control on the Target and choose Copy Reference to get the text. The Message field refuses one that names nothing on the track, listing the parameters there. One that later names nothing (its parameter deleted, its clip moved) stays as typed, its lane drawn in the status bar's yellow, and its hits send nothing; the message can still be retyped around it, and the status bar says it still names nothing. The status bar says so after the edit that caused it, when a set holding one opens, and once per launch when a clip skips a hit for it. Info View tells what each reads and the value it holds now, and a Target parameter's Info View gives the text that reads it. A reference stands alone as an argument: not in an address, not in a `pick` set, and not yet in a Triggers row.

### Changed

- **Format 28.** Saving writes format 28, which v4.4.0 and older can't open: they report the set as from a newer qtable. This build still opens format 24 to 27 sets, as written by v4.1.0 to v4.4.0, and saves them as format 28. The example sets carry format 28 and send the same messages as before.
- **Rename and stop buttons over a selection.** With several slots selected, ⌘R (or Rename in a selected clip's menu) opens one name field, and Return gives every selected clip that name, as one undo step; empty slots stay empty. When the selected slot is empty, the field opens on the selection's last clip, reading scene by scene. ⌘E (or Toggle Stop Button in a selected slot's menu) changes every selected empty slot's stop button at once: off when any of them has one, otherwise on, as one undo step; clips are skipped. Both follow Live 12 as observed on 2026-12-20. From a slot outside the selection, the menu acts on that slot alone, as before.
- **Drag a selection across tracks.** Selected clips in several tracks drag together: sideways by whole clip tracks (stepping over group columns, and over a folded group's hidden tracks) and up or down by whole scenes, clamped so every clip stays on the grid. Each lands replacing any clip there; the selection's empty slots clear nothing, and clips it passes over stay. Option-drag (Ctrl on Windows) copies. A clip that lands on another track brings the definitions it plays, as one moved clip does. It is one undo step, the clips are selected where they landed, and the status bar says how many moved and what they replaced or brought. A drag inside one track works as before. Live's own multi-clip drag couldn't be observed, so this follows Live's manual and qtable's drag in one track.
- **A group's slot selects its tracks' clips.** A click on a group's slot selects every member track's slot in that scene, folded or not, as Live 12 did on 2026-12-20. Delete, ⌘C, ⌘X, ⌘D and 0 then act on those clips as one undo step: Copy keeps them side by side as a block, and Duplicate copies them one scene down and selects the group's slot there. Before, ⌘C and ⌘D on a group's slot copied or duplicated its member tracks; with the group's title selected they still copy and duplicate the group. A right-click on one of the selected clips keeps them all selected. The slot still launches its row, and the arrows still move from it. Pasting onto a group's slot isn't supported yet.

### Fixed

- Releasing B while typing in a field no longer commits what has been typed so far, as a click away would. Before, the field committed partway through the word.
- Stop All Clips now also withdraws a scene's tempo or time signature change that was waiting for its bar, as Stop and Cancel Scene Launch already did. Before, the launches were withdrawn but the tempo still changed at the bar.
- An Enum Value's width is measured the way its dropdown draws the names, so a level with Japanese or other non-Latin text is no longer too tight. A level name longer than the field ends in `…` on the closed face instead of wrapping, and the list keeps the whole name.
- A Particles device's Device On lane no longer turns it off or on at a late pass ahead of a clip that launches on a follow action earlier than the lane's change, which could leave the device sending for a clip whose own lane is off from the launch. Only a pass delayed by tens of milliseconds saw it.
- Firing an imported event whose text argument the receiver gave no default now says so in the status bar ("Sent empty text for …: the receiver gave no default. Type some before firing."). The event still fires; some receivers refuse empty text.
- A long level name on the lane view's left axis loses its middle instead of its start.
- In a narrow Detail View the clip editor's point row hides Curve whole instead of squeezing and clipping the Value field.

## v4.4.0 (2026-12-19) — format 27

A polish release: the interface reads more like Live, and the Target device's number and type editing no longer refuses or forgets.

![qtable's Session View with the Intro scene playing and a clip's events open in the Detail View](https://raw.githubusercontent.com/zealtv/qtable/v4.4.0/docs/images/session-view.png)

### What's new

- **A tidier interface.** Views round their outer corners, every control is 20 points tall, popup lists are square, and panels line their rows up on one grid.
- **Type numbers your way.** Min and Max can be typed in either order, a Default outside the range moves the range, and a number that can't be read goes back to the stored value when you click away.
- **Change a type without losing work.** No type or control change is refused, and what a change sets aside (a range, a control, Enum options, a Default) comes back when you change back.
- **Toggle and Enum on any number,** with no range needed.
- **Tidier device faces.** The Target's inspector stays put as its face grows; Monitor and Particles follow the device guideline.

### Fixed

- A trackpad tap on a device's title or a Target's parameter or event no longer leaves it following the pointer.

### Before you upgrade

Saving writes format 27, which v4.3.0 and older can't open. This release opens format 24, 25 and 26 sets and saves them as format 27.

### Details

### Changed

- **Format 27.** Saving writes format 27, which v4.3.0 and older can't open: they report the set as from a newer qtable. Format 27 lets an event's Float or Int argument without a range use the Toggle or Enum control, which older formats refused. This build still opens format 24, 25 and 26 sets, as written by v4.1.0 to v4.3.0, and saves them as format 27. A format 24 to 26 set holding an unranged Toggle or Enum on a number is refused, as those releases refused it. The example sets carry format 27 and send the same messages as before.

- **Corners.** Each view (the grid, the Detail View, the Browser, Settings) rounds its outer corners at 4 points, as Live 12 does; the grid, headers and controls stay square. Popup lists, menus, the meter popup and colour swatches are square; the status message rounds at 3 points.
- **Control height.** Every field, chooser, toggle and button is 20 points tall. A chooser draws its arrow over its face, and a click on the arrow opens the list as a click on the text does. Buttons centre their labels.
- **One disabled look.** A disabled control shows a grey fill; a lit one keeps its dark text.
- **Panels.** The left column's rows end at the strip's edge, scrolled or not; Legato and Quantize share a row, and the Scene panel's title shows its name on its colour, as the Clip panel's does. The clip footer has one left edge, and its Value takes the Float width, or, for an Enum, the width of its longest level (up to 220 points). The strip's Output row is 40 points, its label above its chooser.
- **Settings.** The pane takes the Detail View's ground in a frame rounded like a view, under a title strip. Each MIDI port's Remote switch is a boxed toggle; a port saved on but not connected shows it grey.
- **Min and Max in any order.** A Target argument's Min and Max (and the Particles device's X and Y bounds) can be typed either way round; the pair is stored low to high.
- **A Default outside the range moves the range.** Typing a Default past Min or Max moves that bound to it, and narrowing a range past the Default moves the Default; the status bar says what moved.
- **Forgiving number boxes.** A number box that can't read what was typed shows the stored value again when you click away, Tab or save, and the status bar says why; the save goes ahead. Seed and Id offset round a fraction instead of refusing it.
- **Changing a type never refuses.** Changing a Target argument's type or control always succeeds. An Enum whose labels don't read as distinct numbers in the new type is numbered 1, 2, 3, and clip hits and envelope points keep the option they chose. A Toggle or Enum can sit on a Float or Int with no range.
- **Set aside, not thrown away.** What a type or control change would drop (the range, the control a Bool replaces, Enum options, a Toggle's or Enum's Default) is kept for the session and comes back when the change is undone by hand, with a notice each way. Turning Range off dims the kept pair, and turning it on brings it back. A first range on an Int is 0 to 127. Nothing set aside is saved.
- **Target faces.** An expanded Target reads entry editor, inspector, face, so the inspector holds still as the face grows. The entry editor's fields share one edge, Type and Control reach the row's end, and Enum options sit under one heading row.
- **Monitor and Particles faces** are laid out to the device guideline; the Monitor's Table and Log tabs are sized to their labels and centred.
- **OSCQuery.** Importing from a server accepts a reply of up to 8 MiB (2 MiB before), as a large set with an equaliser needs.

### Fixed

- A tap on a trackpad, whose press and release can arrive together, could leave a device or a Target entry following the pointer with the button up; any release now ends the drag. v4.3.0 had this too.

## v4.3.0 (2026-12-17) — format 26

Tracks and the clip editor resize, the Detail View shows a clip and its devices together, and several clips can be edited as one block.

![qtable's Session View with the Intro scene playing and a clip's events open in the Detail View](https://raw.githubusercontent.com/zealtv/qtable/v4.3.0/docs/images/session-view.png)

### What's new

- **Resize tracks and lane names.** Drag a track's title-bar edge, or the line beside the clip editor's lane names; both save with the set.
- **Clip View and Device View together,** each with its own toggle in the status bar.
- **Edit a block of clips.** Shift-click or Shift+arrows select across tracks; Delete, Cut, Copy, Paste and Duplicate act on the whole block.
- **A ruler like Live's,** numbering bars, beats and sixteenths as they fit, with bands on every tab.
- **`step(set)` and backwards ranges** such as `48..0` in messages.

### Before you upgrade

Saving writes format 26, which v4.2.0 and older can't open. This release opens format 24 and 25 sets and saves them as format 26.

### Details

### Changed

- **Format 26.** Saving writes format 26, which older builds cannot open. This build still opens format 24 and 25 sets, as written by v4.1.0 and v4.2.0, and saves them as format 26. A set from format 23 or earlier is refused as before. The example sets carry format 26 and send the same messages as before.

### What's new

- **Resize tracks.** Drag the right edge of a track's or group's title bar (an output's or Main's left edge) to make its column narrower or wider. A track snaps to one of five widths, from just its launch buttons (24 points) through the default (104) to 292 points, and Main to 104, 208, 416 or 936. With several tracks selected, dragging one of them resizes them all; holding Option (Alt) resizes every track in its region. Widths save with the set (format 26) and make no undo step; sets from older formats open at the default width.
- **Hide what does not fit.** When room runs short, qtable now hides whole elements in a set order, as Live does, rather than clipping or scrolling them. A narrowed track loses, in turn, Track Delay's ms switch, its Output, Solo beside the Activator (it stacks underneath), its Path, the whole title (the name's first letter stays), the progress line and Track Delay, then its clip names; the launch and stop buttons, meter, Activator and Solo always stay. In a narrow window the Control Bar drops Draw Mode, Key and MIDI first, then Save As, Settings, New, Open, Save and an unlit Re-Enable Automation; the Envelopes bar under the clip editor no longer scrolls sideways but drops its message read-out, then Position and Length, Start and End, and Loop; the status bar drops the track's name. Command-N and Command-O now make a new set and open one, so New and Open stay within reach when their buttons have gone.
- **Resize the clip editor's lane names.** Drag the line between the lane names and the timeline in the Events and Overview editor (over the ruler's corner or any lane) to make the name column narrower or wider, from 64 points to the editor's width less 240; the timeline keeps its right edge. A double-click on the line fits the longest name in the clip, up to 360 points. One width serves every clip, and it saves with the set. A message that still doesn't fit loses its middle rather than its end: its arguments go first, then the middle of its address, so `/{shuffle(0..49)}/…/freq` still tells its lane from `/{shuffle(0..49)}/…/play`.
- **Clip View and Device View together.** As in Live 12, each view of the Detail View has its own triangle toggle at the right of the status bar, just left of its selector (the clip and device thumbnails), in place of the single Detail View toggle. A toggle shows or hides its own view: with both on, Clip View sits above Device View and the Info View beside Device View, so a clip and the devices it drives show at once. Device View keeps its height and Clip View resizes by its top edge. In a window too short for both above the grid, Device View waits, hidden, with an orange outline on its toggle, and returns when the window grows. Command-Option-3 toggles Clip View and Command-Option-4 Device View; Command-Option-L still hides or shows them together, and Shift+Tab, with no field focused, switches between them. With one view open a click still chooses its side; with both open a selection only changes what they show. A click on a selector shows its view alone, or with both open gives that view the keys. A light outline, not the orange frame, now marks a selector whose view shows. Clip View keeps the last clip selected after a track's header is clicked, as Live does, where before it went blank.
- **Select clip slots across tracks.** Shift-click now selects every slot in the rectangle from the slot clicked first to the one Shift-clicked, across tracks as well as scenes, as Live 12 does; it used to select only the clips between them in one track. Empty slots in the rectangle are selected too, and drawn so. Command-click (Ctrl on Linux and Windows) adds or removes one slot in any track, and a later Shift-click re-forms the rectangle from the last slot clicked, keeping the slots picked with Command. Command-A, with a slot selected, selects every slot. A rectangle takes only the tracks you can see: across a folded group it takes nothing from the hidden ones. Colour and `0` (the Clip Activator) reach every selected clip, in any track, as one undo step, and skip the empty slots; a right-click inside the selection keeps it. The Detail View and the highlighted scene follow the slot clicked last. The selection names its slots by track and scene, so when scenes are added, removed or reordered under it, or tracks moved, it still holds the same slots; an undo or redo leaves just the slot clicked last. A selection that spans tracks doesn't drag yet.
- **Shift+arrows select.** With the grid active, Shift+arrow moves the slot selected last one step and re-forms the selection from the slot clicked first: Shift+Down then Shift+Right from a clicked slot selects a 2 by 2 rectangle, and Shift+Up shrinks it to one row, as in Live 12. The rectangle can cross the slot it started from, stops at the first and last track and the first and last scene, steps over the hidden tracks of a folded group, and keeps slots picked with Command-click. The same keys extend a selection of track titles (Shift+Left or Right) and of scenes (Shift+Up or Down). Arrows without Shift still select the neighbouring slot alone.
- **Delete, Cut and Copy a selection.** With several slots selected, Delete (or Backspace), Command-X and Command-C, and Delete, Cut and Copy in a selected clip's right-click menu, act on every selected clip, in any track, as Live 12 does. Delete empties the clips' slots and moves nothing else; the slots stay selected, and one undo step ("Delete Clips") brings every clip back. Cut does the same in one step ("Cut Clips") and keeps the clips on the clipboard only if they went. Copy takes the clips as a block that keeps their layout: each keeps its place from the selection's top-left corner, across tracks and scenes, empty slots included. A right-click outside the selection, or a single selected slot, acts on that slot alone, as before.
- **Paste a block.** Command-V, or Paste in a slot's right-click menu, puts copied clips back in the layout they were copied in, as Live 12 does: the block's top-left lands on the selected slot (with several slots selected, on their top-left), each column on the next track to the right that you can see, and each row on the next scene down. A pasted clip replaces the clip it lands on; the block's empty slots leave whatever is under them. A block that runs past the last scene adds scenes to hold it; one wider than the tracks from there to the right is refused, and the status bar says how many tracks it needs. A clip that lands on another track brings the definitions it plays, as one pasted clip does: clips that play the same one add it once, and a lane whose device the new track lacks goes. The whole paste is one undo step ("Paste Clips"), the pasted clips are selected afterwards, and the status bar counts the clips pasted and replaced, the scenes added and any lanes adopted or removed. One copied clip pasted onto several selected slots lands once, at their top-left.
- **Duplicate a block.** Command-D, or Duplicate in a slot's right-click menu, copies every selected clip directly below the selection, as Live 12 does: the copies keep their layout, across tracks and scenes, and land as many scenes down as the selection is tall (empty slots count towards the height). Each copy replaces the clip it lands on, and the block's empty slots leave whatever is under them; scenes are added only when the copies run past the last one. One clip now follows the same rule: Duplicate replaces the clip below it where it used to insert a scene, and adds a scene only at the bottom. The copies are selected afterwards, so Command-D again carries on down the grid, and the whole duplicate is one undo step ("Duplicate Clips"). The status bar counts the clips copied and replaced and the scenes added.
- **Backwards ranges.** A range lists its values from the first number typed to the second, so `48..0` holds the same 49 values as `0..48`, counting down. It works in a set (`pick(48..0)`, `shuffle(3..0, all)`), in a path variable's Values (`48..0`, written back as typed), and `rand(5, 1)` and `rand(0.8, 0.2)` take their bounds in either order (an Int from 1 to 5, a Float from 0.2 up to just under 0.8). A range typed the other way round draws apart from its twin, as any other spelling does. A path variable holding one backwards range turns its control over: the control's low end sends 48 and its high end 0, so a rising envelope walks the receivers down. No stored shape changes.
- **A ruler like Live's.** The clip editor's ruler numbers the finest of sixteenths, beats, bars, then 2, 4, 8 … bars whose numbers fit, whether the clip shows whole or zoomed, with short ticks one level finer between them, and no longer reads the Grid. Each number stands on Live's tick with a small foot. Faint bands alternate under the lanes, a beat, a bar or several bars wide as the zoom allows, on the Events, Envelopes and Overview tabs alike; they count from the clip's start, so they stay put while scrolling.
- **Show or hide the other envelopes.** The Envelopes tab's Control chooser has a new row, Show other envelopes, under Only show adjusted envelopes. Ticked (the default), the tab draws the clip's other envelopes faintly behind the chosen one, as before; unticked, it draws only the chosen envelope, as Live does. The hits' ticks along the floor stay either way. The choice applies to every clip and is kept on this computer, not in the set. It is saved in `config.ron`'s `display` section only while it is off; the file then says version 3, which an older qtable refuses and leaves untouched.
- **`step(set)`.** A new expression that sends its set in the order typed, one value per hit of its lane, then starts again from the first: `/{step(0..3)}/id` sends to 0, 1, 2, 3, 0…, and `step(48..0)` walks down. It counts its lane's hits as `shuffle` does, from each launch and on through the loop, so two lanes holding the same `step` with different rhythms send different values on a shared beat. A step may repeat values, which spells out a ping-pong (`step(0..3, 2..1)`) or a stride (`step(0, 4, 8, 12)`); `pick` and `shuffle` still refuse repeats. Info View reads "step(0..3): 4 values in order, then from the start".

## v4.2.0 (2026-12-16) — format 25

Clips can work out parts of their messages as they send, and a clip can be switched off as in Live.

![qtable's Session View with the Intro scene playing and a clip's events open in the Detail View](https://raw.githubusercontent.com/zealtv/qtable/v4.2.0/docs/images/session-view.png)

### What's new

- **Expressions in messages.** Braces in a clip's message hold a function worked out at each send: `/{pick(0..48)}/debug/id` sends each hit to one of 49 addresses.
- **Deactivate a clip.** The Clip View's switch, the `0` key or the clip's context menu turns a clip off; launching it stops its track and plays nothing.
- **Capture to Clip.** Capture a device, or one control, into a clip, so launching it brings the receiver back to that state.

### Fixed

- The Detail View keeps enough height to show a clip's message lanes.
- Clicks and envelope edits land where the pointer is in a scrolled Detail View.
- A clip launched with Quantization None sends its envelopes' first values.

### Before you upgrade

Saving writes format 25, which v4.1.0 can't open. This build opens format 24 and 25 sets; keep a copy of any set you may want to open in v4.1.0.

### Details

#### Added

- **Deactivate a clip, as Live's Clip Activator does.** The switch at the left of the Clip View's title turns a clip off and on, `0` does it for the selected clips in the grid, and a clip's context menu offers Deactivate Clip (Activate Clip on one that is off), as Live's does. A deactivated clip draws dark grey with a dim name and a stop square in place of its launch triangle, and its Clip View title turns grey. Launching it, or a scene holding it, stops its track at the launch point and plays nothing; turning off a clip that plays stops it at once; follow actions pass over it. It saves with the set (format 25).
- **Capture to Clip, from a device or from one control.** A capture writes each value as its control shows it (the value an envelope is playing, a held one, a hand's, else the stored one) into a clip as one flat envelope. Launching the clip sends each value on its launch beat, changed or not, so it brings the device back to that state.
  - **A device.** Right-click its title bar and choose Capture to New Clip: a one-bar clip, Loop off, named after the device, holds every parameter, Device On and path variables included. It goes in the selected slot on the device's track if empty, else the next free slot below it, else a new scene at the bottom; the selection moves to it while the Detail View stays on the devices, so a second capture lands below the first. With several devices selected, one clip named after the track holds them all. The row is unavailable for a device with nothing beyond Device On (a Monitor) and on a track without clips.
  - **One control.** A parameter control's right-click menu (any Target control, a path variable's cell, a Particles control) gains a capture row above Show Envelope. With a clip selected on the control's track it reads Capture to Selected Clip and writes that argument's value into the clip, replacing the envelope it had for that argument and leaving the rest of the clip as it was. With an empty slot selected, or none on that track, it reads Capture to New Clip and makes a clip by the same slot rule, then selects it, so the next control's capture adds to it: three right-clicks build a clip that sets three values. A path variable's cell captures the variable alone. If the control was turned by hand over the envelope of the clip playing on its track and the capture goes into that clip, the control follows the clip again (the value doesn't change). The row is left out on tracks without clips.
  - The status bar says what went in ("Captured Particles to a new clip: 28 values", "Captured Size 1.20 into \"Verse\", replacing its envelope"), and each capture is one undo step. Both Particles example sets end with a capture scene: 3 points (16 in the larger set) in Orbit with Clear off.
- **Expressions in messages.** Braces in a clip's message hold a function, worked out at each send: type `/{pick(0..48)}/debug/id` into the Message field, or into an empty slot after `/`, and each hit goes to one of 49 boxes. `pick(set)` sends one value of a set (`0..48`, `intro, verse`, `0..7, all, g1`), `shuffle(set)` each value of a set once in a random order, then a new order, never the same value twice in a row (up to 1024 values, counted along the lane's hits), `rand(a, b)` a number between two bounds (an Int from whole numbers, else a Float), and `truepick`, `trueshuffle` and `truerand` do the same differently every session, where the others play the same values each time the set is loaded and launched the same way. An expression may be part of an address, every value it could give checked when you press Return, or a whole argument, its OSC type fixed by what it holds. The same expression, spelled the same, in the same clip on the same beat gives the same value, so `/{pick(0..48)}/opacity 0.5` and `/{pick(0..48)}/feedback 100` on one beat reach one box; another spelling (`pick(0, 1..48)`), beat or clip draws on its own. The lane header shows the message as typed, an expression in the dimmer ink its values take; Info View keeps the address's braces and adds a line per expression ("pick(0..48): one of 49 values, chosen at each send", "shuffle(0..48): each of 49 values once, then reshuffled"; a `true` function's line ends "different every session"), and its Sends line lists each expression with its type tag (`Sends i f: 1, rand(0.2, 0.8)`). The Monitor shows the values sent. A refused expression stays in the field, outlined, with the reason in the status bar; braces holding a set alone, as `/{0..49}/debug/id`, are refused with "braces in a message hold a function: {pick(0..49)}". Sets store expressions as typed (format 25). The new example `examples/random-debug-id.ron` lights a random box on every beat.

#### Changed

- **Format 25.** Saving writes format 25, which older builds cannot open. This build still opens format 24 sets, as written by v4.1.0, and saves them as format 25. A set from format 23 or earlier is refused as before. The example sets carry format 25 and send the same messages as before.

#### Fixed

- **The Detail View keeps enough height to show a clip's message lanes.** Opening a clip in a short window, or after dragging the divider down, could leave the Detail View too short to show any of the clip's lanes (at the default split, a 640 pt window showed little more than the Clip section). The Detail View now keeps at least the height the devices take (238 pt), which shows the editor's first three lanes and its Message row beside the clip's Clip fields; the Launch section's rows are a scroll away. The default split and a dragged divider both respect it, and the window's minimum height rose from 420 to 538 pt to match. A screen shorter than that keeps the grid's minimum and scrolls the Detail View's left column instead of hiding it.
- **A click no longer changes a time or number field in a scrolled Detail View.** With the Detail View's left column scrolled down (a clip with an Unlinked follow action makes it tall enough), clicking a field such as Follow Action Time or Length added to its value, by as many steps as the column was scrolled (15 bars for 90 points), as if it had been dragged. Dragging a field still changes it, by the distance the pointer moves.
- **Envelope edits land where the pointer is in a scrolled clip editor.** With the Events or Overview lane list scrolled down, dragging an envelope point, painting an envelope or moving a selected region used to jump by the distance the list was scrolled. They now follow the pointer.
- **A clip launched with Quantization None sends its envelopes' first values.** A clip launched unquantised didn't send an enveloped value on its launch beat when it equalled the last value sent for that argument, so a clip meant to restore a state could leave a receiver that had changed meanwhile where it was. It now sends every enveloped value on its launch beat, as a quantised launch does.

## v4.1.0 (2026-12-15) — format 24

qtable can bring a receiver's OSCQuery namespace into a set as Targets, and clips can send plain OSC messages of their own.

![qtable's Session View with the Intro scene playing and a clip's events open in the Detail View](https://raw.githubusercontent.com/zealtv/qtable/v4.1.0/docs/images/session-view.png)

### What's new

- **OSCQuery receivers in the Browser.** List them by address or over mDNS, and drag part of a namespace onto a track to import it as a Target; `qtable import` does the same from the command line.
- **Shared definitions and templates.** Several Targets can use one definition, each with its own Target Path, and a run of identical channels imports as one template.
- **Path variables.** One Target can reach many receivers (`/{box}` with values `0..48`), and hits and envelopes choose which.
- **Messages in clips.** Type `/address 1 2.0` into a clip's Message field, or `/` into an empty slot, and the clip sends it with no Target needed.
- **The message line.** Select a Target lane or hit, and the Message row and Info View show the whole message it sends.
- **Scene tempo and time signature**, a time signature in the control bar, scene follow progress, and Device On as an automatable parameter.

### Fixed

- The app's icon shows in Cmd+Tab and the Dock.
- Clip and scene names show in rows that a resize uncovers.
- The arrow keys keep the selection in view, and Insert Scene goes below the selection, as in Live.

### Before you upgrade

Saving writes format 24, and this build opens only format 24: sets saved by v4.0.0 or earlier don't open in it, so keep v4.0.0 for any such set.

### Details

- **Messages in clips.** A clip can send OSC messages of its own, with no Target device. Type a message (`/trig/gain 0 1 2000`) into the Message field at the bottom of a clip's Events or Overview tab and press Return: the clip gains a message lane after the Target's rows, with the address in text ink and its values dimmer, and takes hits like any row. A message is an address and its values as plain text, their types inferred (`1` an Int, `1.0` a Float, quotes around a String that would read as something else), and a set stores it as it stores any lane (format 24). Select a lane by its header or one of its hits and the field shows its text, with the Paths it sits under dim before it; edit it and Return, and every hit follows. Adding and retyping a message are each one undo step ("Add Message", "Edit Message"); Delete on a selected header clears the lane and its hits. Message headers copy, paste, delete and drag to a new order among themselves, and region copy and paste carry message hits, into another clip too: hits pasted without their lane land on the clip's lane holding the same message, or on a copy of it. A clip keeps its message lanes when duplicated, moved, or pasted to another track or another set, and no Target is added for them. A message hit's row offers only Remove hit, since the hit holds no values of its own, and Info View shows a lane's whole message for each destination, its Paths and what it sends. A refused message stays in the field, outlined, with the reason in the status bar. Control characters in a String show as their Unicode control pictures (␊ for a newline), a Float too small for 32 bits shows as `0.0` once stored, and lanes holding `0.0` and `-0.0` count as two messages. The empty Events tab says "No events yet. Type a message below, or add an event to a Target device on this track." Messages send through the track's routes and Paths, with the same delay, output latency, Stop, Activator and Solo behaviour as Target hits; a Target's Device On leaves them sending, and retyping a lane changes its next hit.
- **What a Target lane sends, in Info View.** Point at a Target event's lane header or one of its hits, or at an envelope lane's header or one of its points, in a clip's Events or Overview tab: Info View shows the address for each destination (an absolute address alone) with a hit's or a point's values after it, where the address comes from, and a "Sends" line with the type tags and each argument's name and value (`Sends s: file clicks`). A hit's address takes the values it sends its path variables with; a header keeps the braces. An envelope's parameter lists every argument in the order it sends them, the others at their current values. Values read as message text does (`1` an Int, `1.0` a Float, quotes around a String that would read as something else).
- **The message line.** The Message row at the bottom of a clip's Events or Overview tab follows the selection. With a Target event's lane, one or more of its hits, or an envelope lane or point selected, it reads out the whole message that lane sends, as flat text that takes no typing: the older Paths dim, the Target's Path mid-grey, the event's or parameter's own path bright, then the values (a hit's own, `mixed` where several hits differ, a point's value, or the argument names while a header is selected, an envelope's in automation red). A long line gives up its leading Paths first, then cuts at its end. Point at it and Info View shows that lane's addresses and what it sends. With several lanes selected the row is empty; with nothing or a message lane selected it is the Message field, so Return adds no message lane while a Target lane is selected (Escape clears the selection first). The hit row below has no "Hit arguments" label or no-arguments hint: the argument names label the fields. On the Envelopes tab the same readout sits at the end of the Device and Control row. It shows the chosen argument's whole address, then its values, the enveloped one at the selected point's value (`mixed` across several points with different values) or by name in automation red while no point is selected. It is the row's first thing to go: when the choosers and region fields leave too little room for it whole, as Unlinked's region fields can, it disappears rather than cut, and the choosers and fields never move for it. Point at it and Info View shows what that parameter sends.
- **Tab cycles a hit's boxes.** With a hit selected, Tab in one of the argument boxes under the timeline commits it and moves to the next, Shift+Tab to the previous, and each wraps round: Tab from the last box goes to the first, Shift+Tab from the first to the last, where it used to leave the row for the control bar. A hit's Path boxes come first, then its arguments in the order they are drawn; a Bool toggle and a Path dropdown take no Tab stop, and the hit stays selected.
- **Typing a message into an empty slot.** Select an empty slot and press `/`: the slot's field opens holding the slash. Type a message (`/trig/gain 0 1 2000`) and press Return to make a one-bar clip, Loop off, with that message as one lane and one hit at its start, in one undo step; Escape, or nothing typed past the slash, leaves the slot empty. A message that doesn't parse keeps its text with the invalid outline, and the status bar says why; the field stays open, with the text, when you click another slot (Rename or Delete on another clip closes it), and the outline goes as soon as you change the text. A clip with no name shows its first message in its slot, as the Detail View's clip name and in the Monitor, and follows later edits to that message; a named clip shows its name as before. Double-click still makes an empty clip, as in Live, and a Key Map mapping on `/` keeps the key.
- **New clips start with Loop off.** A clip made from an empty slot (double-click, Create Clip or the menu) plays through its length once until you turn Loop on in the Clip View; a loaded, pasted or duplicated clip keeps its own Loop setting, and sets saved before this build play as they did.
- **Time signature in the control bar.** Edit the numerator and denominator beside Tempo, by typing, arrow keys or dragging. Changes apply immediately and save with the set; each field change or drag is one undo step. The CLI also accepts `signature 7/8`.
- **Receivers in the Browser.** The Browser lists OSCQuery receivers under its devices. Type a receiver's address (`host:port`, or a URL with a path to read part of its tree) in the field just under the Receivers heading and press Return: it is asked for its namespace in the background, so a slow receiver never stops the window, and the namespace opens in place with its containers closed (▶ opens one, as do the Right and Left arrows). A row that would make nothing reads dim, and Info View says why when you point at it; the receiver's own row lists the notices, grouped by cause with a count. Drag a row onto a track, or into a device chain, to import that part of the namespace as a Target; double-click a method's row, or press Return on any row, to load it on the selected track, while a double-click on a receiver's row or a container opens or closes it, as Live's Browser opens a folder. A drop more than a few seconds after the receiver last answered asks it again first, so the Target starts from the values the receiver reports at that moment. The track routes to an Output that already sends to the receiver's address, or else to a new one made from its `HOST_INFO`, and the whole import is one undo step; the imported Target opens collapsed, showing just its controls. ▶ on a receiver's row asks it again. Receivers that advertise themselves on the network (OSCQuery's `_oscjson._tcp`, over mDNS) list themselves while the Browser is open, with "No OSCQuery servers found" under the address field when none answers, and typing an address works as before; one running on the same computer lists as `127.0.0.1`, so a set made from it still reaches it after the network changes. Receivers stay listed, whichever set is open, until qtable quits. Problems with the fetch or the import show in the status bar, and a typed address that never answers leaves the list again, its text back in the field to be put right. A node whose receiver lists other forms (`OVERLOADS`) shows a count chip beside its type: click it to list them as rows with their type and the receiver's description, and tick any you want, which come in as events when the node is dropped (several nodes dropped together too), while unticked forms add nothing.
- **Templates.** `qtable import --template` imports a subtree that holds others (a mixer's `/ch/1`, `/ch/2`, … channels, say) as one definition that every chosen track shares, each with its own Target Path. Each Target starts from the values the receiver reports at its own path, and otherwise from the picked subtree's. A template is refused, naming the Path that would move addresses, if a track, group or Output Path would change one it sends to. In the Browser, shift- or cmd-click several identical sibling rows (the channels, say) and drag them onto a track to import them as a template: one Target per row on that track and the clip tracks after it, each with its row's address as Target Path, or nothing at all if the tracks run out or a Path would move an address. Rows dropped together must be alike, holding the same addresses in the same forms (`/all/trig` and `/all/tilt` don't, nor do several methods), or the drop is refused in the status bar, naming the first that differs, and `qtable import --template` refuses the same way.
- **Importing sends nothing.** Neither the import, nor its undo or redo, nor opening the set it made sends OSC, even to an Output a track already sent to. A value goes out once you change it, and Play still sends every value, as it does for any set.
- **What becomes an event and what a parameter.** An address whose receiver reports no current value (no `VALUE`, one that isn't a value of its OSC type, or one outside its `RANGE` or `VALS`) imports as an event, not a parameter, whatever its `ACCESS`: qtable has no value of the receiver's to hold for it. Info View notes each one as a guess. An address imports its own form only: another form the receiver lists for it (its `OVERLOADS`, such as `/master` taking two floats beside its one) imports only when you name it (`qtable import --form /master:ff`), as an event whose leading arguments of the parameter's types start from the parameter's current value where it can hold it, so firing it untouched doesn't send zeros; an address whose own form can't be imported takes its first usable overload instead. Naming another form leaves the key of the address's first entry as it was, adding the form's type only to the later ones (`master_ff`), so a Target pointed by Use Definition… at a re-import with a form ticked keeps that entry's envelopes and values. Each imported entry is named by the last part of its address, with as many parts before it as it takes to tell it from the others (`/0/trig/gain` and `/0/tilt/gain` read "trig gain" and "tilt gain").
- **`qtable import`** does the same from the command line: `qtable import <project.ron> <url> --track <track>[=<path>]`, with `--pick`, `--template`, `--form`, `--output` and `--dry-run`. It saves the set, so it can script a run of tracks. See docs/cli.md.
- **Sharing a Target's definition.** A definition (a Target's events and parameters) lives once in the set, and a Target uses it with its own Target Path and its own current values. Adding, duplicating or pasting a Target still gives it a definition of its own; several Targets share one only when you ask, by importing a template or by **Use Definition…** in a Target's right-click menu (lists the set's other definitions, shared ones first, and points this Target at the one you pick: clips, envelopes and values keep what it also has, matched by entry, and the rest is removed). **Make Unique** gives a Target a copy of its definition and leaves the others. Once another Target uses a Target's definition, its editor opens with a Definition row: the definition's name (rename it and every Target that uses it is renamed) and "used by 3 Targets". An edit to a shared definition (an entry added, an argument changed) changes every Target that uses it, in one undo step; made away from the editor (typing a lane's path in a clip, say), the status bar says "Edited the definition shared by 3 Targets".
- **Descriptions and trigger encodings.** A definition, its events and parameters, and each argument can hold a plain-text description, which Info View shows when the pointer rests on the Target's Path, an entry or an argument. An event with no arguments can be sent as OSC's `N` (nil) or `I` (impulse) instead of with an empty argument list. A parameter's Enum may hold a single option.
- **Argument names from the receiver.** A receiver that lists a name for each argument in `ARGUMENT_NAMES` (an attribute qtable proposes for OSCQuery: one string or `null` per type tag, on a method and on each overload) has its arguments imported with those names instead of "Arg 1", "Arg 2", and a list of the wrong shape leaves that form's arguments unnamed with a notice in Info View, never refusing the import.
- **A guide for receiver authors.** [docs/oscquery.md](docs/oscquery.md) says which OSCQuery attributes qtable reads and what each becomes, the `ARGUMENT_NAMES` shape, the advice to give `OSC_PORT` always and `OSC_IP` only when OSC goes to another host than HTTP, and what makes a namespace import well.
- **Headings by node on a Target's face.** A Target whose entries sit under different nodes of an address (`/all/trig/play`, `/all/tilt/gain`) shows its face grouped under TRIG, TILT and so on, each group's events then its parameters, with the node's name dropped from the titles ("gain", not "trig gain"); a Target whose entries share one parent keeps EVENTS and PARAMETERS, and nothing is stored, so the set file is unchanged. Hand-made Targets whose entries sit under different nodes gain headings too.
- **Reordering events and parameters.** With a Target expanded, drag a cell's title strip to move its event among the events, or its parameter among the parameters, of its group (an orange line marks where it lands), as one undo step that every Target sharing the definition follows, along with the clip editor's rows, while clips and envelopes keep their hits and points and the set file keeps format 20.
- **Path variables.** A Target can declare path variables and place each in its Target Path with braces: **+ Var** in the Target's editor adds `var` (values `0..3`) and appends `/{var}`, so `/{box}` with values `0..48` reaches 49 receivers from one Target. Select a variable on the face's PATH cell to rename it (its braces in the Target Path follow), change its Values (ranges and names separated by commas, taken in order: a whole-number range such as `0..48`, names such as `strings, brass, all`, or both, as `0..48, all, g1`; no value twice) or delete it. In the clip editor, a hit's **Path** field, before its arguments, pins a value for the selected hits, one or many at once, in one undo step; a pinned hit is labelled with its value on its lane, and a hit left empty follows the Target, whose value is the PATH cell's control: a number box for a single range, or else a dropdown of every value in order, which envelopes and mappings can move, so a stepped envelope can walk following hits across the receivers. Info View shows a variable's span ("box: 0 to 48, 49 addresses") and a hit's resolved address. The value forms the address and is never sent as an argument. A parameter under a variable path follows the variable too: each send goes to the address the variable gives at that send's own beat, and moving the variable sends nothing by itself, so the parameter's next change is heard at the current address. Braces go in a Target Path only: a set holding one in any other path (a track Path, an entry path) is refused on load, naming the path.
- **Scene tempo and time signature.** A scene can carry a tempo and a time signature, set in its inspector (an empty field means none), and shown in the scene's launch cell as Live's Main track column does. Launching the scene (its button, a key, a mapping, a remote or a scene follow action) changes the transport's tempo and signature at the beat its clips start, not when pressed, or at once while the transport is stopped; the beat runs on unbroken, and a new signature starts its first bar there, so bar lengths, bar-based launch quantisation and the position readout follow it from that bar. A scene with neither changes nothing. The transport's Tempo and signature follow, and a save keeps the tempo and signature the last scene set, which isn't an undo step, as in Live. A scene takes any positive tempo, as the transport does (Live's scenes stop at 20 and 999 BPM), and Live's signature range: 1 to 99 over 1, 2, 4, 8 or 16.
- **Scene follow progress.** While a scene's follow action is pending, a thin bar fills along the bottom of the scene's launch cell in the Main column, as a playing clip's bar does under its clip (dark on a selected scene's light cell), and the scene's Detail View shows **Remaining** beside Follow Action Time: the time left in bars. beats. sixteenths, rounded up to a sixteenth, counting down to the follow action. Both show only when the follow action will do something: a scene whose actions are both No Action, whose draw came up No Action, or with Follow Actions off shows neither, and Remaining stays empty and dimmed. They reset when the scene relaunches or follows on, follow a Follow Action Time changed mid-run, and go when the transport stops. Live shows neither (Live 12.1, 2026-12-11); qtable adds them so a show can see when a scene will move on.
- **Device On is automatable.** Every device (Target, Monitor and Particles) has Device On as its first parameter, as in Live, so a clip envelope can switch it (a stepped On/Off lane, drawn like any toggle lane) and a mapping can toggle it. Playback reads it at each send's own beat, after the track's delay: while a Target is off it sends nothing, neither hits nor parameter values, and an off Monitor reads nothing. Turning a device back on resends nothing; it carries on with the next hit or value change. This holds for the device's switch too: turning a Target on no longer resends its current values. While an envelope drives it the switch lights as playback has it and wears the automation LED, and clicking it overrides the envelope, as any automated control does. On Particles, off freezes the points: they stop moving and nothing new is sent, and on carries them on from where they stood, as Live's devices keep their own state while off. An envelope turns it at the beat, so through a positive track delay what was already on its way before that beat still arrives, as after Stop; the switch or a mapping turns it at once and drops what was on its way, keeping only the messages that end points. A clip that stops with its lane off leaves the device off, as Live does, and the face says Off. Envelopes and mappings name Device On as they name any argument, so the set file keeps its format.
- **A record of what the receiver sent.** An imported definition keeps the URL, the subtree picked, and the tree and `HOST_INFO` replies exactly as received, with when they were fetched. It is a record of that moment, not the receiver's present state, and nothing edits it. It can be large (up to 2 MiB a definition), and is written once per definition however many Targets share it.
- **The icon shows in Cmd+Tab and the Dock when started by `./qtable.sh`.** The bare `qtable-gui` binary sits in no app bundle, so macOS showed the generic executable icon for it. It now sets its own icon, the satellite in front of a rainbow, as it starts; `qtable.app` shows the same image. Linux and Windows builds are unchanged.
- **Clip and scene names show in newly uncovered rows.** Making the window taller or wider, the Detail View shorter, unchecking a row under the grid or leaving Map Mode used to leave the session grid's newly shown clips and Main's scene names without their text (the boxes and launch buttons drew) until a click redrew the grid. The grid and Main now redraw their names whenever the space their rows and columns are shown in changes size.
- **The arrow keys keep the selection in sight, and start from a clicked launch button.** In a window too narrow for every track, the arrows used to move the selection onto tracks scrolled out of view, so the grid looked as if nothing had happened. The tracks now scroll to show the selected one, header and footer with them, as the scene rows already did. A click on a clip's, group slot's or scene's launch button now selects what it launches, as a click on its body or name does, so the arrows move on from there; a click on an empty slot's stop square still leaves the selection where it was, as in Live.
- **Insert Scene goes below the selection, as in Live.** ⌘I and a scene's right-click Insert Scene used to add the scene at the bottom. It now goes one row below the selected scene, or below the scene of the selected clip slot, and becomes the selection (the slot one row down, when a slot was selected). With several scenes selected it goes below the lowest of them. The new scene keeps its neighbour's name, tempo and time signature, as Live's does (not its colour; a scene still named "Scene 3" and so on gets a fresh automatic name, as a Live scene with no name shows its own number), and the whole insert is one undo step; Jump follow actions keep pointing at the same scenes. With only a track's header selected, ⌘I does nothing, as in Live 12.1 on 2026-12-11; with nothing selected it still adds a scene at the bottom.
- **One colour for a whole selection.** With several tracks selected, a colour chosen from a selected header's right-click menu recolours all of them; with several clips selected, a colour chosen from a selected clip's menu or from the clip's Detail View does the same. Each is one undo step. A right-click on a selected clip keeps the selection (on one that isn't selected, it selects that one alone, as before), and a pick on a header outside the selection recolours only that track. Members that can't take a colour, such as Main, are skipped, and a group's pick leaves its tracks as they were. Live 12.1 behaves this way (checked 2026-12-11); qtable's scenes have no colour, so none are involved.
- **Format 24.** Saving writes format 24, which older builds cannot open. This build opens format 24 only: a set from format 23 or earlier is refused with "unsupported project format version 16; this build supports version 24" (the number is the set's own). Older formats are no longer converted (decided 2026-12-06, with no sets in production use to carry forward), so a set saved by v4.0.0 or earlier opens only in those releases: keep v4.0.0 for any such set you still use. The example sets carry format 24 and send the same messages as before.

## v4.0.0 (2026-12-05) — format 16

qtable gains its first Generator device, Particles: a field of moving points sent as its own stream of OSC, beside the clips and in time with them.

### What's new

- **The Particles device** moves a set number of points (Drift, Bounce, Orbit or Flock) and sends them as a stream, one message per point or one frame per tick, in a form you define.
- **The stream plays with the transport.** It goes out through the track's routes and delay, holds on Stop, freezes while the track is muted or the device is off, and sends each point's End when the device, its track or the set goes.
- **Outputs keep it in bounds.** An output's Budget skips stream values before your parameter changes, and Bundle packs them; clip events and frames keep their timing beside it.
- **You can see it.** The Monitor and meters name a stream's messages, the face's View cell draws the points and counts what was late or skipped, and faults and stalls show in the status bar.
- **Inspect a whole message.** Right-click a Monitor line to see its address, time and every argument with its type, and copy it.

### Fixed

- Clicking a Monitor message no longer throws the device chain back to its start.
- Dragging a device near either edge of the chain now scrolls it, so you can drop past what's on screen.

### Before you upgrade

Saving writes format 16, which older builds cannot open. A set from format 15 or earlier opens unchanged.

### Details

- **The Particles device.** A new Generator device that moves a fixed number of points and sends a stream of its own: one message per point, or one frame per tick, in a form you define (an address and typed arguments for Update, Start and End messages, with point fields or constants). Its 27 parameters (count, size, four kinds of motion, centre, spread, edges, rate, keep-alive, Clear) list in the Envelopes chooser and can be automated, but they have no address, so they send nothing and plan no exact jump. Positions and lengths are in the device's own units (the bounds you set, 10 by 8 metres by default), and their ranges follow the bounds. Its bounds, units label, seed, id offset and message form are settings, one undoable edit that brings the values and envelopes into the new ranges. The frame form warns when its count outgrows one datagram (58 points with the default Update message). The defaults suit a receiver that takes `/pt id x y size 1` points in a 10 by 8 metre room; nothing in the device is tied to one receiver. Generators sit on tracks with clips only. Its face is four cells, 492 px wide: Points (Count with Clear beside it), Space, Motion (the mode chooser in the cell's title strip, and the chosen mode's parameters below it, in a cell that keeps one size in every mode) and View (a display of the room with its points, a word in its title strip naming why they stand still, and the stream's health counts); expanded, it adds the bounds and units, the output settings (form, rate, keep-alive, seed and id offset), and an editor for the Update, Start and End messages: tabs and an On switch in the cell's title strip, the address, and for each argument a source (a point field or a constant), a type and, for a constant, its value, with five argument rows showing at once. The frame form's datagram warning shows in the status bar.
- **The Particles simulation.** The device now moves its points: Drift (a smooth random walk that gathers round the centre within its Spread), Bounce (straight lines at the heading spread), Orbit (a circle round a centre, points spread round it) and Flock (separation, alignment, cohesion and a heading pull, under a speed limit), with Edges that wrap, bounce or clamp, and a Size and Size Spread per point. Points appear and leave as Count and Clear change, growing over Expand In and shrinking over Shrink Out, with one Start and one End each. The simulation steps at a fixed 5 ms of run time and draws from the stream's seeded source, so the same seed and values give the same points whatever the frame rate. It ticks at Rate and, while every point is still, sends at Keep-alive.
- **The stream plays with the transport.** A Particles device sends through its track's routes, to every output the track reaches, with the track's paths. Its points move in the device's own run time, which advances only while the transport plays, the track sends (its Activator is on and no other track is soloed) and the device is on. On Stop the points hold where they are: what was already due still goes, after the track's delay, and Play carries on from there. Muting the track, soloing another or turning the device off freezes the points too, but drops what was waiting to go, all but the End of a point that had already left; turning it back on resumes at the next tick. A positive Track Delay or output latency shifts the stream later, as it does clips; a negative one is ignored for a stream, so it sends on time rather than early. Deleting the device or its track, or loading another set, sends each point's End message once, after everything already due, through the routes as they stood. It does so even while the device is off or the track is muted, soloed out or in a muted group: the points stay frozen until then, and their End messages are all that goes. Editing the message form sends what was already made under the old form to the addresses it was made for, and only messages of the new form after that, so no message reaches an address it wasn't made for; a path edit reaches the very next packet. While the track is muted (or soloed out, or in a muted group) or the device off, such an edit sends only the old form's End messages. Muting the track soon after an edit or a deletion, or turning the device off soon after an edit, stops everything still on its way from the old form or the deleted device except its End messages.
- **Budget and Bundle apply to the stream.** Under an output's Budget, each tick's values go all together or not at all, only while the Budget has room, and never while one of your parameter changes is waiting for room, so a busy stream can't hold your changes back; skipped values are counted, and a later tick carries the newer positions anyway. Start and End messages always go. With Bundle on, a tick's values and its events go in separate bundles of at most 1472 bytes. Clip events, frames and jumps keep their timing beside a stream: as measured on 2026-12-03 with 64 points at 60 Hz, none was later than without it, and each tick's first packet left within 0.63 ms of its time.
- **Faults and stalls show in the status bar.** A generator that fails stops alone, with the error "generator failed and stopped; change one of its settings or reload the set to restart it"; the other devices and the clips carry on. A stream that falls silent for over a second while it should be sending says "generator stalled; its stream has stopped". A generator that falls behind, emits too many messages or arguments, a number that isn't finite or to an output it doesn't declare, or fills its queue, gets one warning of each kind per set, and what it lost is dropped and counted.
- **The View cell draws the points.** A display of the room to scale (x grows to the right and y downwards): a disc for each point as wide as its size with a dot at its centre, and a cross and ring for Centre and Spread (in Orbit, the orbit's own centre and radius) that move as you drag the sliders. The points draw in the value colour while they move and dim while they stand still, and a word in the cell's title strip says why: Faulted (the generator failed), Off (the device is off), Muted (the track is off, or another is soloed), Held (the transport is stopped, or has not played yet) or Cleared (Clear is on). A face opened on a stopped set shows its points held. The display shows the points the device is computing, which a receiver may not have got (an unresolved route, or an output over its Budget); the count lines, the Monitor and the status bar say what went out. It redraws only when the points or a guide change.
- **A dense stream stays readable.** The Monitor and the meter popup name a generator's messages by its device and the output they come from ("Particles · Update"), and a click on one finds the device. A Monitor row's rate no longer stops at 1,024 a second: 64 points at 60 Hz (3,840 a second) reads as 3,840. Under Raster and scope, a strip that sends thousands of messages a second now draws the whole two seconds, where it held only the last 130 milliseconds or so; it keeps the newest mark of each row and kind in each 1/64 of a second, which is as fine as the box can show. The Particles device's View cell counts, always, without expanding the device: ticks that ran late, value messages skipped (a newer tick was ready, or the output's Budget had no room), renders that overran, and messages lost because an output could not keep up, with "Faulted: silent" if its generator failed. The counts only grow, from when the set opened or the device was added (editing the device doesn't reset them). It shows dashes while no stream runs, and counts over 999 read as 1.2k or 3.4M. Errors and notices still appear only in the status bar.
- **Inspect a Monitor message.** A right-click on a line of the Monitor's table or log opens a small panel beside it with that message whole: its address, the time it was sent, how many arguments it has, and each argument numbered with its type and value, scrolling when there are more than fit (a 64-point frame has 193). It holds the message it was opened on while the Monitor runs on, and Copy message puts the text on the clipboard. The Monitor's face keeps its width.
- **The chain keeps its place when you click a source.** A click on a Monitor row, or on a row of a meter popup, that finds a device in the chain already shown leaves the chain's scroll alone while that device is in view, and scrolls only as far as needed to bring it into view when it isn't. Go to Device, and a source in another track's chain, scroll to the device as before.
- **Dragging a device scrolls the chain.** While a device from the Browser, or one already in the chain, is dragged near the left or right edge of the Detail View's chain, the chain scrolls that way, faster the nearer the pointer is to the edge, and stops at the ends; the drop lands where the pointer is in the scrolled chain.
- **The Detail View arrow sits with its previews.** The arrow that shows and hides the Detail View now sits at the right of the status bar just after the clip and device thumbnails, so the three Detail View controls are together, with the strip properties button after them.
- **Two Particles example sets.** `examples/particles-small-groups.ron` walks the device through its four modes with 1, 2, 3 and 4 points, then steps Count from 1 to 4 and back; `examples/particles-large-groups.ron` walks them with 16 points, then 64. Launch scene 1 and follow actions do the rest: for each mode a start clip (the points expand in), a 4-bar mode clip and a stop clip (they shrink out and end). Clear is on while no clip plays, so nothing is sent then. A clip's envelopes keep their last values when it stops, so stopping a clip some other way (its track's Stop button, Stop All) leaves the points moving: end them with a stop clip or Clear.
- **Format 16.** A set from format 15 or earlier opens unchanged. Saving writes format 16, which older builds cannot open, so keep a copy of a set you may want to open with one.

## v3.13.0 (2026-12-02) — format 15

The strips lose their Volume slider, and tracks lose the Mixer device that held the volume; in its place every strip has a meter of the OSC it sends, in three kinds, with a right-click popup that lists each address and what sent it. A click on a source in the popup or the Monitor finds it in the Detail View. Track Delay moves onto the strip as its own row, as Live 12 draws it, and becomes the one place a delay is edited. Two small thumbnails at the right of the status bar switch the Detail View between a clip and its track's devices.

- **The Volume slider and the Mixer device are gone.** A strip keeps its Activator, Solo and a read-only meter that fills with OSC activity. The Detail View's chain ends with its last device, with no Mixer panel after it. Map Mode and the Envelopes chooser no longer list a Volume.
- **The meter sits above Activator and Solo.** The Mixer row of every strip (clip tracks, Groups, Outputs and Main) has one meter box across its top, the width of the strip's fields, and under it the Activator and Solo as two equal buttons side by side. The row and the columns keep their sizes. Solo has the Activator's dark edge and lights its edge under the pointer, as the Activator does. Main has the meter alone.
- **The meter shows how fast a strip sends.** It reads the rate of OSC messages on a logarithmic scale from half a message a second at the bottom to 500 at the top. A bright bar follows the average over about a second. A dim column behind it jumps on every message and falls back over a second or so, and a thin line holds the highest recent mark for a second and a half. A steady stream fills the column solid; separate hits leave a tall dim column over a short bar. Outputs and Main add a small yellow tick at their Budget while it is on, so you can see how close a stream runs to it. The meter now counts every message a strip sends, where before it showed only that something had been sent in the last third of a second; the tracks, Groups, Outputs and Main all draw it. Nothing redraws faster than the idle poll while every meter is still. A strip that appears with a long history, such as a new Group around busy tracks, starts at the rate it is sending now and doesn't spike.
- **The meter shows its strip's state.** A strip that sends nowhere (its route ends at a Main with no host, or at an Output that is off or whose address doesn't resolve) draws its meter in grey, with a thin grey floor so an empty one still reads. A new Group goes to Main, so on a set whose Main has no host it now says so instead of staying silent. A yellow mark in the meter's top right corner means an Output the strip sends to is over its budget and deferring sends. A red-orange mark means a send was dropped as too late; it stays until you click that meter, and hovering doesn't clear it. Moving a track into or out of a Group doesn't set the Group's mark or hide a later drop. A strip switched off, or soloed out, goes dark with no marks. Outputs and Main show the same states. The Throughput row now marks deferring in the same yellow instead of orange. The meter never takes keyboard focus.
- **The meter's kind is a setting.** The Settings pane has a new Display tab, after MIDI, with one choice, Meter. It offers Peak and flow, Address bands and Raster and scope. The choice applies to every strip's meter at once and is kept on this computer, not in the set, so changing it never marks the set as changed and a new set starts with the same choice. It is saved in `config.ron` in a new `display` section. While the choice is the default the file is written as before (version 1, no `display` section), so an older qtable still reads it; once you choose another kind the file is written as version 2, which an older qtable refuses and leaves untouched, as it does any newer file. Settings error messages now say "settings" rather than "MIDI settings".
- **Address bands is a second kind of meter.** Choose it in Settings, Display, Meter, and every strip's meter becomes a small spectrum: one band for each address the strip sends, left to right in address order, so related addresses sit together. A band rises with how fast its address sends, on the same logarithmic scale as Peak and flow, in the same colours and states. A segmented band is an event (a hit, a cue), and a solid one is a parameter (a value that keeps changing), so a single hit reads as a stack of ticks and a stream as a solid bar. Under each band is a short foot that stays lit for four seconds after its address sends and fades to a faint mark after that, so an address that sends rarely, a cue once every few bars, is still there between sends. A strip shows up to 16 addresses; any others are added together into one lighter band at the right, "other". An address that comes back into the 16, or one folded into "other", draws at its recent rate, not as a burst of its whole history. Outputs and Main show every address that reaches them, within the same limit. The box and the fault cell keep their places: the bands never rise into the corner the cell takes. Switching to Address bands starts each strip's bands afresh, so an address appears when it next sends. Nothing redraws faster than the idle poll once every band is still and every foot has faded.
- **Raster and scope is a third kind of meter.** Choose it in Settings, Display, Meter, and every strip's meter shows the last two seconds of what it sent, with the newest at the right edge and two seconds ago at the left. Each address has its own row, top to bottom in the same order as Address bands, up to 16 rows and an "other" row for the rest (shown in a lighter shade). An event (a hit, a cue) draws a tick across its row; a parameter draws a dot at the height of its value, with a dim line holding the value until the next dot, so a ramp reads as a ramp and a steady value as a flat line. A parameter's numbers have no shared scale, so each row scales to the lowest and highest values its address has sent since it was last quiet for two seconds. Outputs and Main draw one row for each address that reaches them, within the same limit, and a busy one is thinned so it still spans the whole two seconds. The rows keep clear of the fault cell's corner and the states read as in the other kinds. Nothing redraws faster than the idle poll once the last mark has left the window. Switching to Raster and scope starts each strip afresh, so a row appears when its address next sends.
- **Right-click a meter for details.** A right-click on any strip's meter opens a small popup beside the pointer; a click outside or Escape closes it, a left click still only clears the dropped mark, and hovering does nothing. Under Address bands, right-click a band to see that address alone: whether it sends events or parameters, its rate over the last second, how long ago it last sent, how many it has sent, and the arguments of its latest message. An address too long for the popup is shortened in the middle, keeping its first and last parts. The folded "other" band says what it folds in. The band's popup also shows the type tag of its latest message. Under Peak and flow and Raster and scope, or beside the bands, the popup gives an overview of the strip like a small monitor: its name, one line with its state and how many events and parameter sends it makes a second, and a table with one row for each address (up to 16, then "other"): the address, the type tag of its latest message (such as `,iif`), event or param, its rate, and the first number of its latest message. Long addresses are cut in the middle so the last part still shows. Under Peak and flow, which keeps no addresses, the table lists what the strip has sent since the popup opened; nothing extra is kept while no popup is open.
- **The popup and the Monitor say what sent each message.** The meter popup's table has a SOURCE column, and a single address's popup has a Source row: "Dial cutoff" for a Target control (its kind and the parameter's name as the device shows it; "XY" for a two-argument parameter), "Bang hit" for an event pressed by hand, "clip 3" (or "clip" and the clip's name) for a clip's event, and the Output's name for the Output's own send. On an Output, Main or Group the track comes first: "6 Pad · Dial cutoff". A source that has been deleted since it sent reads "gone". The popup widens only as far as its longest name needs, and a name too long is cut at its end. The Monitor's table and log gain the same Source column, which replaces the log's old Track column, and the Monitor's face is wider to hold it. Nothing is added to what the scheduler does for each message beyond a small id.
- **Click a source to find it.** A left click on a row of the meter popup's table, or on a row or line of the Monitor, selects the track that sent and shows what sent: a clip opens in the Detail View's Clip tab, and a Target's parameter or bang opens its device in the Track tab, scrolled into view, with that control picked out by the selection it already has when you click it there. The Session View doesn't scroll. The popup closes; the Monitor stays open, although the Detail View then shows the track you went to. A row whose source has been deleted ("gone"), the folded "other" row and an Output's own send do nothing, and a row that can be clicked shows a pointer cursor in the Monitor and the usual hover in the popup.
- **Track Delay is a strip row.** Below the Mixer row, every strip (clip tracks, Groups, Outputs and Main) has a "Track Delay" label over a number field with "ms" beside it. There is no Keep Latency button. On an Output the field edits that receiver's latency, which the Output's Detail View called "Latency (ms)"; on Main it edits Main's delay, which every track's delay includes. Drag it like any number field; double-click returns it to 0.
- **Track Delay is a Mixer Sections entry.** The menu at the bottom right lists Track Delay between Mixer and Throughput and shows or hides the row. In a short window it hides first, before Output, Path and Throughput (the Mixer row still never hides).
- **One home for delay.** The Detail View's Track tab and the Output and Main stage settings no longer have a delay field: the strip row replaces them. Frame Rate, Budget, Refresh and Bundle stay where they were.
- **A clip and a device thumbnail at the right of the status bar.** As in Live, two small views sit beside the Detail View toggle, with the name of the track whose devices show. Click the first to show the clip in the Detail View, the second to show the track's devices; either opens the Detail View if it was closed. The selection stays where it is, so a clip and its track's devices are one click apart in both directions, where before the only way to the devices was to click the track's header, which deselected the clip. An orange frame marks the view showing, and neither is lit while the Detail View is closed. Clicking a track's header leaves the clip thumbnail blank. A selected scene shows on the clip side and the device side shows Main's chain. An Output or Main has no clips, so its clip thumbnail is hatched and does nothing. The status message gets about 115 px less room. Everything that selects still chooses the view as before, and each view keeps its height. The clip thumbnail draws the clip's hits as ticks along its top (a row for each event lane, two at most), its envelopes beneath in red, a 2 px edge in the clip's colour and the playhead while it plays; with no clip it is a bare well with bar lines, and for a scene it shows that scene's row of clips. The device thumbnail draws one block for each device, as wide in proportion as the real one (a lone device keeps a device's proportions instead of stretching across the well), a body lighter than the well under a lighter title edge, an orange dot while the device is on (faded when it is off), a blue top edge on the selected device, columns for a Target and rows for a Monitor, and a dashed outline when there are no devices. Both redraw only when what they show changes.
- **The macOS app opens.** In the v3.12.0 zip only the binary inside `qtable.app` was signed, so macOS called a downloaded copy damaged and wouldn't open it. The app is now signed as a whole (ad hoc, not notarised), so it opens after the one Privacy & Security step the bare binaries need. The zip also holds a link to Applications to drag the app onto, and README.txt gives the first-launch steps.
- **Format 15.** A set from format 14 or earlier opens without its Mixer volume, the volume's output settings, the envelope lanes that automated Volume and the remote mappings that drove it. Everything else in the set is unchanged. Saving writes format 15, which older builds cannot open, so keep a copy of a set you may want to open with one.

## v3.12.0 (2026-11-19) — format 12

The first public release. qtable is now free software under the GNU GPL, version 3 or any later version, with its source on GitHub. This release adds an application icon and a macOS app bundle, makes set loading strict about fields it doesn't know, moves the per-machine settings to a versioned file, and settles the command line's words. The project file is unchanged (format 12): v3.11 opens everything v3.12 saves.

- **Licence.** qtable is licensed GPL-3.0-or-later (`LICENSE`). `THIRD_PARTY_NOTICES.md` lists the libraries built into the binaries and the icon's artwork, with their licences, and ships in the zip.
- **An icon and a macOS app.** The icon is a satellite in front of a rainbow, from Google's Noto Color Emoji (Apache-2.0). The zip now holds `qtable.app`, the application with its icon in the Dock and Finder, beside the bare `qtable-gui` and `qtable`. On Linux the window carries the icon, and a desktop file is included in the source.
- **The zip carries the example sets,** in `examples/`, so they open without the source, along with `CHANGELOG.md`.
- **Unknown fields in a set now stop it loading,** with the field named, instead of being dropped silently. A set written by a newer qtable is refused, not half-read.
- **The example sets use format 12,** with named devices, events and arguments.
- **Per-machine settings move to a versioned `config.ron`,** with one section per kind of input. A file from a newer qtable is refused and left as it is. The old `settings.ron` is read once and never changed.
- **The grid's progress mark follows the loop** for clips with an offset loop or an intro before the loop.
- **⌘S and ⌘, no longer clear an unrelated message** in the status bar.
- **The command line.**
  - `start-transport` and `stop-transport` are the transport words; `play` and `halt` still work. A bare `stop` stays an error, since `stop <track>` stops a track. `stop-all`, `quantisation` and `follow-actions` keep their short forms.
  - `qtable --version` and `qtable --help`.
  - When its input is piped, it prints no prompt, and the banner goes to stderr, so stdout holds only command output.
  - It exits with status 1 after any failed command.
- **Transport labels.** Map Mode names the transport controls' location "Transport", and the Control Bar's position field is titled "Transport Position".
- **The layout switches are gone from the release build** (`--collapse-detail` and its kin now report an unknown option). Release builds carry no capture or test hooks; the environment variables qtable still reads are listed in `docs/environment.md`.

## v3.11.0 (2026-11-18) — format 12

Point release: the clip editor. Right-click menus on points, empty lane space, time selections and hits; Insert Shape and Simplify Envelope; zoom on the time ruler; Draw Mode beside Key; and Scene Select at the ends of the list. The project file is unchanged (format 12): shapes write ordinary envelope points, Simplify removes points, and zoom never leaves the window, so v3.10.0 opens everything v3.11 saves and v3.11 opens every older set unchanged.

- **Context menus in the clip editor, by what you click.** A right-click first settles the selection as a left click would, then opens the menu for what is under the pointer. Rows that do not apply are left out, not dimmed; only a row that applies but has nothing to act on yet dims (Paste with an empty clipboard, Clear Envelope with no envelope, Simplify with fewer than three points).
  - **A point** (Envelopes and Overview): Copy, Paste, Delete | Clear Envelope | Draw Mode | Insert Shape | Go to Device. An unselected point is picked alone, so its Position, Value and Curve show in the footer; one of several picked points keeps them all.
  - **Empty lane space:** Paste | Clear Envelope | Draw Mode | Insert Shape, Simplify Envelope | Go to Device. The right-click also puts the insert marker on the nearest grid line, where a left click would (hold ⌘, or Ctrl off the Mac, for the exact tick).
  - **A time selection** (right-click inside it): Cut, Copy, Paste, Duplicate, Delete, then the envelope rows above.
  - **An event hit, and empty space or a time selection on an event row:** the editing rows that apply, then Draw Mode and Go to Device.
  - A choice or switch lane has no shape rows. The ruler, the value scale and the lane headers open no content menu; a header keeps its own. Up, Down, Enter and Escape work in every menu.
- **Insert Shape: Sine, Triangle, Saw Down, Saw Up, Square, Ramp In and Ramp Out**, each with an icon. From a time selection a shape fills the selection on every selected lane that holds a number; from a point or from empty space it fills one grid step (the Grid dropdown's value, or 1/16 with Grid Off) starting at the point or the insert marker. Each is one undo step, on however many lanes. The curve outside the shape stays where it was, joined by a vertical step at each end, so a saw's edge and a square's sides come from the join. The two ramps run from the bottom to the value the line has after the selection (Ramp In) or from the value before it to the bottom (Ramp Out), with no jump at the linked end. On an argument with no envelope, the shape starts one and the rest of the clip keeps the argument's stored value, as in Live. A shape from a point leaves the point where it is, so the line steps from the point's value to the shape's first value. A shape shorter than 16 ticks, or a grid step too close to the clip's end, is refused with a note in the status bar.
- **Simplify Envelope** removes points a straight line makes unnecessary. With a time selection it thins the points strictly inside it on every selected envelope lane; without one it thins the whole envelope of the lane you clicked. It keeps each lane's first and last points, both points of a jump, and both ends of a curved segment, so it never adds a point or changes a curve; a point goes when it lies within the argument's Threshold, or 1 % of its range if larger, of the line between its kept neighbours. On a choice or switch lane it removes only points that repeat the value already held. The status bar reads "Simplified 42 points to 9", or "Nothing to simplify". One undo step. Like Live's, it leaves a dense hand-drawn zigzag as it is: no point of one lies that close to the line between its neighbours.
- **Zoom.** The ruler above the loop brace takes a magnifier cursor. Drag down to zoom in about the time you pressed (one doubling for every 50 px), up to zoom out, and sideways to scroll. Double-click zooms to the time selection, and again to the whole clip. ⌘-scroll (Ctrl off the Mac) zooms about the pointer, scrolling up zooming in; a sideways scroll, or Shift with a vertical one, moves the window; a plain vertical scroll still scrolls the Overview's lane list. Escape during a ruler drag puts the window back, and a right-click ends the drag where it is and opens no menu. The window never goes wider than the clip or narrower than a sixteenth note, and a Start or End flag keeps its own drag. Ruler labels step from bars to beats to sixteenths as you zoom in. Each clip keeps its own zoom while the set stays open, Events, Envelopes and Overview share it, and zooming is never an undo step.
- **The bar-number row of the ruler zooms, and no longer sets the insert marker.** The insert strip below the brace still does.
- **Draw Mode sits beside Key.** The pencil moves to the right-hand group of the Control Bar, immediately left of KEY, as in Live. Every content menu carries a Draw Mode row with B in the shortcut column, ticked while the mode is on; choosing it turns the mode off and closes the menu.
- **Scene Select drops the fraction it owes at the first and last scene.** An encoder mapped to Scene Select at 25 % that spins past the last scene and turns back moves the selection on the usual count of clicks (four at 25 %), as an Int or a choice does. This replaces the v3.10 known limit.
- **Opening a menu keeps the window's scroll positions.** Opening a menu, a dropdown, a chooser or the Settings pane no longer resets a scrolled list behind it to the top (the Overview's lane list jumped to its first lane on a right-click). A device dragged out of the Browser may still do this; it has not been checked.
- **The ruler stays at the top of Events and the Overview.** Scrolling a long list of lanes leaves the bar numbers, loop brace, insert strip and Start and End flags in place, as in Live, so zoom and the flags stay in reach at any scroll position. A plain vertical scroll over the ruler itself does nothing; scroll over the lanes.
- **The point menu's value tooltip stays out of the menu.** No value readout shows while a content menu is open.
- **Known limits.**
  - No zoom keys (+, −, Z, X), no Follow (the playhead can leave a zoomed window and nothing scrolls after it), no pinch, no scrollbar or overview strip, and no scrolling at the window's edge during a drag.
  - No shapes on choice and switch lanes. Insert Shape, Simplify Envelope and Clear Envelope do not appear on event rows.
  - Undo and redo name every one of these edits "Edit Lane".
  - Unlinked rows in the Overview are drawn coarsely at deep zoom.
  - Simplify on a time selection can reshape the line a little just outside the selection, within its tolerance.

## v3.10.0 (2026-11-17) — format 12

Point release: MIDI mapping. A mapping inspector under the list, Latch and Gate for notes and keys, encoder sensitivity, Value Scaling takeover, and mappable event arguments. The project file moves to **format 12**; v3.9.0 cannot open sets v3.10 saves, and v3.10 opens every older set unchanged.

- **A mapping inspector.** Map Mode's list keeps Live's identifying columns (Ch, Note/Control, Path, Name) and is titled "MIDI Mappings" or "Key Mappings", so it fits the Browser at its default width. Select a row (click it, click its control, or press Up and Down in the list, which scrolls to keep it in view) and edit it in a panel pinned under the list: Mode, Takeover and Sensitivity, then Invert, Min and Max. Only the settings that apply to that source and control show; one that applies but not in the chosen mode stays in place, dimmed, and keeps its value. Min and Max have left the row.
- **Latch and Gate for notes and keys.** Latch is what notes and keys have always done: a press flips a switch or sends a number to Max (or Min when it is already at Max). **Gate** follows the pad or key: down goes to Max (On), up goes to Min (Off). It works on switches, numbers, choices, the Activator and event arguments; triggers have no state to hold, so they offer no Gate. A stray release or a repeated press changes nothing. Existing note and key mappings stay Latch.
- **Invert.** An Invert button swaps Min and Max, as Live's context command does. For a switch under Gate it reverses On and Off.
- **Encoder sensitivity.** A relative (endless encoder) mapping has a Sensitivity from 1 % to 1000 %. At 100 % a click moves exactly what it moved in v3.9: a Float by 1/256 of its Min–Max span, an Int, a choice or Scene Select by one unit. A Float step scales with the setting; an Int, choice or Scene Select carries the fraction between clicks, so at 25 % four clicks make one step and at 250 % clicks alternate between two and three. A fraction that could only be paid beyond Min or Max is dropped at the end, so spinning past an end and turning back moves the value on the usual count of clicks (four at 25 %); away from an end, a click back still cancels what the clicks forward owed.
- **Value Scaling takeover**, beside None and Pick-Up, for absolute CCs and pitch bend. When the control and the hardware disagree, the value moves towards the hardware in proportion to the travel left, so there is no jump when you first touch the knob and both reach an end together; once they meet, the value follows the control one to one. Min, Max and Invert apply as they do for None. A choice or a switch has nothing in between to converge through, so it acts as Pick-Up. The curve is a proportional rule from Live's description of the mode, not a measurement of Live.
- **Event arguments map.** A mapped control sets an event argument's value on the Target face and sends nothing; the event's own Bang (itself mappable) sends the value. A Float or Int with no range learns 0–1 or 0–127, editable in the inspector. The rows read "<event> <argument>". A parameter with several arguments now names each row "<parameter> <argument>" ("Position x"), which renames rows that read "x" before.
- **Takeover no longer applies to the Activator**, whose Min and Max are an input window, not an output range. A stored Pick-Up on one is ignored, so the mapping follows the control directly. Takeover is also ignored on Scene Select and on triggers, as it was in effect before.
- **Format 12.** Gate, Value Scaling, sensitivity and event-argument mappings are the only additions, and each is written only when used. A set saved by v3.10 with none of them differs from its format-11 save by the version line alone. An older reader refuses a format-12 file by version.
- **The mapping list stays inside its frame.** The title strips and the selected row no longer paint over the 1 px stroke around the Browser in Map Mode, at any width; the inspector below it sits inside the stroke too.
- **Known limits.**
  - A Gate held when Map Mode is switched on, or whose release is lost with its port, stays at Max until the next press and release.
  - Each Gate press and release is its own undo step, so a long performance fills the 200 steps sooner.
  - An encoder mapped to Scene Select keeps the fraction it still owes when you spin past the first or last scene, so at 25 % reversing there takes up to 3 extra clicks before the selection moves.
  - Value Scaling's curve has not been compared with Live's.
  - A file stamped format 11 that holds format-12 spellings (Gate, Value Scaling, a sensitivity, an event argument) loads, though v3.9.0 would refuse it.
  - A three-line Path in the inspector, from a very long track and device name at the default Browser width, is clipped at the bottom of the panel.
  - Not built: controller feedback (LEDs, motor faders), 14-bit CC, NRPN, note ranges, pitch bend beyond what exists.

## v3.9.0 (2026-11-15) — format 11

Point release: Shortcuts. Space plays and stops, ⌘S and ⇧⌘S save, ⌘, opens Settings, and shortcuts work from inside a field; open menus take the keyboard. The project file is unchanged (format 11), and v3.8.0 opens everything v3.9.0 saves. Accepted on 2026-11-15 after two tour rounds and their fixes.

- **Space starts and stops the transport**, when nothing else has taken the key. A text field that has the keyboard types the space, and so does a value you have typed but not yet entered. An open route list still uses Space to pick a row. A held Space, and Space with Shift, Alt or Cmd, do nothing. Key Map Mode never maps Space.
- **⌘S saves and ⇧⌘S opens Save As** (Ctrl-S and Ctrl-Shift-S off the Mac), wherever the focus is. Typing in a field is entered first, as a click elsewhere would enter it, and each entry is an undo step of its own.
- **A rejected value blocks saving.** If the engine refuses what you typed (a tempo of "fast", a name the engine refuses), the status bar shows the error and nothing saves, so the file never disagrees with the screen. The refused field stays as a draft, so every further ⌘S or ⇧⌘S refuses too until Escape drops it. This holds while a scheduler failure is showing in the status bar.
- **⌘, opens Settings** (Ctrl-, off the Mac). Pressed again, the pane stays open; the Settings button still toggles. Typing is entered first; a rejected value reverts to what the field held before, and Settings opens.
- **Shortcuts work from inside a field.** ⌘- and Ctrl-keys no longer type their letter into a text field (⌘A, ⌘C, ⌘V, ⌘X and undo still work there). After ⌘S, ⇧⌘S or ⌘, the field lets go of the keyboard, so Space plays. Enter does the same once the value is accepted; a rejected value keeps the keyboard in the field so you can put it right.
- **Menus take the keyboard.** While a right-click menu, the Sections menu or a lane chooser is open, Up and Down move the highlight, Enter chooses, Escape closes, and other plain keys, Space among them, do nothing behind it. ⌘-shortcuts still work.
- **The device Activator's focus outline is round.**
- **Release tool.** `tools/release.sh prepare vX.Y.Z` checks the tree, the version files and the CHANGELOG section, runs `./check.sh`, then commits and makes an annotated tag that records the check and the tested tree. `verify <tag>` runs the same checks without building. `build`, `package` and `publish` refuse a tag without that record (`--unrecorded` accepts tags made by hand, as v3.8.0 and earlier were), release notes now refuse a missing CHANGELOG section, and `publish` compares the tag with the one on origin before it builds (docs/releasing.md).
- **Known limits.** Ctrl-S, Ctrl-Shift-S and Ctrl-, have not been tried on Linux. Space still reaches the transport while the Settings pane is open, and iced's own drop-down lists (Quantisation, MIDI port) have no keyboard control.

## v3.8.0 (2026-11-12) — format 11

Point release: Undo. ⌘Z and ⇧⌘Z (Ctrl-Z, Ctrl-Shift-Z and Ctrl-Y off the Mac). The project file is unchanged (format 11), and v3.7.0 opens everything v3.8.0 saves. Accepted on 2026-11-12 after four tour rounds and their fixes.

- **Undo and redo.** One history per set, owned by the engine, so the GUI and mapped controllers share it. It keeps 200 steps; saving keeps it, opening or creating a set clears it. Everything saved in the set is undoable (tracks, clips, hits, envelopes, devices, Targets, values, routes, tempo and the rest), except a group's fold and a device's expanded flag, which an undo leaves as they are. Playback, selection, scroll and settings never enter the history. The status bar names each step ("Undo: Rename Clip").
- **What makes a step.** One thing you do makes one: a whole fader, dial or number-box drag (a Target value, a track's Delay), a held arrow key, a typed value and its Enter. Typing a name and then clicking elsewhere makes two. A mapped controller's moves of one control join one step until something else makes a step, as in Live (2026-11-11); two controls moved in turn make a step for each move, undone newest first (A, B, A, B undoes B, A, B, A), as in Live. A drag that ends where it began leaves no step.
- **Mappings stay outside the history**, as in Live (tour round 2). Mapping or unmapping a control makes no step, and an undo or redo leaves the mappings as they are. A mapping still marks the set unsaved. A mapping that goes with its control comes back with it: delete a mapped track and ⌘Z, and the knob drives it again (tour round 3).
- **During playback.** The transport keeps running. A clip the undo removes stops; a clip it brings back waits to be launched, as in Live 12.1. A changed stored value reaches receivers as a manual change (a playing envelope driving it becomes overridden), and a changed tempo re-times the clock.
- **Unsaved marker.** The title dot follows the content: undo back to the saved state and it clears; redo past it and it returns.
- **Typing.** ⌘Z with unsaved typing in a field drops the typing and undoes one step, as in Live.
- **Cost, as measured on 2026-11-11**: 200 steps added about 15 MB of resident memory on an ordinary set and 125–137 MB on the dense 64-track, 1,025-envelope set, where repeated undo and redo reached about 210 MB in all. In the paired headless run against v3.7.0 on AC power, hits met their send limits in every arm. Under nine-source controller load this build splits value batches per source (about 520 a second against 58), and the slowest jumps completed some 100–150 µs later than v3.7.0's (about 830 against 700 µs); undo and redo at 60 pairs a second added nothing I could distinguish on arm g, and cost about 1 ms a call on the dense set, whose jumps already missed their targets on v3.7.0.
- **Known limits.** Under nine-source controller load the slowest jumps complete about 100–150 µs later than on v3.7.0 (accepted on 2026-11-11). Holding an arrow key while clicking a toggle puts the toggle in the key's step (accepted in tour round 1); a dropped pointer release can merge two clicks. Not undoable yet: a mappable Undo control, `undo` in the CLI, `/qtable/undo` over OSC.

## v3.7.0 (2026-11-08) — format 11

Point release: Session View. Receive-time launch recovery, scene selection and moves, nested groups, multi-track drag and Detail View navigation. Accepted on 2026-11-08 after the completed tour and its six fixes.

- **Receive-time launches.** A quantised launch received before a boundary can recover that boundary when dequeued within **2 ms**, preserving FIFO order and preceding value batches' enqueue-time effect. This addresses v3.6's scheduler-queue boundary loss under controller load: the paired headless measurement on 2026-11-07 recorded 18/18 intended-bar misses before versus 0/18 after in the core loaded runs. Recovered first sends were still roughly 0.7 ms late. This is **no first-send latency guarantee**: already-sent boundary hits cannot be withdrawn, holds can outlast grace, owner stalls and post-boundary value batches can prevent recovery, and mixed unquantised rows fall back as a whole. CC input still uses the continuous wake interval (up to 16.7 ms), including mapped launches. Dense-project timing limits remain.
- **Scenes.** Shift selects a range; Command-click on macOS or Ctrl-click on Linux toggles individual scenes. Delete/Backspace or the scene menu removes the selected rows atomically, keeping at least one scene. Drag selected scene bodies to move their rows together in project order; clips, empty slots and stop flags stay aligned, with one full-width insertion line. Selection survives the move. The horizontal selected-scene row intentionally follows the **last clicked scene** after range/additive selection, unlike Live's initially clicked row (2026-11-07). Repeated scene launches now retain ownership of reused pending clips so Cancel Scene Launch cancels them too, while started clips and later manual launches remain intact.
- **Stop feedback.** A fired empty stop slot flashes its own square while waiting for the quantised stop; the playing triangle stays green until playback stops. Scene launches briefly flash all enabled empty stop squares, including inactive tracks and Group summaries; only destinations with pending stops continue pulsing. Disabled stop cells stay absent. Lower track-stop buttons stay steady.
- **Nested groups.** Groups can contain Groups, with ancestor header bands, independent folds, retained hidden selection and recursive slot/activity summaries. Group launch and Stop reach descendant clip tracks once; ancestor Activator and Solo cover their descendants. Routes and relative paths resolve through the hierarchy. Group Tracks wraps sibling subtrees; move, Ungroup and Delete preserve the forest and prune emptied ancestors. Joining changes only the moved root to Group routing; promotion preserves explicit routes, while inherited routes follow the surviving parent or Main. Copy, Paste and Duplicate carry whole subtrees, hidden members included, with fresh IDs and no copied mappings; surviving controls keep their mappings. Selected Group bands follow their title highlight, and Group Tracks sits immediately above Ungroup Tracks in the menu.
- **Multi-track drag.** Move selected tracks and Group subtrees together in project order, with selected ancestors carrying descendants once. Shift selects a visible range; Command/Ctrl toggles headers. Dragging a selected title retains the set; a plain click collapses it on release. The narrow neutral insertion line begins at the destination depth and continues through the body and mixer. A folded Group's left half inserts before it; its right half inserts as the first child, keeping the fold. Held-edge scrolling reveals horizontal track destinations beside Outputs/Main and vertical scene destinations; preview and drop use the same placement, and pinned headers remain readable while scrolling.
- **Detail View.** Single clicks select while a collapsed panel stays collapsed. Double-click track, Group or Output titles, an existing clip, a scene body or Main's title to reveal the corresponding view. Double-click an empty slot to create a clip and open Clip View. An open panel continues to follow selection; fold buttons keep their folding action.
- **Reorder keys.** Ctrl+Left/Right reorders tracks and Ctrl+Up/Down reorders scenes on the Linux modifier path; macOS keeps Command+Arrow and ignores Ctrl+Arrow. Focused fields retain their keys. Platform-path regressions pass, but native Linux key delivery and desktop interception remain deferred to the dedicated Linux testing pass.
- **Format 11.** Every earlier project (formats 1–10) opens with its track order, IDs, routes, folds and mappings preserved. Saves now support nested groups. A set saved in format 11, including a flat set, cannot be opened by v3.6.0 or earlier. Try development builds on copies (docs/releasing.md).

## v3.6.0 (2026-11-04) — format 10

Point release: Remote control. Map MIDI controllers and computer keys to qtable's controls, as in Live's MIDI and Key Map Modes. Project files move to **format 10**, which stores the mappings. v3.5 and earlier can't open a set once this release saves it. Accepted on 2026-11-04 after three tour rounds.

- **MIDI Map Mode** (⌘M, or MIDI at the top right). Mappable controls show a blue overlay. Click one, then move a knob, press a pad or bend the wheel to map it. The overlays label each mapped control with its source. Controls don't operate while Map Mode is on.
  - **What maps:** Mixer Volume, Pan, Activator and Solo; every numeric Target argument; event bangs; tempo and the transport buttons; whole clip and group slots; scene launch buttons; track stop buttons; and track headers, which select the track.
  - **The scene strip** under Main appears in Map Mode. It holds Scene Launch (launches the highlighted scene and moves the highlight down one), Cancel Scene Launch, Scene Up, Scene Down and Scene Select.
    - Scene Select spans every scene: an absolute CC spreads across them, an encoder steps and stops at the ends, and a note or key wraps.
    - Cancel Scene Launch drops the triggered scene's clips that are still waiting for their quantize points. A playing clip keeps playing and a stopped track stays stopped.
- **Key Map Mode** (⌘K, or KEY). Map any printable character, case kept (`a` and `A` differ), including digits, symbols and punctuation. Named keys and whitespace don't map, and ⌘, ⌥ and ⌃ shortcuts always reach qtable even when their letter is mapped. A focused text or number field keeps its keys.
- **The mapping list** replaces the Browser in Map Mode, filtered to the active mode. It has Live's columns (Ch, Note/Control, Path, Name, Min, Max) plus Takeover and Mode.
  - **Min and Max** fit each control's kind: values, Off/On, enum choices, or the Activator's window. They drag like other number fields.
  - **Mode** is Absolute or one of Live's relative encodings. The relative curve follows Live 12's measured acceleration.
  - **Takeover** is set per mapping: None (the default) or Pick-Up.
  - **One source per mode:** a control holds one MIDI and one key mapping, and learning a new source replaces the old one. One source may drive several controls.
  - **Delete** clears the selected mapping, picked in the list or on its control.
- **Mapped behaviour matches a click.** A mapped launch or empty-slot stop moves the selection to that cell. A CC on a slot fires as it crosses 64. Mapped bangs flash orange. A mapped value overrides that parameter's automation, as a mouse edit does.
- **Settings.** A Settings button after Save As opens a Settings pane. Its MIDI tab lists your input ports, each with a Remote switch remembered on this machine.
  - **Hot-plug:** a controller switched on while qtable runs appears and connects within about a second, and one switched off shows as disconnected.
  - **Top right:** only KEY, MIDI and a bare square that flashes on MIDI input.
- **Number fields drag like Live's.** Press a number field and drag up to increase or down to decrease, Shift for finer; a click still selects the value for typing. Every Number field gets it, including the Map Mode list's Min and Max. Double-click returns a field to its default where it has one (now also point Value and Curve, Target stage settings, and track Delay and Latency).
- **Engine.** Remote input is a client of the same command layer as the GUI (new `qtable-remote` crate, depending only on the engine and `midir`). Input is bounded and ordered, and several parameter writes from one controller pass reach the engine as one batch.
- **Known limits** (accepted on 2026-11-03):
  - **Boundary launches:** with knobs moving, a mapped launch arriving within about a millisecond before a quantisation boundary can take the next boundary instead.
  - **Dense projects:** sets with hundreds of envelopes exceed the timing targets with or without controller input.
  - Up to 8,000 CC/s with 320 mappings, v3.3's reference workload met its send targets.

## v3.5.0 (2026-11-03) — format 9

Point release: Groundwork and polish. Live's segmented time fields, Go to Device in lane menus, a regrouped Target argument inspector that shows only what applies, a steady clip-editor footer, one menu kind for every popup list, and engine groundwork for v3.6 Remote control. Project files are unchanged (format 9). Accepted on 2026-11-03 after two tour rounds.

- **Segmented time fields.** Every bars.beats.sixteenths field (clip Start, End, Position, Length and unlinked Follow Time; the Envelopes region fields; point Position; Scene Follow Action Time) works like Live's. Click a segment to select it, type to replace only that segment, press Up/Down to nudge it with carry into the next bar or beat, drag vertically to change it, and press Left/Right to move between segments. Paste or Select All still takes a whole value. Blank parts read as zero (as 1 in a position), so `5.` and `5.2.` are accepted. A length or time at its floor stays put rather than stepping to zero. This fixes the Length field bug found on the v3.4.1 tour.
- **Go to Device** in the right-click menus of event rows and hits (Events and Overview) and of envelope rows. It opens the Track tab and reveals the event, the parameter or the Mixer's Volume on its device.
- **The Target argument inspector** is regrouped in three: Name | Type and Default | Control; then Range | Min | Max on one row; then Send, with Threshold. `+` follows the last argument tab. It shows only what applies to the chosen kind: Range, Min, Max and Threshold appear only for a Float or Int with a Slider, Dial or Number box, and Every Frame shows Threshold disabled. A String Enum option hides its Value, since a String sends its Label.
- **Threshold applies only where it can.** The scheduler ignores a stored Threshold on Toggle, Enum, Text, Bool and String arguments. The value stays in the file and takes effect again if the argument returns to a continuous control.
- **A steady clip-editor footer.** The footer under Events, Envelopes and Overview keeps one height across selections, reserving room for the clip's tallest hit, so the editor above no longer jumps. The hit inspector drops its path field (an event's path is edited on its Target device), wraps arguments into columns without scrolling, and lines up "Hit arguments" and Remove hit with the fields.
- **One menu kind.** Context menus, choosers and popup lists share the same ink, rows, hover and checks. A menu near a window edge opens on the side with room instead of clamping, and long lists scroll at a capped height.
- **Short windows.** As the window gets shorter, the Output, Path and Throughput strips hide in that order (Mixer never), the track header row stays pinned, and the selected scene scrolls into view. The window's minimum size is 480 × 420.
- **Readouts and rules.** Readouts use the value font throughout; long lane names end in `…` where they run out of room; group rules in Output Detail, the Clip panel and the Target editor use the device rules' dark groove; the strip host/port box uses the recessed field face.
- **The Mixer fader** shows Live's corner brackets around the handle, meter and scale when focused.
- **Engine groundwork for v3.6.** The scheduler has one send-and-report path. Parameter value updates apply only the named values (23–31× less command work in the bundled measurement, as of 2026-11-02). The engine decides route toggles across a selection of tracks, and output destination and track delay are their own small edits.

## v3.4.1 (2026-11-02) — format 9

Clip view tabs: the clip editor borrows Live's Notes / Envelopes / MPE tabs as Events / Envelopes / Overview, with lanes that come from the track's devices. Project files are unchanged (format 9).

- **Empty Events and Overview explain themselves.** With nothing to show, Events reads "No events yet. Add one to a Target device on this track." and Overview "No events or envelopes yet. Add events to a Target device, or draw an envelope on the Envelopes tab."
- **Envelopes fill the tab.** The Envelopes tab's left column (argument name, device, type and range, Edit in device, automation state and the value now) is gone: the envelope editor spans the whole tab, ruler included, with only a narrow value scale at its left, as in Live. The Device and Control chooser faces carry Live's red automation dot when the device or control has an envelope in the clip; Control's turns grey once a manual change overrides it, as the curve does.
- **Event rows come from the track.** Events and Overview show every event defined by the track's Target devices, in device and definition order, even with no lane or hits in this clip. Double-click or draw on any row to add hits. Overview follows these rows with the clip's envelopes. Generated event rows cannot be removed or reordered from the clip; hit editing and hit menus remain available.
- **Less clip-editor clutter.** Removed + Lane, Remove lane and Edit in device from the clip toolbar and inspectors, along with lane how-to hints. Devices define the available lanes. Linked envelopes show only Device, Control and Linked; Unlinked reveals Loop, Start, End, Position and Length.
- **Envelope controls below the lane.** Envelopes' Device and Control choosers now lead one bottom bar, followed by Linked/Unlinked and, only while Unlinked, Loop, Start, End, Position and Length, as in Live. The bar scrolls sideways in a narrow Detail View. The selected point's inspector sits below it, in the same footer used by the Events and Overview inspectors; tabs and Grid stay above the lane.
- **Clip view tabs.** The clip editor has Live's tab bar, as **Events | Envelopes | Overview** (Live's Notes | Envelopes | MPE), at its top left. **Overview**, where every clip opens, is the view of event and envelope lanes together. **Envelopes** is the one-lane view with its Device and Control choosers; opened without a pick, it shows the clip's first envelope, else the first control of the track's first device. **Events** shows the track's event definitions as note rows with rectangular hits, using the clip's ruler, markers and loop brace. Selecting a hit shows its inspector; drawing, hit and range editing work as in Overview. Selections and paste in Events affect event hits only. Each clip remembers its tab and its envelope. Info View help for each tab.
- The Device chooser no longer lists *All lanes* (the Overview tab replaces it), and the Control chooser no longer lists events (they belong to the Events tab), so v3.4.0's "clicking an event in the Control chooser adds its lane" is gone.

## v3.4.0 (2026-11-02) — format 9

Point release: Loops and regions. Clip Start and End markers separate from the loop brace, envelopes that unlink and loop on their own, time selections and region edits in the clip editor, Draw Mode, and Live's insert marker and playhead. Accepted on 2026-11-02 after two tour rounds.

- **Clip markers.** A clip has Live's four markers: **Start**, **End**, and a **loop brace** (Position and Length), each independent, so a clip can play an intro into a shorter loop. Set them in the clip box (Start, End, Loop, Position, Length; Set buttons take the playhead, rounded to the global quantisation) or drag the Start/End flags, the brace ends and the brace body on the ruler. Alt-Left/Right moves Start and End together by the grid step. Length always means the brace's length, with Loop on or off. Content outside the markers is kept, as in Live.
- **Loop brace.** Inward triangles mark both ends, resize cursors show on the ends and flags, a move cursor on the body, and the brace fills light blue while dragged. qtable fills the brace with the clip (or lane) colour and keeps the Start/End flags above it, where Live draws a grey outline with the flags below.
- **Unlinked envelopes.** In an envelope's one-lane view, **Linked → Unlinked** gives that lane its own Loop, Start, End, Position and Length, copied from the clip's; relinking keeps the points. An unlinked lane plays its own loop from launch, can be longer than the clip's loop, and runs on across the clip's wraps; with its Loop off it holds its End value while the clip continues. Unlinking while the clip plays keeps the lane's phase. A legato take-over gives an unlinked lane the phase it would have had if launched with the clip, as Live does; a plain launch restarts it at its own Start. In All lanes an unlinked lane shows a broken-chain badge, a read-only projection of its curve and its own playhead; the one-lane view shows its own playhead too. Paste in All lanes skips unlinked envelopes and says so in the status bar.
- **Insert marker and playhead.** A click on the background or the strip under the brace places Live's insert marker (blue triangle; "Insert Mark" in the status bar), separate from the white playhead, which stays where playback stopped. Left/Right move it by the grid step and Home/End jump to Start/End. Paste lands at the insert marker.
- **Time selection and region edits.** Drag across lanes for a time selection; click, Shift-click or ⌘A to pick hits and points. Delete, ⌘C/⌘X/⌘V and ⌘D work on the selection, and Alt-drag copies it. A time range between points copies the curve's shape, adding points at the range edges, so repeated ⌘D builds Live's sawtooth; a curved segment cut by the range keeps its shape to within 3% of its range. Picked points at beat zero delete, cut and move like any other.
- **Draw Mode.** B (hold for momentary) or the pencil switch in the transport. Draw steps on an envelope at the grid, or freehand with ⌘ or with the grid off; draw hits on an event lane, and click a hit to delete it. Shift draws a tenth of the change.
- **Points and segments.** A click on a point selects it and fills Position/Value/Curve; a second click on it, or Delete/Backspace, deletes it. Hovering near a segment (up to 16 pt in the one-lane view, a quarter of the row in All lanes) highlights it and both its points, and a drag moves both.
- **Info View** help for the Start and End markers, the loop brace and its ends, and the envelope line, in both views.
- Clicking an event in the **Control chooser** adds its lane if it has none and selects it in All lanes.
- **Format 9** stores the four clip markers and each envelope's optional own region. Older sets upgrade on open, with Start and loop start at zero and End and loop end at the old length; sets saved by this build need a format 9 reader.
- Playback runs on one clip timeline shared by hits, envelopes, jumps, legato and follow actions; envelope frames sample without allocating, frame wakes search only changing segments, and commands that don't touch automation skip its resync. Region edits, Draw Mode and paste share one atomic range edit in the engine.

## v3.3.1 (2026-10-22) — format 8

Patch release: the track valve. Muted and soloed-away tracks stop sending everything, envelopes included, which fixes v3.3.0's known limitation. Checked in the app on 2026-10-22.

- **Track valve.** A muted or soloed-away track or group sends no OSC at all: clip
  hits, fired events, envelope frames and exact jumps, Volume and Target parameter
  edits, Refresh and transport-start sends. Clips, automation and controls keep
  moving and stay editable; a fader moved while muted overrides its envelope as
  usual. Reopening sends every parameter's current value on the next output frame
  (under Budget, even if unchanged, whatever its Threshold), sampled at the
  recipient's delayed time, without replaying missed hits or jumps; the switch
  itself doesn't wait for track delay. A fire queued behind a positive delay is
  cancelled by a mute and doesn't come back on unmute. Output Activators gate
  their own parameters too; Output Solo still selects sources, and Main has no
  switches. This fixes v3.3.0's "Muted tracks still send envelopes".
- **A parameter that newly reaches a receiver sends at once.** Enabling a parameter
  or device, routing to an output, or re-enabling an output now sends the current
  value on that output's next frame instead of after the track's delay. The first
  frame after such a change is no longer planned at a stale tick and counted late.

## v3.3.0 (2026-10-22) — format 8

Point release: Envelopes. Clip automation of Target parameter arguments and Mixer Volume, the clip editor's all-lanes overview and device/control choosers, and event lanes that behave like tracks. Accepted on 2026-10-21.

- **Clip envelopes** automate individual Target parameter arguments and Mixer Volume. Event and envelope lanes share one ordered list. Float values interpolate with curvature; Int values round to whole numbers; Toggle and Enum values hold until their next point. Two points at one time make a jump.
- Playback sends ramps on each output's Frame Rate and sends launches, discrete changes, point-pair jumps and loop wraps at their own musical times. A multi-argument parameter sends its whole message, with the other arguments sampled at the same instant. Mixer Mapping, Threshold, Budget, Bundle and track/output delay still apply; On Release affects manual drags, not envelope playback.
- Manual changes override just that argument. In On Release, the control previews your drag while the receiver keeps following the curve; releasing takes over. **Re-Enable Automation** in the Control Bar, the control's menu, a lane header menu or a grey lane-header dot restores playback. Launching a clip containing that envelope also restores it at the launch boundary. Stopping holds the last value; a manual edit or reset replaces it, including a reset to the saved base value.
- Automated controls show a red dot while following and a grey dot while overridden. Held values after Stop have no control dot. Target controls, Mixer Value and the strip fader share this behavior; manual changes show promptly while the scheduler publishes its next snapshot.
- **All lanes** shows event hits beside curves, live values and red/grey automation dots. Empty envelopes have a dotted current-value guide. **+ Lane** lists New Event, each Target and Mixer; existing lanes are marked and disabled. Absolute-path events remain available through New Event and path editing, and through the Control chooser for existing lanes.
- **Device and Control choosers** open one envelope at full height, with its range, live value, automation state, faint curves from the other lanes and event ticks. Int envelopes also show a faint rounded staircase. Choose an argument without a lane and click to start one. **Only show adjusted envelopes** filters the chooser; each clip remembers its view. Choosing an event returns to All lanes with that event lane selected. Chooser lists currently open at the pointer.
- **Show Envelope** in a Target or Mixer control's menu opens that argument in Clip Detail. It works on the selected clip on that control's track only, and is greyed otherwise, even if another clip is playing. It neither creates nor selects a clip.
- Click to add a point, click a point to delete it, or drag points and segments. Dragging past neighboring points removes them; dragging back before release restores them. Landing exactly on a neighbor makes a step. Shift refines continuous value drags; Command bypasses the time grid; Alt-drag bends a segment and Alt-double-click straightens it. Escape, focus loss or a changed clip/view cancels the pending edit.
- The selected point has **Position, Value and Curve** fields. Typed Position stays for now and uses bars.beats.sixteenths from 1.1.1. Value uses the argument's own control, including Enum choices; Curve stays visible but disabled for discrete values and the last point. Enter or click outside commits, Escape restores; rejected values stay in their field with the reason in the status bar. Add or drag a point to select it for typed editing; a plain point click deletes it.
- Lane headers select and Shift-select ranges like tracks. Drag a selected range as one block, with an insertion marker, or use **Copy, Paste and Delete**. Cross-track paste carries definitions; content beyond the destination clip's length is trimmed and reported in the status bar. Existing destination envelopes win, event lanes merge, and identical copied hits do not multiply. **Lane Duplicate was removed**; Command-D on a lane header does nothing. Track Duplicate is unchanged.
- **Format 8** stores mixed event/envelope order, points and curvature. Older sets, including format 7 Targets, upgrade on open; sets saved by this build need a format 8 reader. Playback values and overrides stay out of saved sets. Changing argument ranges or controls conforms points, Enum changes preserve choices by wire value, and removing an argument or device removes its envelopes.
- Numeric controls are ready for replacement typing when selected by click or Tab. Enter commits and readies another replacement; Escape restores the value and keeps it ready to type. Selected controls show no text highlight or caret; typing shows a caret that fades white/red. Tempo uses the shared transport surface. Text and Path inputs keep their usual editing behavior.
- Up/Down nudges selected Number boxes, Sliders, Dials and Mixer faders, with native key repeat; Shift makes continuous steps and drags four times finer. Typing drafts wait for commit before nudging. On Release holds a keyboard preview until key release. Int Number boxes retain focus across nudges; scrolled Int Dials no longer jump on click or drag. Enter activates selected toggles once per press.
- Shared parameter gestures, field ownership, lane moves, curve drawing and stepwise file migration consolidate the underlying implementations. The Target face continues to supply the hands-on controls.

### Known limitations

- **Muted tracks still send envelopes.** Currently source Activator and Solo do not suppress parameter automation, including exact jumps; destination Activators and device enablement still gate sends.
- **Large launches start late.** Launching or recalling a scene that drives many automated parameters at once (hundreds) sends that launch's first hits late: every parameter is prepared and its value sent before the hits that depend on it. The hits after that first beat play on time. As measured on 2026-10-20 with 256 parameters, the first beat was about 8 ms late from stopped with Bundle Off, about 4 ms with Bundle On, and a few milliseconds on a scene change. Bundle On shortens sending, not preparation. The timing targets cover ordinary playback, not large scene recalls.
- **Automation timing is accepted for tested workloads, with exceptions.** On the maintainer's Apple M2 Mac with two outputs, jumps and the hits around them met their targets, but a few hits away from any jump arrived up to 0.14 ms late against the 0.1 ms target, with no established cause. More outputs, real networks and other machines aren't verified.
- **Commands can wait for an earlier frame.** So that an edit or transport command can't erase automation already due, it waits until earlier parameter frames have gone: up to about 2 ms as measured, 4 ms at most by design. A launch pressed during that wait goes correspondingly later.

## v3.2.1 (2026-10-16) — format 7

Patch release: the cleanup from the v3.2 architecture review and UI-library audit, plus the v3.2 tour follow-ups. Accepted on 2026-10-16 after two tour rounds.

- Expanded Target controls stay live on their first interaction while selecting another entry: Slider/Dial drags continue, Number/Text retain typing focus, and Enum menus stay open. Target entry navigation also preserves a held Mixer On Release preview.
- Clicking a scene-row cell body in tracks, groups, outputs, Main or the empty middle highlights that row without launching it.
- Double-click a Target Slider, Dial or Number box to restore its argument default; Mixer fader and Value reset to 1.0, Threshold to 0. Resets end the parameter's On Release hold.
- Selection uses Live's theme blue (176,221,235) throughout. Dial arcs now use light blue, Slider bars dark teal, and Slider text is 11 px. Inactive device accents go grey while labels and editable values retain their ink.
- Device frames/cells use 3/2 px corners and boxed controls 1 px. Focused Sliders/Dials show corner brackets; other focus outlines use lighter grey. Disabled-control labels dim with their controls, including Bundle when Main has no destination and Clip Detail's Launch label.
- Target controls have one focus/help wrapper: Slider/Dial brackets remain visible above their canvas, and the blue argument-selection edge yields while the control has focus. Number/Text/Enum/Toggle keep one boxed focus stroke and contextual Info View help.
- Sliders behave like Live's draggable controls: a press neither jumps nor sends, dragging sends relative to the press point, a click without a drag lets you type a value (Enter or click outside commits), and a double-click resets once. Fixes an expanded-Target Slider snapping to zero when the device chain was scrolled.
- Tooltips share a dark bubble with 6 px padding. The Browser tooltip opens below its switch so the switch stays visible.
- Shared device layout, theme tokens, control widgets, argument limits, send-delay rules and edit reporting reduce duplicate implementations. Conversion notices, rejected-edit drafts and Target deletion notices keep their existing behavior. Format 7 saves contain one RON extension header; older duplicate-header files still load.
- macOS release tooling can package a tagged build and preview GitHub release commands with `--dry-run`, without changing the stable build. Packages contain the GUI, CLI and an unsigned-binary README; only the host architecture is built.
- Budget verification now submits complete parameter rounds and checks every final value, separating message-rate assertions from queued-edit processing time; scheduler behavior is unchanged.

## v3.2.0 (2026-10-16) — format 7

Point releases v3.1 "Output" and v3.2 "Devices", shipped together after one tour (on 2026-10-15 the maintainer chose to go straight to the 3.2 review). Accepted on 2026-10-16 after ten tour rounds.

### v3.2 Devices

- **Device chain** in each track's Detail View, modelled on Live's: drop devices from the **Browser**, reorder, copy, paste and delete them, fold them, switch them off. Devices sit 8 px apart on a darker chain background. The **Mixer** always comes last, drawn as a device with no power button: one **Volume Slider** cell (Enable, Path, Value, Send Mode, Threshold, In/Out Start and End, Exponent, Bias) and a **Delay** cell.
- **Target device** defines a receiver's OSC: **events** (fired once) and **parameters** (they hold values and send all their arguments on any change), each with a path and ordered typed **arguments** (Float, Int, Bool, String). Each argument has a **Control** (Slider, Dial, Number, Toggle, Enum, Text) limited by its type, an optional range, a default, and a threshold for parameters. Toggles send 0/1 on Int and Float, and T/F on Bool. Unnamed arguments read "Arg 1", "Arg 2". Targets go on tracks only.
- **The face**: collapsed, a Target shows a generated control panel. It has EVENTS and PARAMETERS headings, one cell per entry with a title strip, icon-only bang buttons for events, and labels laid out to one shared guideline (measured from Live 12). Clips automate what the face shows. Pressing a bang fires its event once, including while stopped.
- **Expanded**, the Target reads left to right: the entry editor (Target Path, + Event / + Param, Name, Event or Param Path, Send, Delete), the face (click a title or any control to select it), and the argument inspector (one argument at a time on tabs). Choosing Slider or Dial on an unranged number switches on a 0–1 (Float) or 0–127 (Int) range. New Enum options read One, Two, Three.
- **Clips on Targets**: clip lanes are a Target's events, and hits carry their arguments. Event fields have current values, which the bang sends; defaults seed new hits.
- **Path fields** name their owner (Target Path, Event Path, Param Path). They draw inherited segments dim, the parent's segment mid-grey and your own piece bright, and the Info View breaks each address down by level.
- **Format 7**: sets saved by this build won't open in v3.0.0 or v2.0.0. Format 6 sets migrate on open: each clip lane becomes an event on its track's Target, with argument defaults taken from the event's first hit. A format 7 set with a Target on a Group, Output or Main is refused.
- The Detail View holds devices at a fixed height in device mode (Live's 169 px body). Clip and Scene modes stay resizable.

### v3.1 Output

- Output stage: each output and Main with a destination now sends parameter changes on a shared control-frame grid, keeping only the latest value between frames. **Frame Rate** (1–60 Hz, default 30) lives in Output/Main Detail beside Latency (Main: Track Delay), above Budget, Bundle and Refresh. Continuous edits wait for the next frame; clip events keep their own deadlines and never wait for a frame.
- **Every Frame** replaces Stream in **Send Mode** and follows each recipient output's Frame Rate; the per-parameter Rate field is removed. Track delay and output latency still shift values and the tail after Stop. Opening a v3.0 set with a differing enabled Stream rate shows the notice "Every Frame now follows each output's Frame Rate" in the status bar and CLI.
- **Threshold**, paired with Send Mode, suppresses small changes in sent units after Mapping (default 0 = any change). The final resting value still sends after one quiet eligible frame. Threshold is disabled in Every Frame and keeps its value.
- Output and Main Detail gain **Budget** (10–10 000 messages/s), **Refresh** (0.1–10 s) and **Bundle**, all Off by default. Budget gives clip events priority, then parameter changes, then repeats; changes wait for room and repeats are skipped. Clip events are never merged, deferred or dropped by the Budget. Budget and Refresh remember their values while Off.
- Refresh resends enabled parameter values across its interval, spread over frames, while playing or stopped. Bundle packs frame messages and clip events due at the same instant into separate immediate OSC bundles of at most 1472 bytes; a message too large for a bundle goes plain and raises one notice per output per session.
- Output and Main strips gain a meter-only **Throughput** strip with messages/s, orange while parameter changes wait for Budget room. Track and Group delay fields move into their Detail Mixer panels. The Detail **Throughput** section shows Messages/s, Packets/s, Bytes/s, Merged/s, Deferred/s, Skipped/s, Oversize and Frame late; the CLI also reports throughput. The meter uses Budget when on, otherwise compares with the busiest destination.
- Frame Rate stays capped at 60 Hz: shared frames reduce scheduler load, but measurements still found a rare sub-millisecond clip-send stall. The cap has not been raised.
- Known difference from Live: a stop or relaunch pressed less than 2 ms before a bar line lets the stopping clip's bar-line events go out, where Live would suppress them.

## v3.0.0 (2026-10-14) — format 6

Point release v3.0, "Parameters". Accepted on 2026-10-14 after the tour.

- Parameter model: a track's volume is now the first parameter of its Mixer device, addressed by a stable reference and edited through one command, with a staged value flow (base, modulation, mapping, processors, send). No visible change to volume behaviour.
- Mixer **Send Mode** (renamed from Send): Continuous, On Release, or the new **Stream**, which sends the current value at a set **Rate** (1–60 Hz, default 30) while the transport plays. Send Mode and Rate share one row; Rate is always shown, disabled unless Stream is chosen, and remembers its value across mode changes and saves.
- Streams follow track delay and output latency, value changes included; a rate change takes effect from the next send; delayed ticks still owed after Stop are sent.
- Rate is capped at 60 Hz for now: measurements showed a 200 Hz stream could demote the realtime scheduler and delay clip sends by 11–22 ms. The v3.1 output stage replaces per-stream timers with a control frame.
- Format stays 6. Sets saved with Stream selected, or with a Rate other than 30 Hz, will not open in v2.x stable; other sets still do.

## v2.0.0 (2026-10-14) — format 6

Accepted on 2026-10-14 after eight acceptance-tour rounds. The first stable release, for production use while development continues.

- Session View modelled on Ableton Live 12: tracks, groups, scenes and clips sending timed OSC, with Live's launch, quantisation, legato and follow actions.
- Outputs are tracks, and Main is a destination; routes come from a multi-select dropdown (Main, outputs, Group).
- Paths on every kind of track compose into addresses through groups and destinations; one path field shows the inherited part dim with the editable path, and adds a missing leading slash.
- Mixer device: Live-style volume fader on every strip, Enable Volume Slider, Volume Path, mapping, and Continuous or On Release sending.
- Clip editor: event lanes and hits with typed arguments (int, float, string, bool), hit editing, insert marker, copy/paste/duplicate.
- Track copy, paste, duplicate (⌘C/⌘V/⌘D) and Delete for tracks, groups and outputs; single-track groups (⌘G).
- Status bar carries every error and notice in Live's colours; Info View on hover.
- Headless CLI player (`./qtable.sh cli <project.ron>`).

## v1 (2026-10-11, untagged)

The first Session View sequencer. Not released.
