# The display modes

Full screen was one state, toggled by F11 (§436), and on a Mac by the
window's green button alone. Photoshop cycles three modes, and this
follows it: the window, the screen with the menu bar, and the screen
with the picture alone. The cycle is Ctrl+Shift+F (`Cmd+Shift+F` on a
Mac); F11 keeps the native full screen it always had.

## The three modes

0. The window, as it was.
1. The screen with the menu bar. A borderless window over the screen's
   visible area: the menu bar and the Dock stay, the panels, the bars
   and the app's own menu bar stay, and the title bar and its buttons
   go.
2. The screen with the picture alone. Native full screen with what Tab
   puts away away.

There is a fourth state no menu item knows: a native full screen the
platform asked for, as a Mac's green button does, or F11. It is 3, and
the cycle's next step from it is the picture alone.

The mode is one number on the window, `display-mode`, and Rust puts the
frame it asks for (`full_screen::modes`). Mode 2 asks Tab's own rule for
its folds (`panes.rs`), so a panel put away by hand before the cycle is
still away when the cycle comes back. Leaving mode 2 puts back exactly
what Tab had put away, and nothing else.

## The screen with the menu bar

Slint has no visible frame of its own, so on a Mac the frame goes
through AppKit: the title bar and its buttons are hidden where they
stand, the content laid over them (`FullSizeContentView`, a
transparent title bar, a hidden title), and `NSWindow`'s
`setFrame:display:` carries the window over the main screen's own
frame, cut at the menu bar's height — about 1512 by 957 points on a
982-point screen, the Dock's line below and the menu bar above still
theirs. What AppKit settles on after its own constraints is told back
to winit and Slint, whose setters keep a window inside the visible
area and whose layout would otherwise leave the added room blank.

The borderless frame was tried first and taken back: AppKit refuses the
key window to one that has no border, which froze the interface as soon
as the mode was on, and the platform's `_NSGlassEffectWindow` on
macOS 26 drew its margins around what was meant to be the screen. The
window keeps its titled style, which is what keeps it answering the
keyboard.

The mode and the native full screen do not mix: a menu that leaves one
for the other leaves the borderless frame first, and F11 does the same
before it toggles, so the full screen is always the platform's.

Nor may a style mask change while macOS animates the Space away: it
crashes the process, with no panic and no crash report to say so. So a
mode 1 asked for as the window leaves full screen is put off — a flag
in `full_screen.rs` — until the resize that ends the animation says the
window is back, with a timer in case no resize comes. That is the menu's
path from a native full screen, which once died two milliseconds after
the toggle.

Leaving puts the title bar and its buttons back, then the maximized
state, the size and the place the window had, kept as each is entered.

## On F11

F11 keeps its meaning: the native full screen and back, in every view,
which is mode 3, not mode 1. Leaving full screen by any hand — F11, the
green button, a window manager's key — puts the mode back to 0 and the
bars back, because `changed full-screen` is where the window's own
state is read. On a Mac, where F11 is the system's Show desktop, the
cycle is the only way in by key.

## The menu

View gains Screen, with Standard, Full screen with menu bar and Full
screen, Adobe's names, checked for the mode showing. Ctrl+Shift+F
cycles through them: the menu items set one mode each and carry no
shortcut, since a menu shortcut would answer the cycle's own key
first. The checkmarks are
backed by properties like every other View item's, since Slint's own
activation writes `checked` and would break a binding.

## What it leaves

Modes 1 and 2 are not saved across runs, as Lightroom's are not: the
window opens as it was closed (§649), which is a size and a maximized
state. New strings: Screen, Standard, Full screen with menu bar, and
the keys sheet's line for Ctrl+Shift+F. The cycle does nothing under a
sheet or in a text field, as F11 and F5 do, and under the
lightbox it is F11's toggle alone, the lightbox having put the chrome
away already.
