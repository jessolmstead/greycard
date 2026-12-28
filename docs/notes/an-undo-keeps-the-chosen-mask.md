# An Undo keeps the chosen mask, not its place (2026-12-28)

The chosen mask is held as a place in the list. An Undo that brought back
a mask above it, or a Redo that took one away, left the place as it was,
so the panel showed the neighbor, and the next slider moved changed that
one.

A mask has an id. When a history step, a preset, or a paste makes another
state current, the chosen mask is now looked up by its id
(`mask::target_after`), and its new place is the one chosen. When it is
gone, no mask is chosen: before, the one that took its place was, unless
it had been the last.

**Left.** A shape in a mask has no id, so the chosen shape still stays at
its place through an Undo.
