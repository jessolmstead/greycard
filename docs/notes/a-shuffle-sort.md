# A shuffle sort

*2026-12-29*

The Sort menu (§339) has a new entry, Shuffle, which puts the frames in
a random order.

**A shuffle is stable until reshuffled.** Each time you select Shuffle
in the Sort menu, greycard reshuffles. In between, the order stays the
same, even when you change the filters. This matters because greycard
refreshes the list whenever a rating changes, the index updates, or a
file changes on disk, and shuffling on each refresh would rearrange the
grid while you were working in it. So greycard draws a random number,
the seed, only when you select Shuffle, and works out the order from it.
The same seed always gives the same order.

**How the order is worked out.** Each frame gets a number, a hash of the
seed and the frame's path, and the frames are sorted by that number.
Adding or removing a frame doesn't move the others relative to each
other, because each number depends only on its own frame.

Some lists are sorted by the database and others in Rust, so both use
the same function, `order::shuffle_key`. SQLite's own `random()`
wouldn't work here, because it can't be given a seed.

The hash is blake3, which the index already uses. The hash in Rust's
standard library can change between Rust versions, and that would
reshuffle a saved order after an update.

**Persisting the order.** The seed is saved in `settings.json` with the
sort order, for example `shuffle-0badcafe`, so the frames are in the
same order after a restart. As with the other sort orders, each kind of
view has its own. An older version of greycard doesn't recognize the
name and uses the view's default order instead.

**No direction.** The other orders can be reversed, such as oldest or
newest first. That means nothing for a random order, so the menu doesn't
offer it for Shuffle, and the Sort button shows its plain arrows.

**On the command line,** `greycard library list --sort shuffle` gives a
new random order each time it runs.

**Limits.** The order depends on each frame's path, which has two
effects:

- Renaming or moving a frame changes its place in the shuffle.
- A folder opened through a symlink may be shuffled differently from the
  same folder opened from the library's roots, because the paths differ.
