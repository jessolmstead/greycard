# Routing mask model results to the requesting shape

Learned mask shapes are requested by `(mask_id, row_index)`, and the worker replies with the same key ([a mask that is not made yet](1020-a-mask-that-is-not-made-yet.md)). While a model runs, deleting a shape above a pending one shifts it up a row, so the reply arrived at a stale index. That left the moved shape waiting indefinitely or attached a failure warning to the wrong shape. Deleting an entire mask also left its pending requests in `asked`, keeping the status line busy.

When shapes are renumbered, each moved pending entry in `asked` records its original request key in `sent_from`. When a reply arrives, `answer_row` resolves it to the shape's current row. `Outcome::MaskFailed` now carries `shape` and `file` so failures only mark the matching shape on the matching frame. Deleting a mask clears its pending entries via `masks_removed`.

Because the worker queue coalesces requests by row key, issuing a new request at a row vacated by a moved pending shape replaces the older queued job. `mask_sent` detects that collision, clears the moved shape's pending state, and lets the next draw re-request it from its current row.

A single depth map serves every Depth shape. `Outcome::Depth` resolves all pending Depth shapes (including moved ones) without touching other shape kinds at that key, and `ask_for` skips queueing a duplicate depth request while one is already in flight.

## Removing newly added empty shapes

When a newly added Subject, Background, Sky, Landscape, or People part returns an empty matte on its first result (`tried`), `mask::retract` removes the shape. If that shape was the only content in the mask and the user has not edited or renamed the mask, the mask is removed too. A warning toast reports what was not found.

Only shapes tracked in `tried` are removed. Shapes that previously succeeded, shapes restored via undo, presets, or paste, and shapes that failed with an error remain in the mask. Object shapes are never auto-removed because the user can add or adjust sample clicks.

Other user-triggered "nothing found" paths use the same warning toast (`plate::say_not_found`): the Landscape menu, Sky **Pick** on a frame with no sky, and retrying an empty shape. Pre-existing empty shapes encountered when opening a frame stay on the status line so stepping through photos does not raise repeated toasts.

Because a mask's first shape has nothing above it to subtract from or intersect with, `first_adds` resets the new first shape's mode to `Mode::Add` whenever row 0 is deleted or retracted.

Retracting an empty shape records its own history step so a single Undo brings the empty shape back if needed.
