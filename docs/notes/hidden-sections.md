# Hidden sections on Edit and Effects

Edit has eighteen sections and Effects six, and both keep growing. Most
people use a handful of them, and scroll past the rest on every frame.
Settings, Editing, DEVELOP TABS lists Edit's and Effects' sections, each
with a switch, and a hidden one takes no room on its tab.

Hiding is the panel's alone, as the order of the sections is. A hidden
section's values still develop, and a preset, a paste, or an older
sidecar still sets them. So nothing hidden ever hides an edit: a hidden
section that holds one is drawn on its tab all the same, faded, in a
dashed box, and marked Hidden, and it is gone again once the edit is
undone. Without that, an edit arriving from a preset would change the
picture with no control on screen to take it back. It is marked, not
just shown, because it is there for its edit and not by choice, and
otherwise hiding it would look as if it had not worked.

Favorites draws every section starred for it, hidden or not, so a
starred section with an edit needs no marking on its own tab. A
dropper's button must be on the panel while the dropper is armed, so
W with White balance hidden draws the section, marked, until the pick
is done or put down; hiding a section while the panel shows its tab
lets go what it held there, as unstarring does on Favorites.

The stack keeps a slot for each section in the order, hidden or not,
and the slot draws nothing for a hidden one. A drag on the tab then
still names places in the order the settings keep. Every picture
section's `if` asks one function, `shows(view, section)`, so what a tab
draws is decided in one place. Settings keeps the hidden sections by
view, written as each switch is flipped, so a second window closing
later does not put its old list back.

Film's two sections are the negative's conversion and the print, which
every frame needs, so they are never hidden; nor are Crop's, Masks', or
Retouch's, which belong to tools on the picture. Hiding whole tabs,
custom tabs, and the tabs' order are later steps of discussion 788.
