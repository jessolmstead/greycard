use super::*;
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};
use std::cell::Cell;
use std::rc::Rc;

/// Whether two values are the same slider value, as f32 arithmetic
/// leaves its rounding.
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-6
}

/// The window's arm of `chord`, as a real press of the key would
/// arrive: the chord the handler reads, the key's own letter, and
/// the Shift its chord holds down.
fn arm(app: &App, chord: &str) -> bool {
    let (key, shift) = match chord.rsplit_once('+') {
        Some((_, k)) => (k, true),
        None => (chord, false),
    };
    app.invoke_speed_armed(
        chord.into(),
        key.to_lowercase().into(),
        false,
        shift,
        false,
        false,
    )
}

/// Arm the hold by pressing its key through the window's own key
/// handler, as a user's press would: the modifier keys down, the key
/// down, and the handler arms the hold. Returns whether it armed.
/// The key is let go with `release_hold`.
fn press_hold(app: &App, chord: &str) -> bool {
    let shift = slint::SharedString::from(Key::Shift);
    let (key, has_shift) = match chord.rsplit_once('+') {
        Some((_, k)) => (k.to_lowercase(), true),
        None => (chord.to_lowercase(), false),
    };
    if has_shift {
        app.window().dispatch_event(WindowEvent::KeyPressed {
            text: shift.clone(),
        });
    }
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    app.get_speed_held().as_str() == chord
}

/// Let the hold's key go through the window's key handler, ending
/// the hold as a user's release would.
fn release_hold(app: &App, chord: &str) {
    let shift = slint::SharedString::from(Key::Shift);
    let (key, has_shift) = match chord.rsplit_once('+') {
        Some((_, k)) => (k.to_lowercase(), true),
        None => (chord.to_lowercase(), false),
    };
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    if has_shift {
        app.window().dispatch_event(WindowEvent::KeyReleased {
            text: shift.clone(),
        });
    }
}

/// A held key: the wheel and the arrows move the setting by its
/// slider's own step, the change is previewed, and the release ends
/// the hold as a slider's release does.
#[test]
fn a_held_key_moves_the_setting_and_the_release_ends_the_hold() {
    let app = crate::testing::window(1);
    install(&app);
    let seen = Rc::new(Cell::new(0));
    {
        let seen = seen.clone();
        app.on_view_changed(move || seen.set(seen.get() + 1));
    }
    arm(&app, "Shift+Q");
    assert!(
        app.global::<crate::SliderHold>().get_held(),
        "the hold is a slider's"
    );
    assert!(near(app.get_exposure(), 0.0));
    app.invoke_speed_stepped(1.0);
    assert!(
        near(app.get_exposure(), 0.05),
        "one step of the slider's own"
    );
    assert_eq!(seen.get(), 1, "and the viewport asked to preview it");
    app.invoke_speed_stepped(-2.0);
    assert!(near(app.get_exposure(), -0.05), "and back, two steps down");
    app.invoke_speed_released();
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "the release lets the slider's hold go"
    );
    assert!(near(app.get_exposure(), -0.05), "and the value stands");
}

/// The hold armed by a real press of its key through the window's
/// key handler, stepped by a real arrow press, and ended by the
/// key's real release — the whole path a user's hand takes.
#[test]
fn a_real_key_press_arms_steps_and_releases_the_hold() {
    let app = crate::testing::window(1);
    install(&app);
    assert!(
        press_hold(&app, "Shift+Q"),
        "the key press arms the hold through the key handler"
    );
    assert!(
        app.global::<crate::SliderHold>().get_held(),
        "the hold is a slider's"
    );
    assert!(near(app.get_exposure(), 0.0));

    // A real arrow press steps the held setting. Shift stays held
    // from the hold's chord throughout.
    app.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::RightArrow.into(),
    });
    app.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::RightArrow.into(),
    });
    assert!(
        near(app.get_exposure(), 0.05),
        "the arrow steps the held setting"
    );

    release_hold(&app, "Shift+Q");
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "the key's release ends the hold"
    );
    assert!(near(app.get_exposure(), 0.05), "and the value stands");
}

/// The steps stop at the slider's range, as the panel's own does.
#[test]
fn the_steps_stop_at_the_sliders_range() {
    let app = crate::testing::window(1);
    install(&app);
    arm(&app, "Shift+Q");
    app.invoke_speed_stepped(1000.0);
    assert!(near(app.get_exposure(), 5.0), "up at the maximum");
    app.invoke_speed_stepped(-1000.0);
    assert!(near(app.get_exposure(), -5.0), "and down at the minimum");
    app.invoke_speed_released();
}

