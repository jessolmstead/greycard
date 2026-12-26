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

/// A window whose folder is a picture that is not a raw (a JPEG, a
/// TIFF): the white balance is an offset from the picture's own
/// white, its range the picture's (`color.slint`).
fn picture_window() -> App {
    let app = crate::testing::window(1);
    app.set_picture_open(true);
    app.set_picture_mired_min(-450.0);
    app.set_picture_mired_max(450.0);
    app.set_picture_tint_min(-0.1);
    app.set_picture_tint_max(0.1);
    app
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
/// step that moves, on a raw's kelvin and Duv and on a picture's own
/// offsets.
#[test]
fn every_setting_stays_in_its_range() {
    for app in [crate::testing::window(1), picture_window()] {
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

/// Esc lets the change go: the value returns to what it was when the
/// key went down.
#[test]
fn esc_returns_what_the_hold_started_with() {
    let app = crate::testing::window(1);
    install(&app);
    app.set_saturation(0.2);
    arm(&app, "Shift+R");
    app.invoke_speed_stepped(3.0);
    assert!(near(app.get_saturation(), 0.23));
    app.invoke_speed_canceled();
    assert!(near(app.get_saturation(), 0.2), "back where it was");
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "and the hold ended"
    );
}

/// Esc returns what the steps turned beside the value as well: the
/// white balance's As shot, which its sliders' change turns off, and
/// the vignette's switch, which a step turns on.
#[test]
fn esc_returns_what_the_steps_turned_beside_the_value() {
    let app = crate::testing::window(1);
    install(&app);
    app.set_as_shot(true);
    arm(&app, "speed-temperature");
    app.invoke_speed_stepped(1.0);
    assert!(
        !app.get_as_shot(),
        "the step turns As shot off, as its slider does"
    );
    app.invoke_speed_canceled();
    assert!(near(app.get_temperature(), 5500.0), "the value back");
    assert!(app.get_as_shot(), "and As shot back on");
    app.set_vignette_enabled(false);
    arm(&app, "speed-vignette-amount");
    app.invoke_speed_stepped(1.0);
    assert!(app.get_vignette_enabled(), "the step turns the section on");
    app.invoke_speed_canceled();
    assert!(near(app.get_vignette_amount(), 0.0), "the value back");
    assert!(!app.get_vignette_enabled(), "and the switch back off");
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
    arm(&app, "Shift+N");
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
    arm(&app, "Shift+V");
    app.invoke_speed_stepped(1.0);
    assert!(near(app.get_shadows(), 0.05), "the shadows stand");
    assert!(near(app.get_vibrance(), 0.01), "and the vibrance moves");
    app.invoke_speed_released();
}

/// The white balance's own: a step turns As shot off and asks the
/// develop, as its sliders' change does. Space is its sliders' own
/// reset, the camera's As shot, and without a camera white it does
/// nothing, as the slider's does.
#[test]
fn the_white_balance_moves_as_its_sliders_do() {
    let app = crate::testing::window(1);
    install(&app);
    let asked = Rc::new(Cell::new(0));
    {
        let asked = asked.clone();
        app.on_develop_changed(move || asked.set(asked.get() + 1));
    }
    app.set_as_shot(true);
    arm(&app, "speed-temperature");
    app.invoke_speed_stepped(1.0);
    assert!(
        near(app.get_temperature(), 5550.0),
        "one step of the slider's own"
    );
    assert!(
        !app.get_as_shot(),
        "As shot off, as its slider's change turns it"
    );
    assert_eq!(asked.get(), 1, "and the develop asked, as its slider asks");
    app.invoke_speed_reset();
    assert!(
        near(app.get_temperature(), 5550.0),
        "Space does nothing without a camera white, as its slider's reset"
    );
    app.invoke_speed_canceled();
    assert!(near(app.get_temperature(), 5500.0), "Esc back where it was");
    assert!(app.get_as_shot(), "and As shot back on");
    arm(&app, "speed-tint");
    app.invoke_speed_stepped(-3.0);
    assert!(near(app.get_tint(), -0.003), "the tint by its own step");
    assert!(!app.get_as_shot(), "As shot off the same");
    app.invoke_speed_canceled();
    assert!(near(app.get_tint(), 0.0), "Esc back where it was");
    assert!(app.get_as_shot(), "and As shot back on the same");
    app.invoke_speed_released();
}

/// Space is the white balance sliders' own reset: the camera's As
/// shot, that slider alone, the other left where it stands.
#[test]
fn space_puts_the_white_balance_back_to_the_cameras_white() {
    let app = crate::testing::window(1);
    let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(1));
    install(&app);
    state.borrow_mut().develop.as_shot_white = Some((5240.0, 0.004));
    arm(&app, "speed-temperature");
    app.invoke_speed_stepped(2.0);
    assert!(
        near(app.get_temperature(), 5600.0),
        "up by its slider's step"
    );
    app.invoke_speed_reset();
    assert!(
        near(app.get_temperature(), 5240.0),
        "Space back at the camera's white, as its slider's reset"
    );
    arm(&app, "speed-tint");
    app.invoke_speed_stepped(3.0);
    assert!(near(app.get_tint(), 0.003), "the tint by its own step");
    app.invoke_speed_reset();
    assert!(
        near(app.get_tint(), 0.004),
        "the tint's Space its own, the camera's Duv"
    );
    assert!(
        near(app.get_temperature(), 5240.0),
        "the temperature left where it stands"
    );
    app.invoke_speed_canceled();
    app.invoke_speed_released();
}

/// On a picture that is not a raw the white balance is an offset from
/// the picture's own white: the steps are mired and Duv past it, told
/// as its sliders tell them, and not kelvin jumped to the range's
/// end.
#[test]
fn the_white_balance_steps_as_an_offset_on_a_picture() {
    let app = picture_window();
    install(&app);
    app.set_temperature(0.0);
    arm(&app, "speed-temperature");
    app.invoke_speed_stepped(12.0);
    assert!(
        near(app.get_temperature(), 12.0),
        "twelve mired past the picture's own white"
    );
    assert!(
        app.get_status().as_str().contains("+12 mired"),
        "told as its slider tells it: {}",
        app.get_status()
    );
    app.invoke_speed_canceled();
    assert!(near(app.get_temperature(), 0.0), "Esc back where it was");
    arm(&app, "speed-tint");
    app.invoke_speed_stepped(-5.0);
    assert!(near(app.get_tint(), -0.005), "the Duv by its own step");
    assert!(
        app.get_status().as_str().contains("-0.005"),
        "told as its slider tells it: {}",
        app.get_status()
    );
    app.invoke_speed_released();
}

/// The vignette's own: a step turns the section on, whose sliders
/// cannot be moved under its switch off, and Space puts the value
/// back to the slider's default.
#[test]
fn the_vignette_moves_as_its_sliders_do() {
    let app = crate::testing::window(1);
    install(&app);
    app.set_vignette_enabled(false);
    arm(&app, "speed-vignette-amount");
    app.invoke_speed_stepped(1.0);
    assert!(
        near(app.get_vignette_amount(), 0.05),
        "one step of the slider's own"
    );
    assert!(
        app.get_vignette_enabled(),
        "the section on, as its sliders are while it is"
    );
    app.invoke_speed_reset();
    assert!(
        near(app.get_vignette_amount(), 0.0),
        "Space back at the slider's default"
    );
    arm(&app, "speed-vignette-midpoint");
    app.invoke_speed_stepped(-2.0);
    assert!(
        near(app.get_vignette_midpoint(), 0.48),
        "the midpoint by its own step"
    );
    app.invoke_speed_canceled();
    assert!(
        near(app.get_vignette_midpoint(), 0.5),
        "Esc back where it was"
    );
    assert!(
        app.get_vignette_enabled(),
        "the switch on, as this hold found it"
    );
    app.invoke_speed_released();
}

/// A setting whose section is switched off arms nothing, its sliders
/// taking no hand under the switch: Color's saturation and vibrance
/// stay as they were. The rest are live as their sliders are.
#[test]
fn a_section_switched_off_arms_nothing() {
    let app = crate::testing::window(1);
    install(&app);
    app.set_color_enabled(false);
    assert!(!arm(&app, "Shift+R"), "no hold under the switch");
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "and no slider's hold"
    );
    app.invoke_speed_stepped(1.0);
    assert!(near(app.get_saturation(), 0.0), "nothing moved");
    assert!(!arm(&app, "Shift+V"), "the vibrance the same");
    app.invoke_speed_stepped(1.0);
    assert!(near(app.get_vibrance(), 0.0), "nothing moved either");
    assert!(arm(&app, "Shift+Q"), "a live setting arms its own");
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

/// A plain key a Speed Edit setting holds beside the key's own action
/// (issue 375): a short press runs the key's own action on its
/// release, the hold never arming, and nothing waits once it ran.
#[test]
fn a_short_press_of_a_shared_key_runs_its_own_action() {
    let app = crate::testing::window(1);
    crate::keys::set_for_tests("speed-temperature", "D");
    install(&app);
    let asked = Rc::new(Cell::new(0));
    {
        let asked = asked.clone();
        app.on_workspace_asked(move |_| asked.set(asked.get() + 1));
    }
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "d".into() });
    assert_eq!(asked.get(), 0, "the tap waits: nothing runs on the press");
    assert_eq!(
        app.get_speed_tap().as_str(),
        "D",
        "the tap is the key's own chord"
    );
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "d".into() });
    assert_eq!(
        asked.get(),
        1,
        "let go before the wait is out, the tap runs as a press's"
    );
    assert_eq!(app.get_speed_tap().as_str(), "", "and nothing waits");
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "and no hold armed"
    );
}

