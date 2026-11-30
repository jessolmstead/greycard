//! Auto base from roll: the roll sheet and the measurement behind
//! it.
//!
//! The sheet lists the selection's frames, each with a checkbox.
//! Measure develops each frame in the measurement to the picture
//! the conversion would read, and takes the trimmed median of their
//! bases and points ([`greycard_engine::roll`]), on a thread: a roll
//! of 36 raw scans takes a while to develop, and the window must
//! stay live. When it lands, the measurement is laid on the open
//! frame's edit and the Negative section is synced over the rest of
//! the roll, a frame left out included: exclusion is from the
//! measurement, not from the roll.

use std::path::PathBuf;
use std::rc::Rc;

use greycard_core::develop::roll::RollMeasurement;
use greycard_edit::Edit;
use greycard_edit::preset::{Choice, Section};
use slint::ComponentHandle;
use slint::{ModelRc, VecModel};

use crate::panel::browser::chosen_frames;
use crate::panel::edit::{read_edit, record_panel, show_edit};
use crate::panel::sync::{frame_name, sync_now};
use crate::settings::SyncShift;
use crate::worker::Worker;
use crate::{App, CarryRow, Shared, State, tr};

/// The roll sheet's state, in `Sheets`: the roll's frames and
/// whether each is in the measurement, and whether a measurement is
/// out on its thread.
#[derive(Default)]
pub(crate) struct Roll {
    /// The roll's frames, in the selection's order: the row's frame
    /// index and whether it is in the measurement.
    pub(crate) frames: Vec<(usize, bool)>,
    /// A measurement out on its thread.
    pub(crate) measuring: bool,
}

/// The roll's frames, as the sheet lists them: the selection's
/// frames whose sidecar is in, the open frame among them, each in
/// the measurement until unchecked. A frame whose sidecar is not in
/// is not listed: it cannot be measured, and the sheet says how
/// many were left out for it.
fn roll_frames(st: &State) -> (Vec<(usize, bool)>, usize) {
    let mut frames = Vec::new();
    let mut unloaded = 0;
    for c in chosen_frames(st) {
        if crate::rows::is_loaded(st, c) {
            frames.push((c, true));
        } else {
            unloaded += 1;
        }
    }
    (frames, unloaded)
}

/// Put the sheet's rows and its words on the window.
fn show_roll(st: &State, app: &App) {
    let roll = &st.sheets.roll;
    let rows: Vec<CarryRow> = roll
        .frames
        .iter()
        .enumerate()
        .map(|(i, &(c, on))| CarryRow {
            label: frame_name(st, c).into(),
            a11y: frame_name(st, c).into(),
            key: format!("frame.{c}").into(),
            state: if on { 2 } else { 0 },
            col: 0,
            line: i as i32,
            sub: 0,
            kind: 1,
            ..CarryRow::default()
        })
        .collect();
    let n = roll.frames.len();
    let included = roll.frames.iter().filter(|(_, on)| *on).count();
    app.set_roll_rows(ModelRc::new(VecModel::from(rows)));
    app.set_roll_lines(n as i32);
    app.set_roll_text(
        tr!(
            "Measure the base and the black and white points from {included} of {n} frame."
                | "Measure the base and the black and white points from {included} of {n} frames."
                    % n,
            included = included
        )
        .into(),
    );
}

/// Whether a tool is in hand, as the window has it: the sheet is
/// not opened over one.
fn tool_in_hand(app: &App) -> bool {
    !app.get_placing().is_empty()
        || !app.get_picking().is_empty()
        || !app.get_guide_mode().is_empty()
}

pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    // The Negative section's button asks for the sheet; the sheet
    // itself is opened by `on_roll_open_asked` below.
    {
        let app_weak = app.as_weak();
        app.on_negative_auto_base_from_roll(move || {
            if let Some(app) = app_weak.upgrade() {
                app.invoke_roll_open_asked();
            }
        });
    }
    // The Negative section's "Auto base from roll": the sheet over
    // the selection.
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_roll_open_asked(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let mut st = state.borrow_mut();
            if crate::panel::queue_view::refused(&st, "a roll measurement") {
                return;
            }
            if tool_in_hand(&app) {
                app.set_status(tr!("put the tool down first (Esc), then measure the roll").into());
                return;
            }
            if st.current.is_none() {
                return;
            };
            let edit = read_edit(&app, &st.develop.edit, st.develop.target);
            if !edit.negative.enabled {
                app.set_status(tr!("turn the Negative section on first").into());
                return;
            }
            if edit.negative.film_type.known() == greycard_edit::FilmType::Slide {
                app.set_status(tr!("a slide has no base to measure").into());
                return;
            }
            let (frames, unloaded) = roll_frames(&st);
            if frames.is_empty() {
                app.set_status(tr!("choose the roll's frames: Ctrl+click or Shift+click").into());
                return;
            }
            st.sheets.roll.frames = frames;
            st.sheets.roll.measuring = false;
            show_roll(&st, &app);
            if unloaded > 0 {
                app.set_status(
                    tr!(
                        "{unloaded} chosen frame was not loaded, and is not in the roll."
                            | "{unloaded} chosen frames were not loaded, and are not in the roll."
                                % unloaded,
                        unloaded = unloaded
                    )
                    .into(),
                );
            }
            app.set_roll_open(true);
        });
    }
    // The sheet's checks: a row, and all of them.
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_roll_row_toggled(move |i| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let mut st = state.borrow_mut();
            if let Some(frame) = usize::try_from(i)
                .ok()
                .and_then(|i| st.sheets.roll.frames.get_mut(i))
            {
                frame.1 = !frame.1;
                show_roll(&st, &app);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_roll_all(move |on| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let mut st = state.borrow_mut();
            for frame in &mut st.sheets.roll.frames {
                frame.1 = on;
            }
            show_roll(&st, &app);
        });
    }
    // Measure: the measurement out on its thread, the sheet staying
    // up with its progress until it lands.
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_roll_measured(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let mut st = state.borrow_mut();
            if st.sheets.roll.measuring {
                return;
            }
            let Some(from) = st.current else {
                return;
            };
            let frames: Vec<(PathBuf, Edit, bool)> = st
                .sheets
                .roll
                .frames
                .iter()
                .filter_map(|&(c, on)| {
                    let path = st.path_at(c)?.clone();
                    let edit = st.line(c).map(|l| l.current().clone())?;
                    Some((path, edit, on))
                })
                .collect();
            if !frames.iter().any(|(_, _, on)| *on) {
                app.set_status(tr!("check at least one frame in").into());
                return;
            }
            let targets: Vec<usize> = st
                .sheets
                .roll
                .frames
                .iter()
                .map(|&(c, _)| c)
                .filter(|&c| c != from)
                .collect();
            st.sheets.roll.measuring = true;
            app.set_roll_measuring(true);
            app.set_status(tr!("measuring the roll…").into());
            drop(st);
            // The callback may run again, so the thread gets a clone
            // of the weak handle, not the one it captured.
            let app_weak = app_weak.clone();
            std::thread::spawn(move || {
                let inputs: Vec<greycard_engine::roll::RollFrameInput<'_>> = frames
                    .iter()
                    .map(|(path, edit, on)| greycard_engine::roll::RollFrameInput {
                        path,
                        edit,
                        included: *on,
                    })
                    .collect();
                let measurement = greycard_engine::roll::measure_roll(&inputs, 0, None);
                let _ = slint::invoke_from_event_loop(move || {
                    let (Some(app), Some(state), Some(worker)) = (
                        app_weak.upgrade(),
                        crate::STATE.with(|s| s.borrow().clone()),
                        crate::WORKER.with(|w| w.borrow().clone()),
                    ) else {
                        return;
                    };
                    land_roll(&state, &app, worker.as_ref(), from, targets, measurement);
                });
            });
        });
    }
    // The Negative section's "Auto color" button: the balance from
    // the frame's histogram, or from the roll median where the
    // selection holds more than one frame. A button the user
    // presses, never an automatic step on import: nothing about a
    // negative is decided on its own. The measurement runs out on
    // its thread, like the roll's, and lands the same way: on the
    // open frame's edit, recorded for undo, and the Negative
    // section synced over the rest of the roll.
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_negative_auto_color(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let mut st = state.borrow_mut();
            if crate::panel::queue_view::refused(&st, "auto color") {
                return;
            }
            if tool_in_hand(&app) {
                app.set_status(tr!("put the tool down first (Esc), then set auto color").into());
                return;
            }
            let Some(from) = st.current else {
                return;
            };
            let edit = read_edit(&app, &st.develop.edit, st.develop.target);
            if !edit.negative.enabled {
                app.set_status(tr!("turn the Negative section on first").into());
                return;
            }
            if edit.negative.film_type.known() != greycard_edit::FilmType::ColorNegative {
                app.set_status(tr!("auto color is for color negatives").into());
                return;
            }
            // The selection, the open frame among it: one frame
            // measures its own histogram, more take the roll median.
            // A frame whose sidecar is not in cannot be measured,
            // so the open frame alone is the floor.
            let (rows, _) = roll_frames(&st);
            let targets: Vec<usize> = rows
                .iter()
                .map(|&(c, _)| c)
                .filter(|&c| c != from)
                .collect();
            let mut frames: Vec<(PathBuf, Edit, bool)> = rows
                .iter()
                .filter_map(|&(c, on)| {
                    let path = st.path_at(c)?.clone();
                    let edit = st.line(c).map(|l| l.current().clone())?;
                    Some((path, edit, on))
                })
                .collect();
            if frames.is_empty() {
                let Some(path) = st.path_at(from).cloned() else {
                    return;
                };
                frames = vec![(path, edit.clone(), true)];
            }
            app.set_status(tr!("measuring auto color…").into());
            drop(st);
            let app_weak = app_weak.clone();
            std::thread::spawn(move || {
                let inputs: Vec<greycard_engine::roll::RollFrameInput<'_>> = frames
                    .iter()
                    .map(|(path, edit, on)| greycard_engine::roll::RollFrameInput {
                        path,
                        edit,
                        included: *on,
                    })
                    .collect();
                let balance = greycard_engine::roll::auto_color_roll(&inputs, 0, None);
                let _ = slint::invoke_from_event_loop(move || {
                    let (Some(app), Some(state), Some(worker)) = (
                        app_weak.upgrade(),
                        crate::STATE.with(|s| s.borrow().clone()),
                        crate::WORKER.with(|w| w.borrow().clone()),
                    ) else {
                        return;
                    };
                    land_auto_color(&state, &app, worker.as_ref(), from, targets, balance);
                });
            });
        });
    }
}

