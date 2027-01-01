# Speed Edit

On #375 Capture One's Speed Edit was asked for: hold a key, and the
wheel, a drag, or the arrows move the setting the key names, the value
shown under the picture, without finding the slider in the panel.
This is it, for Light's seven sliders.

## The keys

Shift and the letter, and rebindable like every action on the Settings
sheet's Keys page: `speed-exposure` on Shift+Q, `speed-contrast` on
Shift+W, `speed-highlights` on Shift+A, `speed-midtones` on Shift+G,
`speed-shadows` on Shift+C, `speed-whites` on Shift+D, and
`speed-blacks` on Shift+T.

Capture One's own letters are Q and W for Exposure and Contrast. Its
Q and W here are Retouch and the white balance dropper, as E is the
Loupe, so the letters came with Shift. The chords are read by the
action's default name wherever it is rebound, as every action's are.

Every setting ships on a Shift chord, so no key is shared with another
action and no tap-or-hold wait is needed: a press arms the hold at
once, as every Shift chord's does.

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

The hold's own chord holds its Shift down (its defaults are Shift's),
so the arrows and Space arrive under the Shift and are heard as the
hold's there, not as the frame's own keys ("next frame, added to the
selection"); Space is itself whatever is held, as Escape is. A frame
changed under the hold drops it, as a slider's hold is dropped there
(`browser::open`): the hold was the last frame's, and a step after
the change must not write the last frame's value into the new one,
nor a release the window never hears leave the wheel the hold's.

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
written as its slider writes it, and taken off again two seconds
after the last step unless something else has written on the line
since.

The hold is a slider's for the history: `SliderHold` is set for the
hold's length, so nothing records while the key is down, and the rest
when it goes up, started over by the release, records the whole hold
as one step, as a slider let go is one. The sidecar, the undo, and
every target a slider writes are the slider machinery's own then.

A drag starts nothing else: the hold's drag runs only when no tool has
the press, the dropper, the brush, a shape, a crop, the Space hand
among them, and the wheel is the hold's before it is the brush's
sizing, so a speed key deliberately held wins the wheel. Esc returns
the value the hold started with; the rest records nothing of a
value back where it was, or the develop it owes if the picture moved.

## The scale table

The seven settings' ranges, defaults, steps, and value words live in
one place: the `SpeedEditSettings` global in `kit/globals.slint`. The
sliders in `edit.slint` read their minimum, maximum, default, step,
and text from it, and `speed.rs` reads the same lines through the
`speed_range!` macro and answers the global's format callbacks with
the same functions the hold's status line uses, so a slider's shown
text and the hold's status line are written by the same code and
cannot drift apart.

## What it leaves

Only Light's seven sliders are in: Exposure, Contrast, Highlights,
Midtones, Shadows, Whites, and Blacks. Color's Saturation and
Vibrance, the white balance's Temperature and Tint, and the vignette's
Amount and Midpoint stay the panel's alone. The panel's sliders and
their own arrows, typed values, and wheel stand as they are; a slider
holding the keys keeps them, and no hold arms under it. Capture One's
sensitivity setting is out; the wheel's and the drag's steps are the
sliders' own.
