# Auto vertical perspective correction

Issue: https://github.com/jessolmstead/greycard/issues/1267

A second button beside Auto in the Perspective section, labeled "Auto
vertical", sets only the turn and the vertical tilt from the picture's
upright lines. The horizontal tilt and the shear stay as they are,
whether they were set by hand or left at their defaults.

## Why

The existing Auto button sets the turn, the vertical tilt, the
horizontal tilt, and the shear all at once from the picture's lines.
For architectural and landscape photos where the horizontal lines are
already level or deliberately tilted, only the verticals need
correcting. Auto vertical leaves the horizontal geometry alone.

## How

The shared apply path in `perspective_apply_impl` takes a
`vertical_only` flag. Which point `auto_perspective` reads as the level
family's depends on the geometry's quarter turns: `along_y` is level on
an even number of turns, `along_x` on an odd one. The drop is made
there, before the geometry is asked. After the geometry comes back, the
horizontal tilt and the shear are overridden with the panel's current
values.

When no upright lines are found, the status line says so and points to
the Verticals guide, rather than the generic "no long straight lines"
message that Auto shows.
