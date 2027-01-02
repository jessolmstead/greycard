//! Shape row context menu actions (convert, duplicate, copy, paste, move)
//! and drag-to-reorder in the masks list.

use std::rc::Rc;

use greycard_edit::mask::{Component, Mask, Mode};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    brush_follows_choice, first_adds, name_first_shape, put_tool_down, shape_landed,
    shape_state_copied, shapes_renumbered, shown_as_one_step, taken_in,
};
use crate::panel::edit::read_edit;
use crate::{App, MasksState, ShapeAction, ShapeMode, Shared, State};

/// Sync `MasksState.modes` with how each shape in `mask` joins
/// ([`Component::joins`]).
pub(crate) fn show_modes(mask: Option<&Mask>, app: &App) {
    let modes: Vec<ShapeMode> = mask
        .map(|m| {
            m.components
                .iter()
                .map(|c| match c.joins() {
                    Mode::Add => ShapeMode::Add,
                    Mode::Subtract => ShapeMode::Subtract,
                    Mode::Intersect => ShapeMode::Intersect,
                })
                .collect()
        })
        .unwrap_or_default();
    app.global::<MasksState>()
        .set_modes(ModelRc::new(VecModel::from(modes)));
}

/// Number of shapes in mask `i`, or 0 if out of bounds.
fn shape_count(st: &State, i: usize) -> usize {
    let mask = st.develop.edit.adjustments.get(i);
    mask.map_or(0, |a| a.mask.components.len())
}

/// Disarm the active shape tool and snapshot current panel state before
/// mutating shapes. The change's caller puts the dropper down
/// ([`dropper_reshaped`]).
fn before_change(st: &mut State, app: &App) {
    put_tool_down(st, app);
    taken_in(st, app);
}

/// The chosen mask's shapes changed under the dropper in hand: a Color
/// mask's goes down, since it was picking for the shape chosen when it was
/// taken up, and any other only if its button is gone. Whether a develop is
/// due ([`crate::panel::viewport::dropper_down`]).
#[must_use]
pub(super) fn dropper_reshaped(st: &mut State, app: &App) -> bool {
    if app.get_picking() == "Range" {
        crate::panel::viewport::dropper_down(st, app)
    } else {
        crate::panel::viewport::dropper_off_panel(st, app)
    }
}

/// Move shape `from` to index `to` in the selected mask as a single history
/// step, updating cached learned-shape indices. Returns `true` if moved.
pub(crate) fn move_shape(st: &mut State, app: &App, from: usize, to: usize) -> bool {
    let Some(i) = st.develop.target else {
        return false;
    };
    let n = shape_count(st, i);
    if from >= n || to >= n || from == to {
        return false;
    }
    before_change(st, app);
    let a = &mut st.develop.edit.adjustments[i];
    let shape = a.mask.components.remove(from);
    a.mask.components.insert(to, shape);
    first_adds(&mut a.mask);
    let id = a.id;
    shapes_renumbered(st, id, |c| {
        Some(if c == from {
            to
        } else if from < to && c > from && c <= to {
            c - 1
        } else if to < from && c >= to && c < from {
            c + 1
        } else {
            c
        })
    });
    app.set_component(to as i32);
    shown_as_one_step(st, app);
    true
}

/// Insert `shape` into mask `i` after index `after` (or at the end if `None`)
/// as a single history step, selecting it. Forces `Mode::Add` when inserting
/// into an empty mask. Returns the inserted index.
fn insert_shape(
    st: &mut State,
    app: &App,
    i: usize,
    after: Option<usize>,
    mut shape: Component,
) -> Option<usize> {
    if i >= st.develop.edit.adjustments.len() {
        return None;
    }
    before_change(st, app);
    let a = &mut st.develop.edit.adjustments[i];
    let at = after.map_or(a.mask.components.len(), |c| {
        (c + 1).min(a.mask.components.len())
    });
    if a.mask.components.is_empty() {
        shape.mode = Mode::Add;
    }
    let kind = shape.shape.name();
    a.mask.components.insert(at, shape);
    name_first_shape(a, kind);
    let id = a.id;
    st.develop.fresh_mask = None;
    shapes_renumbered(st, id, |c| Some(if c >= at { c + 1 } else { c }));
    st.develop.target = Some(i);
    app.set_component(at as i32);
    shown_as_one_step(st, app);
    shape_landed(st, app);
    Some(at)
}

/// Append the clipboard shape to mask `i`. Returns `true` if pasted.
pub(crate) fn paste_into(st: &mut State, app: &App, i: usize) -> bool {
    let Some(shape) = st.sheets.shape_clipboard.clone() else {
        return false;
    };
    insert_shape(st, app, i, None, shape).is_some()
}

