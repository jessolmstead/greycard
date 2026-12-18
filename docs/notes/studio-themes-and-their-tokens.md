# The Studio themes and their tokens (2026-12-03)

0.14.1 adds two themes, Studio and Studio Light, made after the Mac:
its greys and blue, cards for the develop sections, a toolbar that is
the title bar on the Mac. They were built over a week of reviews
against a design canvas, and most of what the reviews found was not a
wrong idea but drift: one label at 12 px beside another at 13, a gap
of 10 here and 12 there, a heading 27 px tall above one 33 px tall.
Each was a number typed at the site that needed it.

**One design system, and the code names it.** The themes' type scale,
colours, spacing, radii and fixed sizes are written down once, in the
design system under `docs/design/` (its values in `tokens.json`, its
rules in the README beside it), and each has a token in `ui/theme.slint`: `radius-group`,
`inset-panel`, `card-header`, `slider-row`, `sidebar-head` and the
rest. A site under a Studio theme names a token, never a number. A
value that is missing goes into the design system first, then into
`theme.slint`, then to its site, so a change is made once and every
site follows.

**The other themes keep their numbers.** Every Studio rule stands in
a `Theme.mac ? … : …` (the property kept its first name when the
themes were renamed from macOS, since the sites already say what they
draw) or behind `if Theme.mac`, so Charcoal, Grey, Light and Lambda
draw as before; a text style's token says both sizes
(`body-or-xs`: 13 px under Studio, `font-xs` elsewhere). The work was
checked against renders of the earlier tree, pixel for pixel, for
Charcoal and Light.

**Two tests hold it.** `crates/greycard-slint/tests/studio_tokens.rs`
scans the Slint files for a length or a colour written out where
only a Studio theme draws: the branch of a `Theme.mac ? … : …` it
takes, and the element under an `if` that holds only under one
(`if Theme.mac && …`, or a bool bound to `Theme.mac && …`, as the
checkbox's `box` is), as `tests/untranslated.rs` scans for words
outside `@tr`. A stroke's width (up to 2 px) passes; a size, a
gap, a radius or a colour fails with its file and line.
`tests/design_tokens.rs` reads `docs/design/tokens.json` and
`theme.slint` and fails where a token's value differs, dark or light,
or where the design system has a token the code neither holds nor
names as having none.

**Why not macOS.** The themes can be chosen on every system, where
"macOS" would promise a title bar and a font only the Mac has, and a
name that is a trademark is better left out of the product. A
settings file a test build wrote with the old names reads as the
Studio theme it named.
