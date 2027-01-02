# Frames dragged into a collection (2026-12-27)

A frame dragged from the grid or the filmstrip and let go on a
collection's row in COLLECTIONS goes into that collection, as Add to
collection puts it there. The drag carries the selection when the frame
pressed is in it, and the frame alone when it is not, as a drag onto a
folder does. Nothing moves on disk. Asked for in discussion 862.

## The drag

The grid and the filmstrip already drag frames onto the folders and the
roots, through the window's `FrameDrag`: the pointer, and the row or root
under it. A collection is one more target there, by its id. The pane
finds the row under the pointer as the folders' pane does, and lights it.
A release asks for a folder, then a root, then a collection; they are in
different panes, so no two are ever set at once. Esc puts the drag back,
as before.

A smart collection takes nothing, since its filter says what it holds.

In a collection's own order the same drag moves a frame within the grid.
Over a collection's row the grid shows no place for it, and the release
adds.

## The words

The label beside the pointer says "Add 3 frames to Picks" over a
collection, against "Move 3 frames to 2026" over a folder, so which of the
two a release does is plain before it.

The two counts differ. A move counts files, and leaves out those on a
drive that is away. An add counts frames: two versions of one picture are
two, and one that is away goes in too, since the index knows its hash.

## The adding

The drop goes through `add_to`, the path of the menu's Add to collection.
A frame in already moves its hint to this copy, the status line says how
many went in, the collection becomes the one B adds to, and an open view
of it is read again.

## Scrolling under the drag

A drag held within a row and a half of the top or the bottom of the rows
in sight scrolls them, faster the nearer the edge, up to 12 px each 16 ms.
A timer does it, since nothing else moves while the pointer is still, and
after each step the row under the pointer is worked out again.

## How long it takes

Measured on a Mac in a debug build, the test backend drawing nothing:

- 5,004 frames let go on a collection hold the window 96 ms, and 101 ms
  when all are in it already. One frame takes 37 ms, so most of the rest
  is the frames' own lookups and the longer file.
- The count for the label takes 0.7 ms with 5,004 chosen, and is asked
  once as the drag comes over a collection.
- A pointer moved over 1,000 collections takes 0.2 ms a move, and a step
  of the scroll 0.06 ms.

So the drop writes its one file on the window's thread, as Add to
collection does. The scroll's speed has a limit, 750 px a second: from
the first of 100 collections to the last is 3 s, and of 1,000, 32 s.

## Not tested

The filmstrip's drop has no test with a pointer, only one through its
callback. It was tried by hand in the running app on a Mac.
