# Select export presets by group

A shoot can need several sizes and formats together. Checking a preset
includes its saved settings in the batch. Selecting its name loads it
on the sheet without changing the checks. When no preset is checked,
Export and Add to queue use the current sheet as before.

The tree groups saved presets by name, using the same ASCII case
comparison as Save as. A preset has at most one group. Moving the last
preset out of a group removes that group. Only membership is stored in
the window's settings. Checks and folds last for the session. A group
with some checks shows a dash, and checking it selects the rest.
Folding hides the children without changing the batch.

A press captures the checked presets in tree order and requests the
selection's sidecars once. Validate all sheets before appending any
entries, then keep one queue entry per preset. Export starts at the
first new entry so earlier queued work stays put. Cancel and recovery
follow the existing queue rules.

Before adding checked sets, resolve the names through the last preset
that can overwrite.
Increment accounts for names taken by earlier sets as well as files
on disk. Refuse a later overwrite of an earlier output.

For Export, ask once for existing files that need confirmation. Under
Overwrite if changed, carry approval for each named file by queued
frame id for this run alone. Keep both switches the batch's overwrite
policies to Increment, leaving the saved presets alone.

Add to queue keeps the saved policies without asking. Overwrite if
changed can write beside a file the frame's records cannot account
for. Allow for the next free numbered name when checking later sets.
The check is made when the sets are submitted. As with any queued
export, a later change on disk is subject to the stored policy.
