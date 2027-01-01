//! Speed Edit (issue 375): a key held turns the wheel, a drag, or
//! the arrows into the setting it names, as Capture One's does.
//!
//! The window's keys arm it (`speed-held` in greycard-slint's
//! `ui/app.slint`): the chord the keys table binds to the setting
//! ([`crate::keys`]), named by its default wherever it is rebound.
//! The viewport sends the wheel's and the drag's steps as
//! `speed-stepped`, and the arrows the key handler sends the same
//! way. Each step writes the panel property the setting's slider is
//! bound to and asks the viewport to preview it, as a slider's own
//! change does (`view-changed`), and the value is told under the
//! picture on the status line. The hold is a slider's for the
//! history ([`crate::SliderHold`]): nothing records while the key is
//! down, and the rest when it goes up, started over by the release,
//! records the whole hold as one step, as a slider let go is one.
//! Space puts the value back as the slider's own reset does; Esc
//! returns what it was; a frame changed under the hold drops it, as
//! a slider's hold is dropped there (`browser::open`).

use std::cell::RefCell;
use std::time::Duration;

use slint::ComponentHandle;

use crate::i18n::text;
use crate::{App, marked};

/// A setting a held key adjusts.
struct Setting {
    /// The chord the keys table binds to it, and the one the key
    /// handler arms it by.
    chord: &'static str,
    /// Its name in the window's words, as its slider's label says it.
    name: &'static str,
    /// The slider's own on this frame: the range, the step of the
    /// wheel and the arrows, and the default Space puts back where
    /// the slider's reset is its default's.
    range: fn(&App) -> (f32, f32, f32, f32),
    /// Whether the slider takes a hand: its section switched on.
    live: fn(&App) -> bool,
    /// The panel property the slider is bound to.
    get: fn(&App) -> f32,
    set: fn(&App, f32),
    /// The value as the slider writes it on this frame.
    said: fn(&App, f32) -> String,
    /// What the setting's own slider's change does: the preview
    /// asked.
    changed: fn(&App),
    /// What a cancel asks once the value is back: the view.
    refreshed: fn(&App),
    /// The slider's own reset where it is not the default's.
    reset: Option<fn(&App)>,
}

/// A setting's range read from the SpeedEditSettings global, so the
/// hold and its slider read the same line (`globals.slint`).
macro_rules! speed_range {
    ($get:ident) => {
        |a: &App| {
            let s = a.global::<crate::SpeedEditSettings>().$get();
            (s.min, s.max, s.step, s.default)
        }
    };
}

