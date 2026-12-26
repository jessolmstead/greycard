# Library and Develop in the top bar

The module strip was a 48 px column on the left, from the top bar down
to the filmstrip, holding two icons and, pinned at its foot, the
Settings gear. It was the first step of the interface rework (§858,
discussion 303), and it cost every view that width at every moment for
two buttons, while the bar above it had room to spare and the switch is
a thing one reaches for rarely. The strip is gone; Library and Develop
sit in the middle of the top bar, lit for the one showing, and Settings
stays where it already was, in the menu (`Ctrl+,`, and the Mac's
application menu).

## What moved

- `MODULES` in `sidebars.rs` fills the top bar's switch, a `groupbox`
  named Modules for a screen reader, its buttons the same `StripIcon`
  the strips use, so hover text, keys (Ctrl+1, Ctrl+2) and the lit state
  are unchanged. Back and forward keep the left end; the bar's own close
  keeps the right.
- The module strip, its model `module-foot`, and the Settings entry it
  pinned are gone. The tool strip on the right is untouched, and F9 and
  the View menu keep it alone: the menu's Side strips is now Tool strip.

## The layout it leaves

With no strip, the left panel and the filmstrip start at the window's
left edge, and so do their handles: `foot-l` is gone, `edge-l` is the
left panel's handle or nothing, and the tab order is unchanged. The
window's least width loses the 48 px it held for the strip, which is the
gain the rework's later steps were to weigh (§858).

## A file from before

A saved `settings.json` may hold `bars.<view>.modules` and
`bars.<view>.kept.modules`. The fields are no longer written and a file
that has them still reads: they are ignored, as an unknown key would
be, and every other part of the layout loads as it did. A hand's F9
memory of the module strip is lost, which is what hiding a strip that no
longer exists amounts to.

## What it leaves

One string less, Show modules, and two more, Tool strip and Hide top
bar, the bar's own close (`a-button-for-the-top-bar.md`). The keys
sheet's F9 line reads Toggle the tool strip. No key changes, and Ctrl+1
and Ctrl+2 still switch the workspace.
