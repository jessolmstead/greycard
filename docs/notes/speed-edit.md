# Speed Edit

On #375 Capture One's Speed Edit was asked for: hold a key, and the
wheel, a drag, or the arrows move the setting the key names, the value
shown under the picture, without finding the slider in the panel.
This is it, for Light's, Color's, the white balance's, and the
vignette's sliders.

## The keys

Shift and the letter, and rebindable like every action on the Settings
sheet's Keys page: `speed-exposure` on Shift+Q, `speed-contrast` on
Shift+W, `speed-highlights` on Shift+H, `speed-shadows` on Shift+N,
`speed-whites` on Shift+K, `speed-blacks` on Shift+B,
`speed-saturation` on Shift+R, and `speed-vibrance` on Shift+V, and
`speed-midtones`, `speed-temperature`, `speed-tint`,
`speed-vignette-amount`, and `speed-vignette-midpoint` on none, to be
given one there.

Capture One's own letters are Q, W, and R for Exposure, Contrast, and
Saturation. Its Q, W, and R here are Retouch, the white balance
dropper, and Crop, as E is the Loupe, so the letters came with Shift:
plain K, N, T, and A alone were free, and eight settings want eight
keys. The chords are read by the action's default name wherever it is
rebound, as every action's are.

Midtones, Temperature, Tint, and the vignette's two ship on no key,
their lines on the Keys sheet and the Settings sheet's Keys page
reading None until the user gives them one: the letters Capture One
has for the white balance are taken here too, and Midtones' own, the
mask's M. An action's
press is read by its default chord wherever it is rebound, and an
action with no default by its name, so their chords in the handler
are their names: `speed-temperature` and its kin in `keys.rs`.

A plain key given to one of them can be another action's own: the
Settings sheet takes the chord without a conflict warning, and the
key becomes two, split by how long it is held down. A short press is
the key's own action's, running on the key's release as its press
would have run it; a press held past the wait (500 ms, the Alt tap's
own, `speed-tap-limit` in `app.slint`) is the setting's, the hold
arming then, the key's own action never running. The wait itself is
the Settings sheet's Editing category's slider, 100 to 1500 ms in
steps of 50, kept in settings.json (`speed_wait_ms`) and held to the
slider's range as read. A chord only a
setting holds arms at once, as the Shift's do: no tap of its own
waits under it.

## What a hold is

The window's key handler (`keys := FocusScope` in greycard-slint's
`ui/app.slint`) arms the hold: the chord of a Speed Edit line, in the
Develop view alone, with no sheet up, nothing being typed, and no
slider holding the keys. The hold lives in
`speed-held`, the chord it was armed by. While it is on, the arrows
step the setting, Space puts the value back as its slider's own reset
does, Esc lets the change go, and the key's own release ends the
hold; a release that
loses Shift first ends it the same way. Another of the chords pressed
while a hold is on commits the hold before, as its own release does,
and takes up the new key in its place, Capture One's keys switching
its sliders the same way. The window losing the keys ends a hold
too, as it ends the Space hand.