/// Light's sliders. Shift and the letter, Capture One's own where
/// its letter was free: its Q and W are Exposure and Contrast, and
/// those letters here are Retouch and the white balance dropper.
const SETTINGS: &[Setting] = &[
    Setting {
        chord: "Shift+Q",
        name: marked::tr!("Exposure"),
        range: speed_range!(get_exposure),
        live: |_| true,
        get: |a| a.get_exposure(),
        set: |a, v| a.set_exposure(v),
        said: |_, v| format_ev(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+W",
        name: marked::tr!("Contrast"),
        range: speed_range!(get_contrast),
        live: |_| true,
        get: |a| a.get_contrast(),
        set: |a, v| a.set_contrast(v),
        said: |_, v| format_ratio(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+A",
        name: marked::tr!("Highlights"),
        range: speed_range!(get_highlights),
        live: |_| true,
        get: |a| a.get_highlights(),
        set: |a, v| a.set_highlights(v),
        said: |_, v| format_ev(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+G",
        name: marked::tr!("Midtones"),
        range: speed_range!(get_midtones),
        live: |_| true,
        get: |a| a.get_midtones(),
        set: |a, v| a.set_midtones(v),
        said: |_, v| format_ev(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+C",
        name: marked::tr!("Shadows"),
        range: speed_range!(get_shadows),
        live: |_| true,
        get: |a| a.get_shadows(),
        set: |a, v| a.set_shadows(v),
        said: |_, v| format_ev(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+D",
        name: marked::tr!("Whites"),
        range: speed_range!(get_whites),
        live: |_| true,
        get: |a| a.get_whites(),
        set: |a, v| a.set_whites(v),
        said: |_, v| format_ev(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
    Setting {
        chord: "Shift+T",
        name: marked::tr!("Blacks"),
        range: speed_range!(get_blacks),
        live: |_| true,
        get: |a| a.get_blacks(),
        set: |a, v| a.set_blacks(v),
        said: |_, v| format_percent(v),
        changed: |a| a.invoke_view_changed(),
        refreshed: |a| a.invoke_view_changed(),
        reset: None,
    },
];

/// The value as the slider writes it: EV with its sign, rounded to
/// two places with trailing zeros stripped, as `round(v*100)/100`
/// shows in slint (`edit.slint`).
pub(crate) fn format_ev(v: f32) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    format!("{}{} EV", if v >= 0.0 { "+" } else { "" }, rounded)
}

/// A ratio, as Contrast's slider writes it: two places, trailing
/// zeros stripped (`edit.slint`).
pub(crate) fn format_ratio(v: f32) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    format!("{}", rounded)
}

/// A percent with its sign, as Blacks' slider writes it
/// (`edit.slint`).
pub(crate) fn format_percent(v: f32) -> String {
    let p = (v * 100.0).round();
    format!("{}{}%", if p >= 0.0 { "+" } else { "" }, p)
}

/// The hold: the setting's place in [`SETTINGS`], the value it had
/// when the key went down, and whether the hold has moved it.
struct Held {
    at: usize,
    /// The chord as the key table names the pressed key, whatever
    /// chord the setting itself is read as: the hold ends on this
    /// key's release, its own chord wherever the setting is bound.
    pressed: String,
    was: f32,
    moved: bool,
}

thread_local! {
    static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
    /// The timer that takes the told value off the status line.
    static TELL_TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

/// The setting the chord names, by its place in [`SETTINGS`].
fn at(chord: &str) -> Option<usize> {
    SETTINGS.iter().position(|s| s.chord == chord)
}

/// How long the told value stays on the status line after the last
/// step, then taken off unless something else has written on it.
const TELL_UP: Duration = Duration::from_secs(2);

/// Tell the value under the picture, on the status line, named and
/// written as its slider writes it. The line is taken off again
/// after a moment, so the value does not stand there for good.
fn tell(app: &App, s: &Setting) {
    let v = (s.get)(app);
    let words = format!("{} {}", text(s.name), (s.said)(app, v));
    app.set_status(words.clone().into());
    TELL_TIMER.with(|t| {
        let mut slot = t.borrow_mut();
        if let Some(timer) = slot.take() {
            timer.stop();
        }
        let app_weak = app.as_weak();
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::SingleShot, TELL_UP, move || {
            if let Some(app) = app_weak.upgrade()
                && app.get_status() == words
            {
                app.set_status("".into());
            }
        });
        *slot = Some(timer);
    });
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
/// previewed: the default.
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

/// The Speed Edit callbacks, wanted by every window, a test's bare
/// one too.
pub(crate) fn install(app: &App) {
    {
        // The SpeedEditSettings global's format callbacks, answered
        // with the same functions the hold's status line uses, so
        // the sliders and the hold write the value the same way.
        let settings = app.global::<crate::SpeedEditSettings>();
        settings.on_format_ev(|v| format_ev(v).into());
        settings.on_format_ratio(|v| format_ratio(v).into());
        settings.on_format_percent(|v| format_percent(v).into());
    }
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
        // An arrow key pressed during a hold, by its text and
        // modifiers: the step it owes the held setting, read by the
        // key's own name whatever modifier the hold's chord holds
        // down. Up and Right step up, Down and Left down; any other
        // key is no arrow.
        app.on_speed_arrow(move |text, _ctrl, _shift, _alt, _meta| {
            match crate::keys::name(&text, false, false, false, false).as_str() {
                "Up" | "Right" => 1.0,
                "Down" | "Left" => -1.0,
                _ => 0.0,
            }
        });
    }
    {
        // A key's own name during a hold, by its text: the name
        // whatever modifier the hold's chord holds down, so a key
        // the table does not bind — Shift+Space under the hold's
        // Shift — still reaches the hold. Empty for a modifier
        // alone or a key no name covers.
        app.on_speed_key_name(move |text| {
            crate::keys::name(&text, false, false, false, false).into()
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
        // when the key went down. The rest records nothing, the
        // value back where it was.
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
    fn the_value_is_written_as_its_slider_writes_it() {
        assert_eq!(format_ev(0.35), "+0.35 EV");
        assert_eq!(format_ev(-1.2), "-1.2 EV");
        assert_eq!(format_ev(0.3), "+0.3 EV");
        assert_eq!(format_ev(1.0), "+1 EV");
        assert_eq!(format_ratio(1.24), "1.24");
        assert_eq!(format_ratio(1.0), "1");
        assert_eq!(format_percent(0.15), "+15%");
        assert_eq!(format_percent(-0.3), "-30%");
        assert_eq!(format_percent(0.0), "+0%");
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