/// Every setting's slider keeps its default inside its range and a
/// step that moves.
#[test]
fn every_setting_stays_in_its_range() {
    let app = crate::testing::window(1);
    for s in SETTINGS {
        let (minimum, maximum, by, default) = (s.range)(&app);
        assert!(minimum < maximum, "{}: range", s.chord);
        assert!(
            (minimum..=maximum).contains(&default),
            "{}: default outside its range",
            s.chord
        );
        assert!(by > 0.0, "{}: step", s.chord);
    }
}

/// Space puts the value back to its default, as the slider's own reset
/// does.
#[test]
fn space_puts_the_value_back_to_its_default() {
    let app = crate::testing::window(1);
    install(&app);
    arm(&app, "Shift+W");
    app.invoke_speed_stepped(3.0);
    assert!(near(app.get_contrast(), 1.06));
    app.invoke_speed_reset();
    assert!(near(app.get_contrast(), 1.0), "back at the default");
    app.invoke_speed_released();
}

/// Space pressed as a real key during a real-key hold puts the value
/// back, as the slider's own reset does.
#[test]
fn a_real_space_press_puts_the_value_back() {
    let app = crate::testing::window(1);
    install(&app);
    assert!(press_hold(&app, "Shift+W"), "the key press arms the hold");
    app.invoke_speed_stepped(3.0);
    assert!(near(app.get_contrast(), 1.06));

    // A real Space press resets the value. Shift is already held
    // from the hold's chord; the hold reads the key's own name, so
    // Space reaches it whatever the resolved chord is.
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: " ".into() });
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: " ".into() });
    slint::platform::update_timers_and_animations();
    assert!(
        near(app.get_contrast(), 1.0),
        "the real Space press puts the value back"
    );

    release_hold(&app, "Shift+W");
}

/// Esc lets the change go: the value returns to what it was when the
/// key went down.
#[test]
fn esc_returns_what_the_hold_started_with() {
    let app = crate::testing::window(1);
    install(&app);
    app.set_exposure(0.2);
    arm(&app, "Shift+Q");
    app.invoke_speed_stepped(3.0);
    assert!(near(app.get_exposure(), 0.35));
    app.invoke_speed_canceled();
    assert!(near(app.get_exposure(), 0.2), "back where it was");
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "and the hold ended"
    );
}

/// Esc pressed as a real key during a real-key hold lets the change
/// go, as the slider's own cancel does.
#[test]
fn a_real_esc_press_lets_the_change_go() {
    let app = crate::testing::window(1);
    install(&app);
    app.set_exposure(0.2);
    assert!(press_hold(&app, "Shift+Q"), "the key press arms the hold");
    app.invoke_speed_stepped(3.0);
    assert!(near(app.get_exposure(), 0.35));

    // A real Esc press cancels the hold.
    app.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    app.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Escape.into(),
    });
    assert!(
        near(app.get_exposure(), 0.2),
        "the real Esc press returns the value"
    );
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "and the hold ended"
    );
}

/// Every setting's chord arms its own setting, moved by its own step
/// and returned by Esc.
#[test]
fn every_chord_moves_its_own_setting() {
    let app = crate::testing::window(1);
    install(&app);
    for s in SETTINGS {
        let was = (s.get)(&app);
        assert!(arm(&app, s.chord), "{} arms its own", s.chord);
        let (minimum, maximum, by, _) = (s.range)(&app);
        app.invoke_speed_stepped(1.0);
        let now = (s.get)(&app);
        assert!(
            near(now, (was + by).clamp(minimum, maximum)),
            "{} moved by its own step",
            s.chord
        );
        app.invoke_speed_canceled();
        assert!(near((s.get)(&app), was), "{} back where it was", s.chord);
    }
}

/// A chord no setting names holds nothing, and a step with no hold
/// moves nothing.
#[test]
fn a_chord_no_setting_names_holds_nothing() {
    let app = crate::testing::window(1);
    install(&app);
    assert!(!arm(&app, "Shift+X"), "no hold from a chord nothing names");
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "and no slider's hold"
    );
    app.invoke_speed_stepped(1.0);
    assert!(near(app.get_exposure(), 0.0), "and nothing moved");
    app.invoke_speed_canceled();
    assert!(near(app.get_exposure(), 0.0), "and nothing returns");
}

/// The release asked of the hold: its own key let go ends it, and no
/// other does.
#[test]
fn the_window_hears_the_hold_in_a_release() {
    let app = crate::testing::window(1);
    install(&app);
    arm(&app, "Shift+Q");
    assert!(
        app.invoke_speed_key_released("Shift+Q".into(), "q".into(), true),
        "its own key let go"
    );
    app.invoke_speed_released();
    assert!(
        !app.invoke_speed_key_released("Shift+Q".into(), "q".into(), true),
        "with no hold"
    );
}

