//! Speed Edit (issue 375): a key held turns the wheel, a drag, or
//! the arrows into the setting it names, as Capture One's does.
//!
//! The window's keys arm it (`speed-held` in greycard-slint's
//! `ui/app.slint`): the chord the keys table binds to the setting
//! ([`crate::keys`]), named by its default wherever it is rebound,
//! and the arm answers whether the hold is on, for a setting whose
//! section is switched off arms nothing. The viewport sends the
//! wheel's and the drag's steps as `speed-stepped`, and the arrows
//! the key handler sends the same way. Each step writes the panel
//! property the setting's slider is bound to and asks the viewport
//! to preview it, as a slider's own change does (`view-changed`),
//! and the value is told under the picture on the status line. The
//! hold is a slider's for the history ([`crate::SliderHold`]):
//! nothing records while the key is down, and the rest when it goes
//! up, started over by the release, records the whole hold as one
//! step, as a slider let go is one. Space puts the value back as the
//! slider's own reset does, the white balance's the camera's As
//! shot; Esc returns what it was, and what the steps turned beside
//! it, As shot and the vignette's switch; a frame changed under the
//! hold drops it, as a slider's hold is dropped there
//! (`browser::open`).

use std::cell::RefCell;
use std::rc::Rc;

use slint::ComponentHandle;

use crate::i18n::text;
use crate::{App, Shared, marked};

/// A setting a held key adjusts.
struct Setting {
    /// The chord the keys table binds to it, and the one the key
    /// handler arms it by.
    chord: &'static str,
    /// Its name in the window's words, as its slider's label says it.
    name: &'static str,
    /// The slider's own on this frame: the range, the step of the
    /// wheel and the arrows, and the default Space puts back where
    /// the slider's reset is its default's. The white balance's is
    /// the frame's own: kelvin and Duv on a raw, mired and Duv past
    /// the picture's own white on one that is not (`color.slint`).
    range: fn(&App) -> (f32, f32, f32, f32),
    /// Whether the slider takes a hand: its section switched on.
    /// Color's are dead under the section's switch, as their sliders
    /// are; the vignette's a step reaches past, as its own change
    /// turns the switch on.
    live: fn(&App) -> bool,
    /// The panel property the slider is bound to.
    get: fn(&App) -> f32,
    set: fn(&App, f32),
    /// The value as the slider writes it on this frame.
    said: fn(&App, f32) -> String,
    /// What the setting's own slider's change does: the preview
    /// asked, and the white balance's its own besides (As shot off
    /// and the develop asked, as its sliders ask in `color.slint`).
    changed: fn(&App),
    /// What a cancel asks once the value and what the steps turned
    /// are back: the develop for the white balance, the view for the
    /// rest. Not the change, which would turn As shot off again as
    /// the sliders' own does.
    refreshed: fn(&App),
    /// The slider's own reset where it is not the default's: the
    /// white balance's is the camera's As shot, its double-click's
    /// (`wb-slider-reset`), and nothing without a camera white.
    reset: Option<fn(&App)>,
}