/// Where a measurement lands, on the window's thread: on the open
/// frame's edit, and the Negative section synced over the rest of
/// the roll.
fn land_roll(
    state: &Rc<Shared>,
    app: &App,
    worker: &Worker,
    from: usize,
    targets: Vec<usize>,
    measurement: Option<RollMeasurement>,
) {
    let mut st = state.borrow_mut();
    st.sheets.roll.measuring = false;
    app.set_roll_measuring(false);
    let Some(measurement) = measurement else {
        app.set_roll_open(false);
        app.set_status(tr!("nothing measured: no frame of the roll developed").into());
        return;
    };
    // Lay the measurement on the open frame's edit, and record it:
    // the sync below reads the panel's edit as its source.
    let target = st.develop.target;
    let mut edit = read_edit(app, &st.develop.edit, target);
    edit.negative.apply_roll(&measurement);
    st.develop.edit = edit.clone();
    show_edit(&st, &edit, app, target);
    let _ = record_panel(&mut st, app);
    drop(st);
    sync_now(
        state,
        app,
        worker,
        from,
        &targets,
        &Choice::whole(&[Section::Negative]),
        SyncShift::default(),
    );
    let mut st = state.borrow_mut();
    st.sheets.roll.frames.clear();
    drop(st);
    app.set_roll_open(false);
    // The black and white points are on the panel's auto line; the
    // status says the base and how far the roll went: the frames
    // the measurement ran over, not the frames it was laid on,
    // which include the ones left out of it.
    app.set_status(
        tr!(
            "Auto base from roll: base {r}, {g}, {b}, over {n} frame."
                | "Auto base from roll: base {r}, {g}, {b}, over {n} frames." % measurement.frames,
            r = format!("{:.2}", measurement.base[0]),
            g = format!("{:.2}", measurement.base[1]),
            b = format!("{:.2}", measurement.base[2])
        )
        .into(),
    );
}