/// The same key held past the wait: the hold arms as its own chord's
/// press would, the tap never running, and the key's release ends
/// the hold, as a hold's own key's does.
#[test]
fn a_key_held_past_the_wait_is_the_setting_not_the_tap() {
    let app = crate::testing::window(1);
    crate::keys::set_for_tests("speed-temperature", "D");
    install(&app);
    let asked = Rc::new(Cell::new(0));
    {
        let asked = asked.clone();
        app.on_workspace_asked(move |_| asked.set(asked.get() + 1));
    }
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "d".into() });
    // The wait outlasted, as the window's clock reads it: the timer
    // taken in first, then the clock walked past its interval.
    slint::platform::update_timers_and_animations();
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(250));
        slint::platform::update_timers_and_animations();
    }
    assert!(
        app.global::<crate::SliderHold>().get_held(),
        "the hold is a slider's"
    );
    assert_eq!(
        app.get_speed_held().as_str(),
        "speed-temperature",
        "armed as its own chord's press arms it"
    );
    app.invoke_speed_stepped(2.0);
    assert!(near(app.get_temperature(), 5600.0), "the setting stepped");
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "d".into() });
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "the key's release ends it"
    );
    assert_eq!(asked.get(), 0, "and the tap never ran");
}

/// The wait is the Settings sheet's slider's (issue 375): a shorter
/// one arms the hold within a press the default would have let go as
/// the key's own, a longer one leaves that press the key's own
/// action's.
#[test]
fn the_wait_is_the_settings_sheets_slider_s() {
    let app = crate::testing::window(1);
    crate::keys::set_for_tests("speed-temperature", "D");
    install(&app);
    let asked = Rc::new(Cell::new(0));
    {
        let asked = asked.clone();
        app.on_workspace_asked(move |_| asked.set(asked.get() + 1));
    }
    // A shorter wait: 250 ms held is past it, the hold the setting's.
    app.set_speed_wait(200.0);
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "d".into() });
    slint::platform::update_timers_and_animations();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(250));
    slint::platform::update_timers_and_animations();
    assert!(
        app.global::<crate::SliderHold>().get_held(),
        "the shorter wait outlasted"
    );
    app.invoke_speed_stepped(2.0);
    assert!(
        near(app.get_temperature(), 5600.0),
        "the setting stepped under it"
    );
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "d".into() });
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "the key's release ends it"
    );
    assert_eq!(asked.get(), 0, "the tap never ran");
    // A longer one: 750 ms held is short of it still, the press the
    // key's own action's on its release.
    app.set_speed_wait(1000.0);
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "d".into() });
    slint::platform::update_timers_and_animations();
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(250));
        slint::platform::update_timers_and_animations();
    }
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "750 ms is a shorter press than the slider leaves"
    );
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "d".into() });
    assert_eq!(asked.get(), 1, "the press runs the key's own action");
}