/// Handle a shape context-menu action on component `c` of the selected mask.
/// Returns `true` if the edit changed and the view needs a redraw.
fn shape_action(st: &mut State, app: &App, action: ShapeAction, c: usize) -> bool {
    let Some(i) = st.develop.target else {
        return false;
    };
    match action {
        ShapeAction::Copy => {
            // An older sidecar's masks are turned to fit once the frame is
            // measured. Until then no shape is copied, as Copy mask does.
            if let Some(cell) = st.current
                && crate::panel::browser::waits_on_shape(st, app, cell, "its shape was not copied")
            {
                return false;
            }
            let edit = read_edit(app, &st.develop.edit, st.develop.target);
            if let Some(shape) = edit
                .adjustments
                .get(i)
                .and_then(|a| a.mask.components.get(c))
            {
                st.sheets.shape_clipboard = Some(shape.clone());
                app.global::<MasksState>().set_shape_held(true);
            }
            false
        }
        ShapeAction::Paste => {
            let Some(shape) = st.sheets.shape_clipboard.clone() else {
                return false;
            };
            insert_shape(st, app, i, Some(c), shape).is_some()
        }
        ShapeAction::Duplicate => {
            let edit = read_edit(app, &st.develop.edit, st.develop.target);
            let Some((id, shape)) = edit
                .adjustments
                .get(i)
                .and_then(|a| Some((a.id, a.mask.components.get(c)?.clone())))
            else {
                return false;
            };
            let Some(at) = insert_shape(st, app, i, Some(c), shape) else {
                return false;
            };
            shape_state_copied(st, (id, c), (id, at));
            true
        }
        ShapeAction::Convert => {
            // The first shape in a mask always adds because nothing precedes it.
            if c == 0 || c >= shape_count(st, i) {
                return false;
            }
            // The panel's controls hold neither the mode nor the strokes, so
            // what is there now says whether there is anything to convert.
            let shape = &st.develop.edit.adjustments[i].mask.components[c];
            if !shape.clone().convert() {
                return false;
            }
            before_change(st, app);
            st.develop.edit.adjustments[i].mask.components[c].convert();
            shown_as_one_step(st, app);
            true
        }
        ShapeAction::Up if c > 0 => move_shape(st, app, c, c - 1),
        ShapeAction::Up => false,
        ShapeAction::Down => move_shape(st, app, c, c + 1),
        ShapeAction::Invert | ShapeAction::Hide | ShapeAction::Delete => false,
    }
}

/// Make a change to the masks or their shapes and show it. A tool in hand
/// goes down for the change. Afterward a placed part's pick of a person is
/// taken up again, or else the selected Brush, with Show overlay as it was if
/// a brush was in hand on the same mask before. `act` gives whether a develop
/// is due ([`crate::panel::viewport::dropper_down`]), or `None` when it
/// changed nothing.
pub(crate) fn change(state: &Shared, app: &App, act: impl FnOnce(&mut State) -> Option<bool>) {
    // The mask whose brush is in hand, by its id.
    let brush = |st: &State| {
        let placing = st.develop.placing.as_ref()?;
        let mask = st.develop.edit.adjustments.get(placing.index)?;
        (placing.kind.is_brush() && placing.component.is_some()).then_some(mask.id)
    };
    let (had_brush, picking, overlay) = {
        let st = state.borrow();
        (
            brush(&st),
            st.develop
                .choosing
                .as_ref()
                .is_some_and(|c| c.component.is_some()),
            (app.get_show_mask(), st.develop.show_mask_kept),
        )
    };
    let changed = act(&mut state.borrow_mut());
    let Some(develop) = changed else {
        return;
    };
    if picking {
        crate::panel::parts::rearm(&mut state.borrow_mut(), app);
    }
    brush_follows_choice(state, app);
    {
        let mut st = state.borrow_mut();
        if had_brush.is_some() && had_brush == brush(&st) {
            app.set_show_mask(overlay.0);
            st.develop.show_mask_kept = overlay.1;
        }
    }
    app.invoke_view_changed();
    if develop {
        app.invoke_develop_changed();
    }
}

pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    let masks = app.global::<MasksState>();
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        masks.on_part_action(move |action, c| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            match action {
                ShapeAction::Invert => return app.invoke_invert_shape_toggled(c),
                ShapeAction::Hide => return app.invoke_shape_toggled(c),
                ShapeAction::Delete => return app.invoke_delete_shape_at(c),
                _ => {}
            }
            change(&state, &app, |st| {
                shape_action(st, &app, action, c.max(0) as usize)
                    .then(|| dropper_reshaped(st, &app))
            });
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        masks.on_part_moved(move |from, to| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            if from < 0 || to < 0 {
                return;
            }
            change(&state, &app, |st| {
                move_shape(st, &app, from as usize, to as usize).then(|| dropper_reshaped(st, &app))
            });
        });
    }
}
