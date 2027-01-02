# Ratings, flags, labels, keywords, and turns on versions

A photographer can pick a print and reject another crop of the same raw.
This changes the shared marks decision in §309. A new version takes
its source's marks and turn once. An older sidecar supplies the original's
values for each version missing them. An explicit empty set of keywords
or zero turn must survive a later change to the original.

Each version keeps these fields and their change times beside its line
in the same `.gcd`. The file's write floor protects them from older
writers. The index mirrors them so the grid can filter and show a version
before opening its sidecar. Each selected cell takes the change, and each
file is saved once. A queued change to a deleted version has no target.

The original supplies the XMP beside the raw and decides whether the file
moves to rejects. An export uses the selected version. The turn travels
with the edit so its crop and masks keep their orientation on a swap.
