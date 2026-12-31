# Select export presets by group

A shoot can need several sizes and formats together. With no saved presets,
the sheet opens directly to the settings. Otherwise it opens to the
tree. A row's name opens the editor independently of its checkbox.
Only checked rows go to Export or Add to queue.

The reserved key for no preset identifies Custom. It can be checked
alongside named presets but cannot be grouped. Keep temporary edits by
preset while switching rows. Snapshot them at submission, before the
sidecars are requested. Saving updates a preset, and reverting clears
its draft. The last sheet is still remembered separately.

The tree groups saved presets by name, using the same ASCII case
comparison as Save as. A preset has at most one group. Moving the last
preset out of a group removes that group. Only membership is stored in
the window's settings. Checks and folds last for the session. A group
with some checks shows a dash, and checking it selects the rest.
Folding hides the children without changing the batch.

A press captures the checked presets in tree order and requests the
selection's sidecars once. Validate all sheets before appending any
entries, then keep one queue entry per preset. Export starts at the
first new entry and ends at the last frame id assigned to the batch.
Later additions wait even when earlier entries are removed. The normal
queue run still includes additions. Check the shared destination before
adding immediate sets so a canceled folder chooser leaves no entries. Cancel and recovery
follow the existing queue rules.

Before adding checked sets, resolve the names through the last preset
that can overwrite.
Increment accounts for names taken by earlier sets as well as files
on disk. Refuse a later overwrite of an earlier output.

For Export, ask once for existing files that need confirmation. Under
Overwrite if changed, carry approval for each named file by queued
frame id for this run alone. Keep both uses the same ids for the files
to write beside, so unchanged exports in that set can still be skipped.
Plain Overwrite uses Increment for Keep both as in a single export.
Check the resulting names again before adding any batch, since a
numbered file can be the target of a later preset.

Add to queue keeps the saved policies without asking. Overwrite if
changed can write beside a file the frame's records cannot account
for. Reserve both possible destinations when checking later sets,
including previously recorded numbered files the worker can reuse
and the next free numbered name.
The check is made when the sets are submitted. As with any queued
export, a later change on disk is subject to the stored policy.