A release is asked of `speed.rs` with the chord the key table names
for it, its text, and Shift, and ends the hold by any of the three:
the chord the key table named the key pressed (`Held` keeps it,
whatever chord the setting itself is read as, so a plain key's hold
ends on that key's release); the letter the hold's pressed chord
ends with, whatever its case, because the table's name for the
letter can change under the hold (Q let go after Shift is Retouch's
own, not the hold's); or Shift let go from under it, without which
the chord is dead anyway. A letter's release is a thing a window can
miss, and a missed one leaves no hold behind: the next key pressed
takes the hold up again, or switches to it. A press while a hold is
on is asked looser still, the pressed chord alone and not the letter
(`speed-key-pressed`): the hold's letter under no modifier is
another key's own, its repeats alone the hold's.

A plain key shared with its action is a press split in time: the
press runs nothing and starts the wait, its repeats nobody's until a
fresh press ends them; the release before the wait is out runs the
key's own action, exactly as its press would have; the wait out, the
hold arms as its own chord's press would, whatever came up within
the wait (a sheet, the grid, a slider taking the keys) refusing both
and the tap never running. A key the hold owns pressed while the
wait is still on (the Space, an arrow) ends it at once and arms the
hold there, the key neither the zoom's nor the frame-stepper's
under the wait; Esc lets the whole key go, the tap with it, neither
the hold nor the key's own action running. The window losing the
keys drops a waiting tap, as it drops a hold: its key's release
never comes there, and the wait outlived arms nothing. The share
reaches the fixed lines too (the rating's "1" to "5"): their short
press is the line's own, their hold the setting's, and the Settings
sheet warns of neither.

The hold's own chord holds its Shift down (its defaults are Shift's),
so the arrows and Space arrive under the Shift and are heard as the
hold's there, not as the frame's own keys ("next frame, added to the
selection"); Space is itself whatever is held, as Escape is. A frame
changed under the hold drops it, as a slider's hold is dropped there
(`browser::open`): the hold was the last frame's, and a step after
the change must not write the last frame's value into the new one,
nor a release the window never hears leave the wheel the hold's. A
setting whose section is switched off arms nothing, its sliders
taking no hand under the switch: Color's are dead under COLOR. The
vignette's is the exception, a step turning its section on, for its
sliders cannot be moved under its switch off.

## The steps

The wheel over the picture and a drag on it move the setting, as the
viewport's other wheels do: a wheel click is one step and a touchpad's
small deltas add up, the direction turned back under natural
scrolling, the horizontal delta unflipped under Shift as a slider's
is (`slider.slint`); a drag is twenty px a step, up more. The arrows
are the same steps. A step writes the panel property the setting's
slider is bound to and asks the viewport to preview it, exactly as the
slider's own change does, so the slider on the panel moves with it.
The value is told under the picture on the status line, named and
written as its slider writes it.

The hold is a slider's for the history: `SliderHold` is set for the
hold's length, so nothing records while the key is down, and the rest
when it goes up, started over by the release, records the whole hold
as one step, as a slider let go is one. The sidecar, the undo, and
every target a slider writes are the slider machinery's own then.

A drag starts nothing else: the hold's drag runs only when no tool has
the press, the dropper, the brush, a shape, a crop, the Space hand
among them, and the wheel is the hold's before it is the brush's
sizing, so a speed key deliberately held wins the wheel. Esc returns
the value the hold started with, and what the steps turned beside
it, As shot and the vignette's switch; the rest records nothing of a
value back where it was, or the develop it owes if the picture moved.

The white balance's two steps are their global sliders' own: 50 K and
0.001 of Duv over 2000 to 12000 K and ±0.05, told as their sliders
write it; on a picture that is not a raw (a JPEG, a TIFF) the white
balance is an offset from the picture's own white, and the steps are
mired and Duv over the picture's own range, told as its sliders tell
them. A new white is a develop and not a view's transform, so
their steps turn As shot off and ask the develop, exactly as their
sliders' change does (`color.slint`), the develop held back by the
same `SliderHold` while the key is down. Space is the sliders' own
reset, the camera's As shot for that slider alone, and nothing
without a camera white, as their double-clicks are; Esc puts As shot
back as it was.

The vignette's two are their sliders' own: 0.05 EV of Amount over ±5
and 1% of Midpoint over 0 to 100, the Amount told as Exposure is and
the Midpoint as a percent with no sign. The section is switchable and
its sliders still under its switch off, so a step turns it on: the
hold makes the adjustment real, and the switch with the values is
the one step the release records; Esc turns the switch back off with
the value. The rest of the vignette, Feather, Roundness, Place, and
its center, stays the panel's.

## What it leaves

White balance is in for the global's kelvin and Duv alone: a mask's
own white balance and the offset and local forms stay the panel's,
their ranges the profile's own, and a held key moves the global's
sliders wherever the panel's tab is. The vignette is in for Amount
and Midpoint alone, its other sliders the panel's. Midtones is
out, Capture One having none beside it. The panel's sliders and their
own arrows, typed values, and wheel stand as they are; a slider
holding the keys keeps them, and no hold arms under it. Capture One's
sensitivity setting is out; the wheel's and the drag's steps are the
sliders' own.
