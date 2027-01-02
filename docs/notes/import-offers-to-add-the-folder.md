# Import offers to add its folder to the library

**To** takes any folder, in the library or not (see "Import's To lists
the roots"). Importing outside the library is a real use: copying a
card to someone else's drive, or to a temporary place, should not add
that folder to the library. But a user can also import into a folder on
their own drive without noticing that it is in no root, then look for
the frames in Library and not find them (issue 898). So when the folder
is in no root the menu says so, and offers to add it.

**A switch, off.** A root is indexed and watched with everything in
it, which can be far more than the import, so it is added only when
asked for, and the line under the switch says as much once it is on.
The choice is not remembered. It is about one folder, so it is off
again when **To** changes and when the menu opens.

**When it shows.** Only for a folder in no root. A root, or a folder
inside one, is in the library already, an archive included, and the
usual import into a root keeps the menu as short as it was. A folder
that is not there has no offer either: the menu says it is missing,
and Import is off.

**A folder that holds roots.** Adding it would take the place of the
roots inside it, and they would lose their names and archive marks.
That is too much for an import to do on the side, so the switch is
greyed and the line under it says why. **Add a root...** in Library
still does it. The roots are checked again as the import starts, in
the roots file as it is on disk then, since one can be added behind
the open menu or by another window.

**Which folder.** The **To** folder itself, not the folders that the
**Folders** pattern makes in it: a root a day is not what anyone
wants. It is added by its path with the links resolved, as every root
is. The thread that looks at whether the folder is there finds that
path, so starting the import asks the disk nothing more about it.
Until it answers, the offer goes by the path as it was chosen, so that
the rows under it do not jump each time **To** changes.

**When it is added.** As the import starts, not when it ends, so the
frames of an import that is stopped or fails partway are in the
library too. The first look at the new root can pass a folder before
the import has written to it. The look that follows once the root is
watched finds those frames, and so does the one over the import's own
folders when it ends.

**When it cannot be added,** the import goes on: the frames matter
more. The line at the import's end says that the folder was not added,
and why. It is said there and not at the start, where the progress of
the import would replace it at once.