/// Another of the settings' keys pressed while a hold is on switches
/// the hold to it, the window committing the hold before it arms the
/// new one, so a release never heard leaves no hold behind.
#[test]
fn another_key_pressed_switches_the_hold() {
    let app = crate::testing::window(1);
    install(&app);
    arm(&app, "Shift+Q");
    app.invoke_speed_stepped(1.0);
    // The window's handler (`app.slint`): the hold committed, then the
    // new key taken up.
    app.invoke_speed_released();
    arm(&app, "Shift+C");
    assert!(
        app.global::<crate::SliderHold>().get_held(),
        "the new key's hold is a slider's"
    );
    app.invoke_speed_stepped(1.0);
    assert!(
        near(app.get_exposure(), 0.05),
        "the hold before stands as its release left it"
    );
    assert!(
        near(app.get_shadows(), 0.05),
        "and the new key moves its own setting"
    );
    // A release the window never hears: the next key pressed takes the
    // hold up again all the same.
    app.invoke_speed_released();
    arm(&app, "Shift+D");
    app.invoke_speed_stepped(1.0);
    assert!(near(app.get_shadows(), 0.05), "the shadows stand");
    assert!(near(app.get_whites(), 0.05), "and the whites move");
    app.invoke_speed_released();
}

/// A hold was the last frame's: a frame changed under it drops it, as
/// a slider's hold is dropped there, and a step after the change
/// moves nothing, the hold never released.
#[test]
fn a_hold_is_dropped_as_the_frame_changes() {
    let app = crate::testing::window(3);
    let (state, worker) = crate::testing::state_for(&app, crate::testing::folder(3));
    install(&app);
    app.invoke_select(0);
    arm(&app, "Shift+Q");
    assert!(
        app.global::<crate::SliderHold>().get_held(),
        "the hold is a slider's"
    );
    // Another frame opened, as a click on its cell opens it.
    crate::panel::browser::open_frame(&mut state.borrow_mut(), &app, &worker, 1);
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "the hold was the last frame's"
    );
    assert_eq!(
        app.get_speed_held().as_str(),
        "",
        "and the window's chord let go"
    );
    app.invoke_speed_stepped(1.0);
    assert!(
        near(app.get_exposure(), 0.0),
        "a step after the change moves nothing"
    );
}

/// The arrows pressed under the Shift the hold's own chord holds down
/// arrive as Shift's, and are the hold's steps there, not the frame's
/// own keys ("next frame, added to the selection").
#[test]
fn the_arrows_step_the_hold_under_the_shift_of_its_chord() {
    let app = crate::testing::window(3);
    let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(3));
    install(&app);
    app.invoke_select(0);
    // The window's arm, as its key handler does it (`app.slint`).
    app.set_speed_held("Shift+Q".into());
    arm(&app, "Shift+Q");
    let shift = slint::SharedString::from(Key::Shift);
    let mut expect = 0.0;
    for (key, by) in [(Key::RightArrow, 1.0), (Key::LeftArrow, -1.0)] {
        expect += 0.05 * by;
        app.window().dispatch_event(WindowEvent::KeyPressed {
            text: shift.clone(),
        });
        app.window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        app.window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        app.window().dispatch_event(WindowEvent::KeyReleased {
            text: shift.clone(),
        });
        assert!(
            near(app.get_exposure(), expect),
            "the {key:?} under Shift is the hold's step"
        );
        assert_eq!(state.borrow().current, Some(0), "and the frame the same");
        // The Shift let go ends the hold, as its own release does:
        // armed again for the next arrow.
        app.set_speed_held("Shift+Q".into());
        arm(&app, "Shift+Q");
    }
    app.invoke_speed_released();
}

/// The told value goes off the status line on its own after a
/// moment, and a line something else wrote is left alone.
#[test]
fn the_told_value_leaves_the_status_line_on_its_own() {
    let app = crate::testing::window(1);
    install(&app);
    arm(&app, "Shift+Q");
    app.invoke_speed_stepped(1.0);
    assert_eq!(app.get_status(), "Exposure +0.05 EV");
    // Before the time is up, the line still says the value.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1500));
    slint::platform::update_timers_and_animations();
    assert_eq!(app.get_status(), "Exposure +0.05 EV");
    // Past it, the line is taken off.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(600));
    slint::platform::update_timers_and_animations();
    assert_eq!(app.get_status(), "");
    // A line something else wrote is not taken off: another word on
    // the line before the timer fires stays.
    arm(&app, "Shift+Q");
    app.invoke_speed_stepped(1.0);
    assert_eq!(app.get_status(), "Exposure +0.1 EV");
    app.set_status("developing...".into());
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(2500));
    slint::platform::update_timers_and_animations();
    assert_eq!(app.get_status(), "developing...");
    app.invoke_speed_released();
}