/// Light's, Color's, the white balance's, and the vignette's sliders.
/// Shift and the letter, Capture One's own where its letter was free:
/// its Q, W, and R are Exposure, Contrast, and Saturation, and those
/// letters here are Retouch, the white balance dropper, and Crop.
/// Midtones, Temperature, Tint, and the vignette's two ship on no key
/// (their chords here are their actions' names, read wherever the user
/// binds them): the letters Capture One has for the white balance
/// taken, and Midtones' own the mask's. The white balance's steps are its global sliders'
/// own on the kelvin and Duv, or on a picture that is not a raw mired
/// and Duv past its own white, and Space puts back what its sliders'
/// resets do: the camera's As shot for the white balance, the default
/// for the rest. The vignette's are their sliders' own, and a step
/// turns the section on, whose sliders cannot be moved under its
/// switch off; Esc turns it back off.
const SETTINGS: &[Setting] = &[
    Setting {
        chord: "Shift+Q",
        name: marked::tr!("Exposure"),
        range: |_| (-5.0, 5.0, 0.05, 0.0),
        live: |_| true,
        get: |a| a.get_exposure(),
        set: |a, v| a.set_exposure(v),
        said: |_, v| said_ev(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+W",
        name: marked::tr!("Contrast"),
        range: |_| (0.5, 2.0, 0.02, 1.0),
        live: |_| true,
        get: |a| a.get_contrast(),
        set: |a, v| a.set_contrast(v),
        said: |_, v| said_ratio(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+H",
        name: marked::tr!("Highlights"),
        range: |_| (-2.0, 2.0, 0.05, 0.0),
        live: |_| true,
        get: |a| a.get_highlights(),
        set: |a, v| a.set_highlights(v),
        said: |_, v| said_ev(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "speed-midtones",
        name: marked::tr!("Midtones"),
        range: |_| (-2.0, 2.0, 0.05, 0.0),
        live: |_| true,
        get: |a| a.get_midtones(),
        set: |a, v| a.set_midtones(v),
        said: |_, v| said_ev(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+N",
        name: marked::tr!("Shadows"),
        range: |_| (-2.0, 2.0, 0.05, 0.0),
        live: |_| true,
        get: |a| a.get_shadows(),
        set: |a, v| a.set_shadows(v),
        said: |_, v| said_ev(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+K",
        name: marked::tr!("Whites"),
        range: |_| (-2.0, 2.0, 0.05, 0.0),
        live: |_| true,
        get: |a| a.get_whites(),
        set: |a, v| a.set_whites(v),
        said: |_, v| said_ev(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+B",
        name: marked::tr!("Blacks"),
        range: |_| (-0.3, 0.3, 0.01, 0.0),
        live: |_| true,
        get: |a| a.get_blacks(),
        set: |a, v| a.set_blacks(v),
        said: |_, v| said_percent(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+R",
        name: marked::tr!("Saturation"),
        range: |_| (-1.0, 1.0, 0.01, 0.0),
        live: |a| a.get_color_enabled(),
        get: |a| a.get_saturation(),
        set: |a, v| a.set_saturation(v),
        said: |_, v| said_percent(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+V",
        name: marked::tr!("Vibrance"),
        range: |_| (-1.0, 1.0, 0.01, 0.0),
        live: |a| a.get_color_enabled(),
        get: |a| a.get_vibrance(),
        set: |a, v| a.set_vibrance(v),
        said: |_, v| said_percent(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "speed-temperature",
        name: marked::tr!("Temperature"),
        range: temperature_range,
        live: |_| true,
        get: |a| a.get_temperature(),
        set: |a, v| a.set_temperature(v),
        said: said_temperature,
        changed: a_step_of_the_white_balance,
        refreshed: |a| a.invoke_develop_changed(),
        reset: Some(reset_temperature),
    },
    Setting {
        chord: "speed-tint",
        name: marked::tr!("Tint"),
        range: tint_range,
        live: |_| true,
        get: |a| a.get_tint(),
        set: |a, v| a.set_tint(v),
        said: said_tint,
        changed: a_step_of_the_white_balance,
        refreshed: |a| a.invoke_develop_changed(),
        reset: Some(reset_tint),
    },
    Setting {
        chord: "speed-vignette-amount",
        name: marked::tr!("Amount"),
        range: |_| (-5.0, 5.0, 0.05, 0.0),
        live: |_| true,
        get: |a| a.get_vignette_amount(),
        set: |a, v| a.set_vignette_amount(v),
        said: |_, v| said_ev(v),
        changed: a_step_of_the_vignette,
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "speed-vignette-midpoint",
        name: marked::tr!("Midpoint"),
        range: |_| (0.0, 1.0, 0.01, 0.5),
        live: |_| true,
        get: |a| a.get_vignette_midpoint(),
        set: |a, v| a.set_vignette_midpoint(v),
        said: |_, v| said_midpoint(v),
        changed: a_step_of_the_vignette,
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
];

/// The Temperature slider's own on this frame: kelvins on a raw, and
/// mired past the picture's own white on one that is not (a JPEG, a
/// TIFF), whose white balance is an offset, its range the picture's
/// own (`color.slint`).
fn temperature_range(a: &App) -> (f32, f32, f32, f32) {
    if a.get_picture_open() {
        (
            a.get_picture_mired_min(),
            a.get_picture_mired_max(),
            1.0,
            0.0,
        )
    } else {
        (2000.0, 12000.0, 50.0, 5500.0)
    }
}

/// The Tint slider's own on this frame: the Duv offset's range the
/// picture's own the same way.
fn tint_range(a: &App) -> (f32, f32, f32, f32) {
    if a.get_picture_open() {
        (
            a.get_picture_tint_min(),
            a.get_picture_tint_max(),
            0.001,
            0.0,
        )
    } else {
        (-0.05, 0.05, 0.001, 0.0)
    }
}

/// The value as the slider writes it: EV with its sign.
fn said_ev(v: f32) -> String {
    format!("{}{v:.2} EV", if v >= 0.0 { "+" } else { "" })
}

/// A ratio, as Contrast's slider writes it.
fn said_ratio(v: f32) -> String {
    format!("{v:.2}")
}

/// A percent with its sign, as Blacks', Saturation's, and Vibrance's
/// sliders write it.
fn said_percent(v: f32) -> String {
    let p = (v * 100.0).round();
    format!("{}{p}%", if p >= 0.0 { "+" } else { "" })
}

/// A kelvin, as the Temperature slider writes it on a raw.
fn said_kelvin(v: f32) -> String {
    format!("{} K", v.round())
}

/// The Temperature slider's words on this frame: a kelvin on a raw,
/// mired with its sign past the picture's own white on one that is
/// not, a minus zero shown as zero, as its slider shows it
/// (`color.slint`).
fn said_temperature(a: &App, v: f32) -> String {
    if a.get_picture_open() {
        let m = v.round();
        let m = if m == 0.0 { 0.0 } else { m };
        format!("{}{m} mired", if m >= 0.0 { "+" } else { "" })
    } else {
        said_kelvin(v)
    }
}

/// A thousandth with its sign, as the Tint slider writes its offset.
fn said_thousandths(v: f32) -> String {
    format!("{}{v:.3}", if v >= 0.0 { "+" } else { "" })
}

/// The Tint slider's words on this frame: the bare thousandth on a
/// raw, the Duv offset with its sign past the picture's own white on
/// one that is not, as its slider writes them (`color.slint`).
fn said_tint(a: &App, v: f32) -> String {
    if a.get_picture_open() {
        said_thousandths(v)
    } else {
        format!("{}", (v * 1000.0).round() / 1000.0)
    }
}

/// A percent with no sign, as the Midpoint slider writes it.
fn said_midpoint(v: f32) -> String {
    format!("{}%", (v * 100.0).round())
}

/// The Temperature slider's reset: the camera's As shot, that slider
/// alone, as its double-click is.
fn reset_temperature(a: &App) {
    a.invoke_wb_slider_reset("temperature".into());
}

/// The Tint slider's, the same.
fn reset_tint(a: &App) {
    a.invoke_wb_slider_reset("tint".into());
}

/// What the white balance sliders' own change is: As shot off and the
/// develop asked, not the view alone, for a new white is a develop
/// and not a view's transform (`color.slint`).
fn a_step_of_the_white_balance(app: &App) {
    app.set_as_shot(false);
    app.invoke_develop_changed();
}

/// What the vignette sliders' own change is: the preview asked, and
/// the section on, for a hold reaches past the switch its sliders
/// cannot be moved under (`edit.slint`).
fn a_step_of_the_vignette(app: &App) {
    app.set_vignette_enabled(true);
    app.invoke_view_changed();
}

/// The hold: the setting's place in [`SETTINGS`], the value it had
/// when the key went down, whether the hold has moved it, and what
/// the steps may have turned beside the value, for a cancel to put
/// back: the white balance's As shot, the vignette's switch.
struct Held {
    at: usize,
    /// The chord as the key table names the pressed key, whatever
    /// chord the setting itself is read as: the hold ends on this
    /// key's release, its own chord wherever the setting is bound.
    pressed: String,
    was: f32,
    moved: bool,
    as_shot: bool,
    vignette_on: bool,
}

thread_local! {
    static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

/// The setting the chord names, by its place in [`SETTINGS`].
fn at(chord: &str) -> Option<usize> {
    SETTINGS.iter().position(|s| s.chord == chord)
}

/// Tell the value under the picture, on the status line, named and
/// written as its slider writes it.
fn tell(app: &App, s: &Setting) {
    let v = (s.get)(app);
    app.set_status(format!("{} {}", text(s.name), (s.said)(app, v)).into());
}

/// A step of the held setting: moved, told, and previewed as a
/// slider's own change is, and held back from the history until the
/// key goes up. Nothing while the slider's section is switched off,
/// for the hold may have outlived the switch.
fn step(app: &App, steps: f32) {
    let Some(at) = HELD.with(|h| h.borrow().as_ref().map(|h| h.at)) else {
        return;
    };
    let s = &SETTINGS[at];
    if !(s.live)(app) {
        return;
    }
    let (minimum, maximum, by, _) = (s.range)(app);
    let v = ((s.get)(app) + by * steps).clamp(minimum, maximum);
    (s.set)(app, v);
    HELD.with(|h| {
        if let Some(h) = h.borrow_mut().as_mut() {
            h.moved = true;
        }
    });
    tell(app, s);
    (s.changed)(app);
}

/// Whether a key released is the hold's own key let go, so the change
/// ends: the chord the key table named the key pressed (`Held`'s,
/// whatever chord the setting itself is read as); its letter,
/// whatever its case, for a release heard without its chord; or the
/// Shift let go from under it, without which the chord is dead
/// anyway. A letter's release is a thing a window can miss, and a
/// missed one is no hold left behind: another of the settings' keys
/// pressed switches the hold to it, `app.slint` committing the hold
/// before it arms the new one.
fn key_released(held: &str, chord: &str, text: &str, shift: bool) -> bool {
    if chord == held {
        return true;
    }
    let key = held.rsplit('+').next().unwrap_or("").to_lowercase();
    if !key.is_empty() && text.eq_ignore_ascii_case(&key) {
        return true;
    }
    held.starts_with("Shift+") && !shift
}

/// Put the held setting back as its slider's own reset does, told and
/// previewed: the default, or the white balance's the camera's As
/// shot, and nothing there without a camera white.
fn defaulted(app: &App) {
    let Some(at) = HELD.with(|h| h.borrow().as_ref().map(|h| h.at)) else {
        return;
    };
    let s = &SETTINGS[at];
    if !(s.live)(app) {
        return;
    }
    HELD.with(|h| {
        if let Some(h) = h.borrow_mut().as_mut() {
            h.moved = true;
        }
    });
    match s.reset {
        Some(reset) => reset(app),
        None => {
            let (_, _, _, default) = (s.range)(app);
            (s.set)(app, default);
            (s.changed)(app);
        }
    }
    tell(app, s);
}

/// End the hold as a slider's release does: the slider's hold let go,
/// so nothing records mid-hold and the rest, started over by the
/// release, records the whole hold as one step.
fn end(app: &App) {
    HELD.with(|h| h.borrow_mut().take());
    let hold = app.global::<crate::SliderHold>();
    if hold.get_held() {
        hold.set_held(false);
        hold.invoke_released();
    }
}

/// The hold dropped without its key's release: the frame changed
/// under it, and the hold was the last frame's, as a slider's is
/// there (`browser::open`). Nothing records, the hold never released,
/// and the window's chord is let go, so a release the window never
/// hears leaves the wheel the window's.
pub(crate) fn hold_dropped(app: &App) {
    HELD.with(|h| h.borrow_mut().take());
    app.set_speed_held("".into());
    app.global::<crate::SliderHold>().set_held(false);
}

/// How long a plain key held is waited out before it is the hold's
/// and not the key's own action's, in milliseconds: the Settings
/// sheet's Editing slider's range, held to as the setting is read
/// (`wait_kept`). The wait's step and default live with the slider
/// (`app.slint`) and the settings file's own default.
pub(crate) const WAIT_MIN: f32 = 100.0;
pub(crate) const WAIT_MAX: f32 = 1500.0;

/// The wait as the settings file keeps it, held to the slider's
/// range as it is read: a hand edit past either end is the end's.
pub(crate) fn wait_kept(kept: u32) -> f32 {
    (kept as f32).clamp(WAIT_MIN, WAIT_MAX)
}

/// The Settings sheet's Speed Edit wait, kept as the slider moves
/// (`panel::prefs::keep`), as the sheet's switches are.
pub(crate) fn install_wait(app: &App, state: &Rc<Shared>) {
    let (app_weak, state) = (app.as_weak(), state.clone());
    app.on_speed_wait_changed(move || {
        let Some(app) = app_weak.upgrade() else {
            return;
        };
        let wait = app.get_speed_wait().round() as u32;
        crate::panel::prefs::keep(&state.borrow(), |s| s.speed_wait_ms = wait);
    });
}

/// The Speed Edit callbacks, wanted by every window, a test's bare
/// one too.
pub(crate) fn install(app: &App) {
    {
        let app_weak = app.as_weak();
        // `chord` is the setting's, as the handler reads it; the
        // event's fields name the key pressed, the hold ending on
        // its release whatever chord the setting is bound to.
        app.on_speed_armed(move |chord, text, ctrl, shift, alt, meta| {
            let Some(app) = app_weak.upgrade() else {
                return false;
            };
            let Some(at) = at(chord.as_str()) else {
                tracing::warn!("speed: {chord} is no setting's chord");
                return false;
            };
            let s = &SETTINGS[at];
            // The window asks whether the hold is on: a setting
            // whose section is switched off arms nothing, its
            // sliders taking no hand under the switch.
            if !(s.live)(&app) {
                return false;
            }
            HELD.with(|h| {
                *h.borrow_mut() = Some(Held {
                    at,
                    pressed: crate::keys::name(&text, ctrl, shift, alt, meta),
                    was: (s.get)(&app),
                    moved: false,
                    as_shot: app.get_as_shot(),
                    vignette_on: app.get_vignette_enabled(),
                })
            });
            // The hold is a slider's: nothing records until the key
            // goes up, and the rest then records one step.
            app.global::<crate::SliderHold>().set_held(true);
            tell(&app, s);
            true
        });
    }
    {
        let app_weak = app.as_weak();
        app.on_speed_stepped(move |steps| {
            if let Some(app) = app_weak.upgrade() {
                step(&app, steps);
            }
        });
    }
    {
        let app_weak = app.as_weak();
        app.on_speed_released(move || {
            if let Some(app) = app_weak.upgrade() {
                end(&app);
            }
        });
    }
    {
        // The window's question on a key's release while a hold is
        // on: is it the hold's own key let go, Shift under it first?
        // Asked of the hold alone: the window asks only while it is
        // on, and the answer is the hold's, not the window's.
        app.on_speed_key_released(move |chord, text, shift| {
            HELD.with(|h| {
                h.borrow()
                    .as_ref()
                    .is_some_and(|h| key_released(&h.pressed, chord.as_str(), text.as_str(), shift))
            })
        });
    }
    {
        // The window's question on a key's press while a hold is on:
        // is it the hold's own key held down, a repeat? The pressed
        // chord alone, not the letter a release reads, which is
        // another key's own under no modifier.
        app.on_speed_key_pressed(move |chord| {
            HELD.with(|h| {
                h.borrow()
                    .as_ref()
                    .is_some_and(|h| h.pressed == chord.as_str())
            })
        });
    }
    {
        let app_weak = app.as_weak();
        app.on_speed_reset(move || {
            if let Some(app) = app_weak.upgrade() {
                defaulted(&app);
            }
        });
    }
    {
        // Esc lets the change go: the value returns to what it was
        // when the key went down, and what the steps turned beside
        // it too, the white balance's As shot and the vignette's
        // switch. The rest records nothing, the value back where it
        // was, or the develop it owes if the picture on screen has
        // moved.
        let app_weak = app.as_weak();
        app.on_speed_canceled(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let held = HELD.with(|h| h.borrow_mut().take());
            if let Some(h) = held {
                let s = &SETTINGS[h.at];
                (s.set)(&app, h.was);
                if h.moved {
                    app.set_as_shot(h.as_shot);
                    app.set_vignette_enabled(h.vignette_on);
                    tell(&app, s);
                    (s.refreshed)(&app);
                }
            }
            let hold = app.global::<crate::SliderHold>();
            if hold.get_held() {
                hold.set_held(false);
                hold.invoke_released();
            }
        });
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod held_tests {
    // The hold's own, without a window: the settings' chords, and
    // the value's words.
    use super::*;

    #[test]
    fn every_setting_names_a_chord_the_table_binds() {
        let bound = crate::keys::actions();
        for s in SETTINGS {
            assert!(
                bound
                    .iter()
                    .any(|a| a.default == s.chord || (a.default.is_empty() && a.id == s.chord)),
                "{} is no action's chord",
                s.chord
            );
        }
    }

    #[test]
    fn the_wait_kept_is_held_to_its_range() {
        assert_eq!(wait_kept(0), WAIT_MIN, "a hand edit below the slider");
        assert_eq!(wait_kept(500), 500.0, "the default as it stands");
        assert_eq!(wait_kept(u32::MAX), WAIT_MAX, "a hand edit above it");
    }

    #[test]
    fn the_value_is_written_as_its_slider_writes_it() {
        assert_eq!(said_ev(0.35), "+0.35 EV");
        assert_eq!(said_ev(-1.2), "-1.20 EV");
        assert_eq!(said_ratio(1.24), "1.24");
        assert_eq!(said_percent(0.15), "+15%");
        assert_eq!(said_percent(-0.3), "-30%");
        assert_eq!(said_percent(0.0), "+0%");
        assert_eq!(said_kelvin(5500.0), "5500 K");
        assert_eq!(said_kelvin(3025.4), "3025 K");
        assert_eq!(said_thousandths(0.012), "+0.012");
        assert_eq!(said_thousandths(-0.005), "-0.005");
        assert_eq!(said_thousandths(0.0), "+0.000");
        assert_eq!(said_midpoint(0.5), "50%");
        assert_eq!(said_midpoint(0.0), "0%");
        assert_eq!(said_midpoint(1.0), "100%");
    }

    #[test]
    fn the_hold_ends_on_its_own_keys_release() {
        assert!(
            key_released("Shift+Q", "Shift+Q", "q", true),
            "the key itself"
        );
        assert!(
            key_released("Shift+Q", "", "Q", true),
            "its letter, whatever its case"
        );
        assert!(
            key_released("Shift+Q", "", "q", false),
            "let go after Shift is"
        );
        assert!(
            key_released("Shift+Q", "", "", false),
            "Shift let go first, its own release"
        );
        assert!(
            key_released("Shift+Q", "", "Shift", false),
            "Shift named on its release"
        );
        assert!(
            key_released("Shift+Q", "", "W", false),
            "another letter let go with Shift gone ends it anyway"
        );
        assert!(
            !key_released("Shift+Q", "Shift+W", "w", true),
            "another letter let go under Shift changes nothing"
        );
        assert!(
            !key_released("Shift+Q", "Up", "Up", true),
            "an arrow let go changes nothing"
        );
        assert!(
            !key_released("Shift+Q", "", "", true),
            "a release heard as nothing, with Shift held, is not the key's own"
        );
    }
}
