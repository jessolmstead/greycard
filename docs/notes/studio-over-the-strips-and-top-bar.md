# Studio over the strips and the top bar (2026-12-18)

The Studio themes (notes studio-themes-and-their-tokens, studio-inspector-as-rows) were drawn on 0.14's window: the panes
the window's height, a toolbar of their own across the top. 0.15 put
strips and a top bar round the workspace (§858): Library, Develop and
Settings on a strip at the left, Develop's tools on one at the right,
Jobs, Export and Help in the top bar, a head over each side pane and a
bar over the filmstrip. Studio is laid over that frame now rather than
beside it, so the two share one window and one set of behaviours;
everything below is under `Theme.mac`, and Charcoal, Grey, Light and
Lambda draw as master does, checked against renders of master's tree
pixel for pixel.

**The top bar is the toolbar.** It is the toolbar's height, the title
bar's on the Mac, where the traffic lights stand in it and its bare
ground moves the window (`TopBar.draggable`). Over its left and middle
lies `StudioBar` (`panel/studio-bar.slint`): the left pane's switch,
Library and Develop as one pill (the workspaces of §858, by their
names, so the keys and the words are the strip's), and in the middle the
folder with its path in Library, the frame with its folder and what it
was shot at in Develop. At the right, before the top bar's own row,
undo and redo in Develop, Settings, and the filmstrip's and the right
pane's switches. Export is master's icon and menu, the toolbar's
icons' size; a newer release is said in words, where the strip's arrow
in a circle read beside it as a second Export.

**No strips, no heads.** The strips' room (`foot-l`, `edge-r`) is
nothing under Studio, the edge handles of a pane put away are not
drawn, and neither are the panes' heads nor the bar over the
filmstrip: the toolbar shows and hides all three panes, and the space
goes to the picture. Develop's tools are a row of icons in the right
pane under the scopes (`StudioTools`), the one in use raised, a dot on
one whose settings are moved, Info last; its name and key at the
pointer.

**Library's bar is the grid's head.** Master's bar over the grid keeps
its filters, sort and size under Studio, on the grid's own grey with
no line under it, the filter tabs in a track as the toolbar's pill is;
the view switch is left out, the toolbar's workspaces and the keys
reaching the views.

**What Studio had that the frame now does.** The Fit menu moved into
the Navigator (§913) and the menus into the window (§907), so the
toolbar's Fit and the native menus' placing under a UI scale went:
nothing opens a native menu any more. The pop-up of a crowded segment
row is master's `IconChoice`, Studio's own combo box gone. The scope's
views still lie over its foot at the pointer only (note studio-inspector-as-rows).

**What the frame's sections needed.** Every section has its icon under
Studio (the color mixer, bloom, halation, diffusion, lens blur, film,
negative and the Library's view had none), and the eye of a folded one
stays while the pointer is on it: it is always there, clear while not
shown, since one taken away under the pointer took the row's hover with
it and came back at every move. The Info tab opens its metadata with
it, the one section the tab holds, which "One section open at a time"
had folded.