/// A key the hold owns pressed while a tap waits (issue 375): the
/// wait ends at once and the hold arms, the Space neither the zoom's
/// nor the reset's until the hold is, and the waiting key's own
/// action never running.
#[test]
fn a_space_pressed_while_the_tap_waits_arms_the_hold_at_once() {
    let app = crate::testing::window(1);
    crate::keys::set_for_tests("speed-temperature", "D");
    install(&app);
    let asked = Rc::new(Cell::new(0));
    {
        let asked = asked.clone();
        app.on_workspace_asked(move |_| asked.set(asked.get() + 1));
    }
    let zoomed = Rc::new(Cell::new(0));
    {
        let zoomed = zoomed.clone();
        app.on_zoom_key(move |_| zoomed.set(zoomed.get() + 1));
    }
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "d".into() });
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: " ".into() });
    assert!(
        app.global::<crate::SliderHold>().get_held(),
        "the Space under the waiting key arms the hold at once"
    );
    assert_eq!(
        app.get_speed_held().as_str(),
        "speed-temperature",
        "and the waiting key is the setting's"
    );
    assert_eq!(zoomed.get(), 0, "the Space is no zoom under a waiting key");
    app.invoke_speed_stepped(2.0);
    assert!(
        near(app.get_temperature(), 5600.0),
        "the setting steps under it"
    );
    // The Space under the hold is the reset's, its press eaten as
    // the hold's own.
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: " ".into() });
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: " ".into() });
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "d".into() });
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "the key's release ends it"
    );
    assert_eq!(asked.get(), 0, "the tap never ran");
    assert_eq!(zoomed.get(), 0, "and no zoom the whole way");
}

