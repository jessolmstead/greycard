# Alt erases with the brush

Cleaning up a painted edge meant going to the brush row for **Erase**, then back to **Add**, for every slip. Holding **Alt** (Option on a Mac) as a stroke starts makes that stroke an Erase. The row is left alone, so letting go is enough to paint again.

It is Erase rather than Subtract. Erase clears only the brush's own strokes, so it takes a slip back and touches nothing else. Subtract also cuts the shapes above the brush, which a quick cleanup should not do.

The operation is read at the press and kept for the whole stroke, in the cursor too. A stroke has one operation in the sidecar, and a key let go a moment early should not turn an Erase into paint. An Alt+Shift+click erases in a straight line from the last stroke's end.

Some Linux desktops take Alt and a drag to move the window. Holding **Ctrl+Alt** works around that, as it does for a Linear's end line. Only Alt is checked, so no separate binding is needed.

The cursor follows Alt with the pointer still. Slint's key events cannot tell it: a menu or a text field with the keyboard keeps its keys to itself, a button passes on only the press, and an Alt already held when the window gets the keyboard is never reported. Alt is read from the window's own events instead (`side_buttons.rs`), before Slint gives them to a control. The minus sits beside the pointer, clear of the crosshair, and shows for the row's own Erase too, since the stroke is the same.

On Windows, letting go of Alt with no other key pressed gives the keyboard and the mouse to the window's menu bar. The window then gets no pointer events and is not redrawn, so the cursor stays an Erase until the menu closes. That one request for the menu is dropped if the brush was over the view when Alt went down, when the key repeated, or when it was let go (`window_fit/alt_menu.rs`). §1007 suggests sending an unassigned key for the wheel's case. That does not suit the brush, which has nothing to send it after when Alt is only tapped. Alt opens the menu bar as usual anywhere else, and F10, Alt+Space, and Alt with a menu's letter are not affected.

On Linux, a tap of Alt opens the menu bar greycard draws itself, when that bar is hidden. The bar takes a row at the top of the window, so the picture moves under the brush. A tap does not open it if a mouse button is down at the press, or if the brush is over the view at the press or the release (`alt-tap-pressed` and `alt-tap-released` in `app.slint`). A bar already open still closes with a tap, and **Ctrl+M** still shows the bar.

A Quick Brush erases the same way. The settings it keeps for its next stroke come from the brush row, so they do not change.

The repair brushes are unchanged. They have no Erase.
