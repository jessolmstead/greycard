# One setting a history step (2026-12-06)

A run of small moves on two controls in quick succession was one step
of the history: the save timer records the panel once it has rested
for `SAVE_MS`, so the Exposure and then the Shadows moved within 800 ms
were one step, named "Light", and Undo took both back. This makes each
setting moved a step of its own. It is also what a compress of the
history would rest on (issue 436): a history whose steps are one
setting each can be shortened a setting at a time. What a row says is
left as it is; that is a separate request.

## What a setting is

`greycard_edit::setting` says which settings two edits differ in, by
where each sits in the edit as JSON, as the sparse writer's rules go by
path ([states that are never rewritten](724-states-that-are-never-rewritten.md)):
the Exposure is `light/exposure`, a mask's Exposure
`adjustments/#7/look/light/exposure`. A field added later is a setting
of its own with nothing to list, and `moved` names every field of the
edit, so a new one does not compile until it is one or is said to be
none (the process, the schema's version, and the placing are none).

The path stops at a value that is no object or list; at an object
whose keys differ between the two edits or whose `kind` or `mode`
does, since a tagged enum's variant or a field left out at its default
makes its fields mean nothing apart; and at a list, but for a list of
items by `id` (the masks, the repair patches), which is looked into
item by item. A list of those whose ids differ (an item added, removed
or reordered) is *structural*: the other settings' paths go through
it. The geometry and the camera profile are one setting each, since a
turn, a straighten, or a perspective refits the crop, and a profile
brings its tone curve.

A test moves every leaf of an edit with a mask, a patch, a crop, a
custom white balance, and the fields left out at their defaults, one at
a time: each move is found, the same either way, by a setting whose
path leads to the leaf or holds it.

## One step a setting

`schedule_save`, which every change to the panel goes through, keeps
the panel as the last change left it and what that change moved. When
a change moves a setting the one before it did not, the panel as it
was is recorded first, as the rest would have recorded it. A setting
that holds or is held by one the change before moved is the same one:
a drag of the Temperature off As shot moves the white balance's mode at
its first move, one setting, and its temperature after, a setting
inside it; compared for equality, that drag was two steps, which two of
the white balance's tests caught. A slider dragged moves the same
setting at every move and is still one step at its last value, held
however long ([one drag, one step](888-one-drag-one-step.md)); a change
that moves several at once (a section's Reset, Auto, a picked white) is
one step too. A pause of `SAVE_MS` still ends a step of keys or wheel
turns, so two runs on one slider a second apart are two.

What the panel was is a step only on the state it was made over: the
frame, its current state's id, how many states its line has, and which
is current, all as they were. An undo back to the state a change was
made over (its record of the panel first) leaves the id as it was and
the count not; without the count, the next change recorded the panel
from before the undo again, which the test caught.

The panel was already read at every change, for the history's and the
sections' Reset to original; it is now read once there and handed to
both. What the step adds is the comparison of that edit with the last
one, section by section with `==` first, so a slider's move costs the
one section's JSON. A mask's change costs that mask's, its strokes and
all, which was not timed.

## Tests

In `greycard-edit`: the settings' paths, the masks and patches by id,
a structural change, a field left out at its default, the whole
sections, a setting holding another, and every leaf of a populated
edit moved and found. In the window: two sliders within the rest are
two steps and one slider is one, a rest splits a run, and an undo
between leaves nothing stale to record.

## Left open

- What a row says for a step that moved several controls of one
  section ("Light") is unchanged; one step a setting makes that rare.
- The comparison at each change was not timed on a mask with many
  brush strokes.