/// Esc pressed while a tap waits: the whole key is let go, the tap
/// with it, neither the hold nor the key's own action running.
#[test]
fn esc_pressed_while_the_tap_waits_drops_the_tap() {
    let app = crate::testing::window(1);
    crate::keys::set_for_tests("speed-temperature", "D");
    install(&app);
    let asked = Rc::new(Cell::new(0));
    {
        let asked = asked.clone();
        app.on_workspace_asked(move |_| asked.set(asked.get() + 1));
    }
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "d".into() });
    app.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    assert_eq!(app.get_speed_tap().as_str(), "", "the wait dropped");
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "d".into() });
    assert_eq!(asked.get(), 0, "the tap never ran");
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "and no hold armed"
    );
}

/// Midtones (issue 375): a Light slider that ships on no key, its
/// line reading None until the user gives it one. Given a plain key
/// nobody else holds, the hold arms at once as the Shift chords' do,
/// and the steps move it by its slider's own and tell it as its
/// slider does.
#[test]
fn midtones_moved_by_a_plain_key_the_user_gives_it() {
    let app = crate::testing::window(1);
    crate::keys::set_for_tests("speed-midtones", "A");
    install(&app);
    let seen = Rc::new(Cell::new(0));
    {
        let seen = seen.clone();
        app.on_view_changed(move || seen.set(seen.get() + 1));
    }
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "a".into() });
    assert!(
        app.global::<crate::SliderHold>().get_held(),
        "a key only the setting holds arms at once, no wait under it"
    );
    assert_eq!(
        app.get_speed_held().as_str(),
        "speed-midtones",
        "read by its name, for it ships on no key"
    );
    app.invoke_speed_stepped(1.0);
    assert!(
        near(app.get_midtones(), 0.05),
        "one step of the slider's own"
    );
    assert!(
        app.get_status().as_str().contains("Midtones +0.05 EV"),
        "told as its slider tells it: {}",
        app.get_status()
    );
    assert_eq!(seen.get(), 1, "and the viewport asked to preview it");
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "a".into() });
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "the key's release ends it"
    );
    assert!(near(app.get_midtones(), 0.05), "and the value stands");
}

/// A rating key held by a setting (issue 375): the fixed line shares
/// the key as an action does — a short press rates, the press held
/// past the wait the setting's, and no rating the whole way down it.
#[test]
fn a_rating_key_held_by_a_setting_rates_on_a_short_press() {
    let app = crate::testing::window(1);
    crate::keys::set_for_tests("speed-midtones", "1");
    install(&app);
    let rated = Rc::new(Cell::new(0));
    {
        let rated = rated.clone();
        app.on_meta_key(move |_| {
            rated.set(rated.get() + 1);
            true
        });
    }
    // The short press: released before the wait is out, the rating's.
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "1".into() });
    assert_eq!(rated.get(), 0, "the press alone runs nothing");
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "and arms no hold at once, the rating's key it is"
    );
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "1".into() });
    assert_eq!(rated.get(), 1, "the short press rates");
    // The hold: kept past the wait, the setting's.
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "1".into() });
    slint::platform::update_timers_and_animations();
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(250));
        slint::platform::update_timers_and_animations();
    }
    assert!(
        app.global::<crate::SliderHold>().get_held(),
        "the wait outlasted, the hold is the setting's"
    );
    app.invoke_speed_stepped(1.0);
    assert!(
        near(app.get_midtones(), 0.05),
        "one step of the slider's own"
    );
    assert_eq!(rated.get(), 1, "and no rating the whole way");
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "1".into() });
    assert!(
        !app.global::<crate::SliderHold>().get_held(),
        "the key's release ends it"
    );
    assert_eq!(rated.get(), 1, "and nothing rated on the way out");
}