/// Where an auto color lands, on the window's thread: the balance
/// on the open frame's edit, recorded for undo, and the Negative
/// section synced over the rest of the roll, as a roll measurement
/// lands. Nothing measured is a status line, not a silent no-op.
fn land_auto_color(
    state: &Rc<Shared>,
    app: &App,
    worker: &Worker,
    from: usize,
    targets: Vec<usize>,
    balance: Option<[f32; 3]>,
) {
    let Some(balance) = balance else {
        app.set_status(tr!("nothing measured: no frame of the roll developed").into());
        return;
    };
    let mut st = state.borrow_mut();
    // Lay the balance on the open frame's edit, and record it: the
    // sync below reads the panel's edit as its source, and the
    // record is what undo takes back.
    let target = st.develop.target;
    let mut edit = read_edit(app, &st.develop.edit, target);
    edit.negative.balance = balance;
    st.develop.edit = edit.clone();
    show_edit(&st, &edit, app, target);
    let _ = record_panel(&mut st, app);
    drop(st);
    sync_now(
        state,
        app,
        worker,
        from,
        &targets,
        &Choice::whole(&[Section::Negative]),
        SyncShift::default(),
    );
    app.set_status(
        format!(
            "Auto color: balance {:+.2}, {:+.2}, {:+.2} EV.",
            balance[0], balance[1], balance[2]
        )
        .into(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Auto color lands the balance on the open frame's edit and
    /// syncs the Negative section over the roll, and the status
    /// names the balance it set.
    #[test]
    fn auto_color_lands_the_balance_and_syncs_the_roll() {
        let app = crate::testing::window(3);
        let (state, worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        app.invoke_select(0);
        let mut open = Edit::default();
        open.negative.enabled = true;
        open.negative.film_type = greycard_edit::FilmType::ColorNegative;
        open.negative.base = [0.70, 0.40, 0.25];
        open.negative.base_source = greycard_edit::BaseSource::Sampled;
        open.negative.exposure = 1.5;
        show_edit(&state.borrow(), &open, &app, None);
        state.borrow_mut().develop.edit = open.clone();
        land_auto_color(&state, &app, &worker, 0, vec![1, 2], Some([0.5, 0.0, -0.3]));
        let st = state.borrow();
        assert_eq!(
            st.develop.edit.negative.balance,
            [0.5, 0.0, -0.3],
            "the open frame"
        );
        for c in [1, 2] {
            assert_eq!(
                st.line(c).unwrap().current().negative.balance,
                [0.5, 0.0, -0.3],
                "frame {c}"
            );
        }
        assert!(
            app.get_status()
                .contains("Auto color: balance +0.50, +0.00, -0.30 EV."),
            "{}",
            app.get_status()
        );
        // And nothing measured is a status line, with the balance
        // left as it was.
        drop(st);
        land_auto_color(&state, &app, &worker, 0, vec![1, 2], None);
        assert!(
            app.get_status().contains("nothing measured"),
            "{}",
            app.get_status()
        );
        assert_eq!(
            state.borrow().develop.edit.negative.balance,
            [0.5, 0.0, -0.3],
            "no measurement leaves the balance alone"
        );
    }

    /// A frame left out of the measurement still takes the roll's
    /// lay: the sheet's targets are every frame but the open one,
    /// checked or not, and the sync lays the Negative section over
    /// all of them. The measurement ran over two frames; the third
    /// was left out, and takes the base all the same.
    #[test]
    fn a_frame_left_out_of_the_measurement_still_takes_the_roll_base() {
        let app = crate::testing::window(3);
        let (state, worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        app.invoke_select(0);
        // The open frame, Negative on with a sampled base of its own.
        let mut open = Edit::default();
        open.negative.enabled = true;
        open.negative.film_type = greycard_edit::FilmType::ColorNegative;
        open.negative.base = [0.70, 0.40, 0.25];
        open.negative.base_source = greycard_edit::BaseSource::Sampled;
        open.negative.exposure = 1.5;
        show_edit(&state.borrow(), &open, &app, None);
        state.borrow_mut().develop.edit = open.clone();
        // The other frames, each with a base of its own: frame 2's
        // is far from the roll's, so the lay is visible on it.
        {
            let mut st = state.borrow_mut();
            let mut one = Edit::default();
            one.negative.enabled = true;
            one.negative.base = [0.60, 0.60, 0.60];
            one.negative.base_source = greycard_edit::BaseSource::Sampled;
            st.sidecars[1].record(one);
            let mut two = Edit::default();
            two.negative.enabled = true;
            two.negative.base = [0.95, 0.95, 0.95];
            two.negative.base_source = greycard_edit::BaseSource::Sampled;
            st.sidecars[2].record(two);
        }
        let measurement = RollMeasurement {
            base: [0.78, 0.49, 0.29],
            black: [0.04, 0.05, 0.06],
            white: [1.88, 1.90, 1.92],
            frames: 2,
        };
        land_roll(&state, &app, &worker, 0, vec![1, 2], Some(measurement));
        let st = state.borrow();
        for c in [1, 2] {
            let negative = &st.line(c).unwrap().current().negative;
            assert_eq!(negative.base, [0.78, 0.49, 0.29], "frame {c}");
            assert_eq!(
                negative.base_source,
                greycard_edit::BaseSource::Roll,
                "frame {c}"
            );
            assert_eq!(
                negative.roll_points(),
                Some(([0.04, 0.05, 0.06], [1.88, 1.90, 1.92])),
                "frame {c}"
            );
        }
        // And the status counts the frames measured, not the frames
        // laid on: two, with the third left out.
        assert!(
            app.get_status().contains("over 2 frames"),
            "{}",
            app.get_status()
        );
    }
}
