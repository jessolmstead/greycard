# Edit in takes the selection

2026-12-30, issue 851, and the backlog's "Edit in with a set of frames".
Edit in handed over the frame right-clicked and no other. It now takes
the selection, as Export does, for two uses: a batch in a raw tool, and
several frames opened together in an editor or a stacker.

Which frames is the frame menu's own rule (`selection::right_click`): the
selection when the frame clicked is in it, that frame alone when not.
The menu says the count, as Export's item does.

For a TIFF app the frames are one export set, and the app is started once,
on every file written, when the last frame is done. Starting it at each
file would open the first while the rest are still exporting, and a tool
that opens a window a launch would open one a frame. A frame that failed
is left out, and the export's card says so. A set that a Stop cut short
starts nothing: part of a stack is not what was asked for. Each file is
watched for its own raw, as one always was.

For a raw app the hand-over already took a list. It gets the camera raws
of the selection, and is offered when there is one, whichever frame the
menu is over.

A large set is not asked about first, as Export does not ask either:
the menu says how many frames go, and a Stop on the export's card calls
it off.

What it leaves alone:

- The TIFFs stay where they are, whatever the app makes of them.
- An app is on the list once (§577), with one name and one set of
  arguments.
- The files go on the command line. A set too long for one
  (`LAUNCH_BYTES`) is still split into several starts.

The issue's next steps, each its own pull request, take up these three:
an app on the list more than once, the files as a list in a temporary
file, and one result for the set, with the TIFFs to the trash.
