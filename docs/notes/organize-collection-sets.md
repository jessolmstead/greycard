# Making, renaming, and deleting collection sets (2026-12-26)

COLLECTIONS draws the collection sets as a tree
([Collection sets as a tree](collection-sets-tree.md)), but the only way
to make or change a set was to type its path in a collection's name. The
pane now makes, renames, and deletes sets, and a collection is dragged
from one to another. This is the second step of the plan in discussion
862, and answers the rest of issue 688 but for its switch to a flat list.

## Still only a path

A set stays the slash path in each collection's `set`, so a collection's
file keeps its format and an older build reads it as it did.

- **Moving a collection** rewrites its `set`.
- **Renaming a set** rewrites the `set` of everything in it, at any
  depth. The new path is typed whole, so a rename can also move a set. A
  set already at that path takes the renamed one in, which is asked
  first. A path inside the set itself is refused.
- **Deleting a set** moves what it held into the set it was in, the sets
  in it with their contents. No collection is deleted. One that holds
  something asks first.

The files are written one at a time, so a rename cut short leaves some
collections in the old set and some in the new. Nothing is lost by that,
and the same rename again finishes it.

The tree draws 8 sets deep at most. A rename or a delete works on the
whole path all the same, so what lies deeper is not cut off in the file. A
set typed deeper than 8 is refused, since it could not be shown.

## Written behind the window

Each collection's file is flushed to the disk before it takes the old
one's name. For a set of 1,000 collections, 50 frames each, that held the
window 6.8 s for a rename and 7.1 s for a delete (a Mac's own SSD,
a debug build), nearly all of it the flushes. Those two now write on a
thread (`collections/writer.rs`), and hold it 62 ms and 66 ms.

The pane shows the change at once, and the files follow. A file is in one
place at a time. A save or a delete of a collection whose file is still
waiting takes it off the writer first, or waits for the one file being
written, so an older write never goes over a newer one, and a collection
deleted meanwhile does not come back. A file another editor changed since
it was read is handed back, and joined by the usual save.

The copies beside the frames go out once the writer is done. A quit waits
for the files as it does for the edits: while they keep moving, and 5 s
past the last one that did.

## Two sets becoming one

Once two sets are one, nothing says which collection came from which, so
no rename splits them again. What cannot be undone is always asked first:

- A rename to a set there already turns the sheet into the question
  ("Merge Clients into Work?"). Cancel or Escape leaves both as they were.
- A delete moves the sets inside up a level, where one may meet a set of
  its own name. The sheet that asks about the delete says so.

The Enter that answers the name does not answer the question when it is
held down: the sheet takes no key's repeat as an answer.

## Empty sets

A set with a collection in it needs no record. An empty one does: New
set... makes one, and a set whose last collection is moved, renamed, or
deleted out of it now stays, where before it went. It goes when it is
deleted.

The empty ones are named in `sets.txt`, one path a line, in the library's
`collections/` folder beside `recent.txt`. That is the library's and not
the settings', so every window on one library has the same sets. An older
build passes the file over and doesn't show the empty sets. It holds the
least that says it: a set that fills drops its line at the next change,
and an empty set with another empty one in it needs none. With nothing to
name, the file is removed.

Another window may have written it since, so it is read again before each
write: the sets it gained are kept, and the ones it lost are dropped. If
it can't be read, or is over 1 MB, it is left as it is and the log says
so. It is not among the copies carried beside the frames, so an empty set
does not reach another computer through an archive.

## The menu and the sheet

New collection... and New set... ask for a name inside the set, as New
folder... does in FOLDERS.
The sheet's title names the set ("New collection in Projects") and the
field starts empty: `Japan` makes `Projects/Japan`, and `2027/Japan`
makes `Projects/2027/Japan`. A field filled with `Projects/` put the
set's path where only the new name belongs. A name that won't do is said
on the sheet, which stays up.

A right-clicked row, a set's or a collection's, stays lit while its menu is
up. That says whose menu it is without the set's path at the top of the
menu, which a long path would widen.

The set a collection is made, renamed, or dragged into is opened, so what
was just done is in sight. The open sets follow a rename and a delete. An
empty set has no triangle.

## The drag

A press on a collection's row that moves more than 6 px is a drag. The row
under the pointer picks the set: a set's row is that set, and a
collection's row the set it is in. The header, and a row's depth past the
last row, are the top level; without them, a list with every collection in
a set would have no way out of one. The place it would go is lit. Let go
anywhere else, nothing moves. Sets don't drag; a rename moves one.

A drag held within a row and a half of the top or the bottom of the rows
in sight scrolls them, faster the nearer the edge, up to 12 px each 16 ms.
A timer does it, since nothing else moves while the pointer is still, and
after each step the place under the pointer is worked out again.

Esc puts a drag back, as it does a frame's or a section's, and the
release after it is neither a drop nor a click.

A drag ends with nothing moved when rows come or go under it, since the
row it began on may be another collection's by then.
