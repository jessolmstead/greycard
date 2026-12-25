//! Full screen, from F11, and back to the window as it was.
//!
//! Slint hands the toggle to winit, which on leaving puts the window
//! back where and how large it was: on Windows the placement saved on
//! entering, which holds the size and whether it was maximized; on X11
//! and Wayland the window manager's own memory of it. Slint holds the
//! layout's minimum off the window while it is full screen and sets it
//! again on leaving, so a minimum taller than the screen would push the
//! restored window past the screen's foot; the side pane scrolls rather
//! than lift it (`ScrollPane` in greycard-slint's `ui/app.slint`).
//!
//! What Slint does not keep is the maximized state: it follows what
//! winit reports, and Windows reports a full-screen window as not
//! maximized. So the state before is kept here and put back on
//! leaving, in case the platform's restore does not; maximizing a
//! window the restore maximized already is nothing. A window that
//! left full screen by the platform's own (a window manager's key)
//! forgets it, so a later entry by the platform is not taken for ours.
//!
//! A window closed full screen opens so (`kept`): as the window it was
//! under, then full screen by this same way in once it is shown
//! (`reopen`), keeping the maximize it opened with to put back.

use std::cell::Cell;

use slint::ComponentHandle;

use crate::App;

thread_local! {
    /// Whether the window was maximized when we took it full screen;
    /// None when we did not, as when a Mac's green button did, or
    /// once it has left full screen since.
    static BEFORE: Cell<Option<bool>> = const { Cell::new(None) };
    /// The screen with the menus is on (`App.display-mode` 1), and the
    /// window it was before: what to put back when it goes.
    static SCREEN: Cell<bool> = const { Cell::new(false) };
    static SCREEN_WAS_MAXIMIZED: Cell<bool> = const { Cell::new(false) };
    static SCREEN_BEFORE: std::cell::RefCell<Option<ScreenFrame>> = const {
        std::cell::RefCell::new(None)
    };
    /// The mode 1 asked for before the window had left native full
    /// screen: applied once it is out, since a style mask changed while
    /// macOS animates the Space away crashes the window.
    static PENDING_SCREEN: Cell<bool> = const { Cell::new(false) };
    /// We asked to leave full screen, and the platform has not said it
    /// is out yet.
    static LEAVING: Cell<bool> = const { Cell::new(false) };
}

/// A window's frame before the screen with the menus took it: where it
/// was, its size inside the decorations, and whether it was maximized.
/// None for a backend without a winit window, as the tests'.
struct ScreenFrame {
    position: Option<slint::winit_030::winit::dpi::PhysicalPosition<i32>>,
    size: slint::winit_030::winit::dpi::PhysicalSize<u32>,
    maximized: bool,
}

/// Wire the menu's item and F11 (the window's key handler) to the
/// toggle, and the display modes to the frame they ask for.
pub(crate) fn install(app: &App) {
    BEFORE.with(|b| b.set(None));
    SCREEN.with(|s| s.set(false));
    SCREEN_WAS_MAXIMIZED.with(|m| m.set(false));
    SCREEN_BEFORE.with(|b| *b.borrow_mut() = None);
    PENDING_SCREEN.with(|p| p.set(false));
    LEAVING.with(|l| l.set(false));
    let app_weak = app.as_weak();
    app.on_full_screen_toggled(move || {
        if let Some(app) = app_weak.upgrade() {
            toggle(app.window());
        }
    });
    let app_weak = app.as_weak();
    app.on_screen_menus_off(move || {
        if let Some(app) = app_weak.upgrade() {
            screen::leave(app.window());
        }
    });
    let app_weak = app.as_weak();
    app.on_display_mode_changed(move || {
        if let Some(app) = app_weak.upgrade() {
            screen::apply(&app, app.get_display_mode());
        }
    });
}

/// The screen with the menus (Photoshop's full screen with the menu
/// bar): a borderless window over the screen's visible area, so the
/// menu bar and the Dock stay. Slint has no visible frame of its own,
/// so the window is maximized while it still wears its decorations —
/// the platform's own zoom, which is that area — and the decorations go
/// afterwards, which keeps the frame. Leaving puts the decorations back
/// and the size and place the window had.
mod screen {
    use super::{
        ScreenFrame, LEAVING, PENDING_SCREEN, SCREEN, SCREEN_BEFORE, SCREEN_WAS_MAXIMIZED,
    };
    use crate::App;
    use slint::winit_030::WinitWindowAccessor;
    use slint::ComponentHandle;
    use std::cell::Cell;
    use std::time::Duration;

    pub(super) fn apply(app: &App, mode: i32) {
        if mode == 1 {
            if app.window().is_fullscreen() || LEAVING.with(Cell::get) {
                // The platform is still putting the window back: wait for
                // it, with a timer in case no resize ever says so.
                PENDING_SCREEN.with(|p| p.set(true));
                let weak = app.as_weak();
                slint::Timer::single_shot(Duration::from_millis(600), move || {
                    if let Some(app) = weak.upgrade() {
                        settle(&app);
                    }
                });
                return;
            }
            enter(app);
        } else {
            PENDING_SCREEN.with(|p| p.set(false));
            leave(app.window());
        }
    }

    /// The window is out of full screen: the mode 1 put off, if it is
    /// still wanted. Called a moment after the resize, never inside it.
    pub(super) fn settle_later(app: &App) {
        if !PENDING_SCREEN.with(Cell::get) {
            return;
        }
        // macOS animates the Space away for about a third of a second:
        // the style mask waits for it to be done.
        let weak = app.as_weak();
        slint::Timer::single_shot(Duration::from_millis(350), move || {
            if let Some(app) = weak.upgrade() {
                settle(&app);
            }
        });
    }

    fn settle(app: &App) {
        if !PENDING_SCREEN.with(Cell::get) {
            return;
        }
        if app.get_display_mode() != 1 || app.window().is_fullscreen() {
            PENDING_SCREEN.with(|p| p.set(false));
            return;
        }
        PENDING_SCREEN.with(|p| p.set(false));
        LEAVING.with(|l| l.set(false));
        enter(app);
    }

    fn enter(app: &App) {
        let window = app.window();
        if SCREEN.with(Cell::get) {
            return;
        }
        SCREEN.with(|s| s.set(true));
        let was_maximized = window.is_maximized();
        tracing::info!(
            "window: the screen asked from maximized {was_maximized} of {:?}",
            window.size()
        );
        SCREEN_WAS_MAXIMIZED.with(|m| m.set(was_maximized));
        SCREEN_BEFORE.with(|b| {
            *b.borrow_mut() = window.with_winit_window(|w| ScreenFrame {
                position: w.outer_position().ok(),
                size: w.inner_size(),
                maximized: was_maximized,
            });
        });
        // A Mac: the window's own frame, over the whole screen but the
        // menu bar, the Dock floating above it. The platform's zoom
        // would stop at the Dock, which is short of a full screen.
        #[cfg(target_os = "macos")]
        cover::mac(app, was_maximized);
        #[cfg(not(target_os = "macos"))]
        if !was_maximized {
            window.set_maximized(true);
        }
        tracing::info!("window: the screen with the menus");
    }

    pub(super) fn leave(window: &slint::Window) {
        if !SCREEN.with(Cell::get) {
            return;
        }
        SCREEN.with(|s| s.set(false));
        let frame = SCREEN_BEFORE.with(|b| b.borrow_mut().take());
        // The title bar and its buttons back, the window as titled as
        // the run found it: `cover::mac` hid them in place.
        #[cfg(target_os = "macos")]
        cover::off(window);
        if let Some(frame) = frame {
            if frame.maximized {
                window.set_maximized(true);
            } else {
                window.set_maximized(false);
                window.with_winit_window(|w| {
                    if let Some(position) = frame.position {
                        w.set_outer_position(position);
                    }
                    let _ = w.request_inner_size(frame.size);
                });
            }
        } else if !SCREEN_WAS_MAXIMIZED.with(Cell::get) {
            // No winit window, as under the tests' backend: the zoom we
            // asked for is all there is to undo.
            window.set_maximized(false);
        }
        tracing::info!("window: the screen with the menus off");
    }

    /// The screen full but the menu bar: the window's frame, from the
    /// screen's bottom to the menu bar's top, through AppKit, whose own
    /// setters keep a window inside the visible area. The title bar and
    /// its buttons are hidden in place, the window staying one the
    /// keyboard can reach: a borderless one could not be the key
    /// window, which froze the interface.
    #[cfg(target_os = "macos")]
    mod cover {
        use super::App;
        use objc2_app_kit::{
            NSScreen, NSWindow, NSWindowButton, NSWindowStyleMask, NSWindowTitleVisibility,
        };
        use objc2_foundation::NSRect;
        use slint::winit_030::winit::dpi::{PhysicalPosition, PhysicalSize};
        use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use slint::winit_030::WinitWindowAccessor;
        use slint::ComponentHandle;

        pub(super) fn mac(app: &App, was_maximized: bool) {
            if was_maximized {
                app.window().set_maximized(false);
            }
            app.window().with_winit_window(|w| {
                let Some(ns_window) = window_of(w) else {
                    return;
                };
                hide_title_bar(&ns_window);
                let Some((frame, full)) = screens() else {
                    return;
                };
                ns_window.setFrame_display(frame, true);
                ns_window.makeKeyAndOrderFront(None);
                // What AppKit held after its own constraints said is what
                // the window tells winit here, for the layout to take
                // the whole of it: the setters it would use are the ones
                // that kept the window inside the visible area.
                let held = ns_window.frame();
                let scale = w.scale_factor();
                let top = (full.origin.y + full.size.height) - (held.origin.y + held.size.height);
                w.set_outer_position(PhysicalPosition::new(
                    (held.origin.x * scale).round() as i32,
                    (top * scale).round() as i32,
                ));
                let _ = w.request_inner_size(PhysicalSize::new(
                    (held.size.width * scale).round() as u32,
                    (held.size.height * scale).round() as u32,
                ));
                tracing::info!(
                    "window: the cover set the frame {}x{} at {},{} of the screen's",
                    held.size.width,
                    held.size.height,
                    held.origin.x,
                    held.origin.y
                );
            });
        }

        pub(super) fn off(window: &slint::Window) {
            window.with_winit_window(|w| {
                let Some(ns_window) = window_of(w) else {
                    return;
                };
                show_title_bar(&ns_window);
            });
        }

        /// The window's own NSWindow, through the view's live handle, as
        /// `layer_space` asks for the view it is.
        fn window_of(
            w: &slint::winit_030::winit::window::Window,
        ) -> Option<objc2::rc::Retained<NSWindow>> {
            let handle = w.window_handle().ok()?.as_raw();
            let RawWindowHandle::AppKit(handle) = handle else {
                return None;
            };
            let ns_view =
                unsafe { (handle.ns_view.as_ptr() as *mut objc2_app_kit::NSView).as_ref() }?;
            ns_view.window()
        }

        /// The title bar out of sight, the window still titled, so it
        /// can be the window's key. Full size has the content under it.
        fn hide_title_bar(ns_window: &NSWindow) {
            let mask = ns_window.styleMask();
            ns_window.setStyleMask(mask | NSWindowStyleMask::FullSizeContentView);
            ns_window.setTitlebarAppearsTransparent(true);
            ns_window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
            for button in [
                NSWindowButton::CloseButton,
                NSWindowButton::MiniaturizeButton,
                NSWindowButton::ZoomButton,
            ] {
                if let Some(button) = ns_window.standardWindowButton(button) {
                    button.setHidden(true);
                }
            }
        }

        /// The title bar as the run found it.
        fn show_title_bar(ns_window: &NSWindow) {
            let mask = ns_window.styleMask();
            ns_window.setStyleMask(mask.difference(NSWindowStyleMask::FullSizeContentView));
            ns_window.setTitlebarAppearsTransparent(false);
            ns_window.setTitleVisibility(NSWindowTitleVisibility::Visible);
            for button in [
                NSWindowButton::CloseButton,
                NSWindowButton::MiniaturizeButton,
                NSWindowButton::ZoomButton,
            ] {
                if let Some(button) = ns_window.standardWindowButton(button) {
                    button.setHidden(false);
                }
            }
        }

        /// The main screen's frame and visible frame, AppKit's points:
        /// the visible frame keeps the menu bar's and the Dock's lines
        /// off.
        fn screens() -> Option<(NSRect, NSRect)> {
            use objc2::MainThreadMarker;
            let mtm = MainThreadMarker::new()?;
            let screen = NSScreen::mainScreen(mtm)?;
            Some((screen.frame(), screen.visibleFrame()))
        }
    }
}

/// The window resized, full screen or not as winit has it: out of
/// full screen, whatever we kept from our entry is spent, and the mode
/// 1 put off until then goes on once the platform has let go.
pub(crate) fn resized(app: Option<&App>, full: bool) {
    if !full {
        BEFORE.with(|b| b.set(None));
        // The Space's animation outlives the first resize it sends:
        // what was put off waits for the settle, not for this.
        if let Some(app) = app {
            screen::settle_later(app);
        }
    }
}

/// Full screen, or back out of it to the window as it was.
fn toggle(window: &slint::Window) {
    if window.is_fullscreen() {
        window.set_fullscreen(false);
        let maximized = BEFORE.with(Cell::take) == Some(true);
        if maximized && !window.is_maximized() {
            window.set_maximized(true);
        }
        // macOS animates the Space away: nothing may change the window's
        // style until it has finished, and the resize says when.
        LEAVING.with(|l| l.set(true));
        tracing::info!(
            "window: full screen off{}",
            if maximized { ", maximized" } else { "" }
        );
    } else {
        enter(window, window.is_maximized(), "");
    }
}

/// Full screen, from a window maximized or not (`maximized`), kept to
/// put back on leaving.
fn enter(window: &slint::Window, maximized: bool, why: &str) {
    let size = window.size();
    BEFORE.with(|b| b.set(Some(maximized)));
    LEAVING.with(|l| l.set(false));
    window.set_fullscreen(true);
    tracing::info!(
        "window: full screen{why}, from {}x{}{}",
        size.width,
        size.height,
        if maximized { " maximized" } else { "" }
    );
}

/// Full screen again, as the last run closed it, once the window is
/// shown: from the window it opened as, `maximized` as it was kept,
/// though X11 may not have it maximized yet. Nothing when it is full
/// screen already.
pub(crate) fn reopen(app: &App, maximized: bool) {
    if !app.window().is_fullscreen() {
        enter(app.window(), maximized, " as it was closed");
        // A native full screen no menu item offers, as F11's own.
        app.set_display_mode(3);
    }
}

// The tests press F11, so they run where it is bound: on a Mac it is
// not, and the toggle is reached from the menu.
#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use crate::testing::{click, press, type_text};
    use crate::App;
    use slint::platform::{Key, WindowEvent};
    use slint::ComponentHandle;

    fn develop_window() -> (
        App,
        std::rc::Rc<crate::Shared>,
        std::rc::Rc<crate::worker::Worker>,
    ) {
        let app = crate::testing::window(3);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (state, worker) = crate::testing::state_for(&app, crate::testing::folder(3));
        app.invoke_select(0);
        (app, state, worker)
    }

    fn full(app: &App) -> bool {
        app.window().is_fullscreen()
    }

    /// F11 takes the window full screen and back in the grid, the
    /// lightbox, the loupe, Develop, Cull, and the crop.
    #[test]
    fn f11_goes_full_screen_and_back_in_every_view() {
        let (app, _state, _worker) = develop_window();
        type InView = dyn Fn(&App) -> bool;
        let views: [(&str, &InView); 5] = [
            ("g", &|a| a.get_grid_open()),
            ("l", &|a| a.get_lightbox()),
            ("e", &|a| {
                a.get_cull_mode() && !a.get_grid_open() && !a.get_lightbox()
            }),
            ("d", &|a| !a.get_cull_mode() && !a.get_grid_open()),
            ("r", &|a| a.get_crop_mode()),
        ];
        for (key, is_in) in views {
            press(&app, key);
            assert!(is_in(&app), "{key} took the view");
            press(&app, Key::F11);
            assert!(full(&app), "{key}: full screen");
            assert!(is_in(&app), "{key}: the view kept");
            press(&app, Key::F11);
            assert!(!full(&app), "{key}: back");
            if key == "l" {
                press(&app, "l");
            }
        }
    }

    /// A maximized window comes back maximized, though the platform
    /// reported it not while full screen, as Windows does; one that
    /// was not stays as it was.
    #[test]
    fn leaving_full_screen_puts_back_a_maximized_window() {
        let (app, _state, _worker) = develop_window();
        press(&app, Key::F11);
        press(&app, Key::F11);
        assert!(!app.window().is_maximized());

        app.window().set_maximized(true);
        press(&app, Key::F11);
        assert!(full(&app));
        app.window().set_maximized(false);
        press(&app, Key::F11);
        assert!(!full(&app));
        assert!(app.window().is_maximized(), "maximized again");

        // Full screen by the platform's own (a Mac's green button):
        // out again by F11 or the menu, nothing kept to put back.
        app.window().set_maximized(false);
        app.window().set_fullscreen(true);
        app.invoke_full_screen_toggled();
        assert!(!full(&app));
        assert!(!app.window().is_maximized());
    }

    /// Maximized while full screen, from a window that was not: left
    /// as Slint has it, maximized, for the platform's restore to
    /// settle; we unmaximize nothing.
    #[test]
    fn a_window_maximized_while_full_screen_is_left_so() {
        let (app, _state, _worker) = develop_window();
        press(&app, Key::F11);
        app.window().set_maximized(true);
        press(&app, Key::F11);
        assert!(!full(&app));
        assert!(app.window().is_maximized());
    }

    /// In by the menu while maximized, out by the platform's own,
    /// unmaximized, in by the platform again and out by F11: not
    /// maximized, since what we kept went with the platform's leaving.
    #[test]
    fn a_platforms_leaving_forgets_what_was_kept() {
        let (app, _state, _worker) = develop_window();
        app.window().set_maximized(true);
        app.invoke_full_screen_toggled();
        assert!(full(&app));
        // A window manager's key, as winit's Resized reports it.
        app.window().set_fullscreen(false);
        super::resized(false);
        app.window().set_maximized(false);
        app.window().set_fullscreen(true);
        super::resized(true);
        press(&app, Key::F11);
        assert!(!full(&app));
        assert!(!app.window().is_maximized(), "not maximized again");
    }

    /// Held, F11 is one toggle; under a sheet it does nothing, as the
    /// panes' keys do not.
    #[test]
    fn a_held_f11_toggles_once_and_a_sheet_keeps_it() {
        use crate::keys::menu_repeat;
        let (app, _state, _worker) = develop_window();
        // The menu takes F11 ahead of the key handler, and asks after
        // a repeat by what the window heard, as winit reports it.
        menu_repeat::key_pressed(false);
        app.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::F11.into(),
        });
        for _ in 0..3 {
            menu_repeat::key_pressed(true);
            app.window().dispatch_event(WindowEvent::KeyPressRepeated {
                text: Key::F11.into(),
            });
        }
        menu_repeat::key_released(false);
        app.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::F11.into(),
        });
        assert!(full(&app));
        press(&app, Key::F11);
        assert!(!full(&app));

        press(&app, "?");
        assert!(app.get_keys_open());
        let hidden = app.get_right_hidden();
        press(&app, Key::F8);
        press(&app, Key::F11);
        assert_eq!(app.get_right_hidden(), hidden, "F8 under the sheet");
        assert!(!full(&app), "F11 under the sheet");
    }

    /// Opened full screen as it was closed, over a maximized window:
    /// F11 then leaves it, maximized again though the platform reports
    /// it not, as F11's own way in does; over a normal one, normal.
    #[test]
    fn a_window_reopened_full_screen_leaves_as_it_was_under() {
        let (app, _state, _worker) = develop_window();
        super::reopen(app.window(), true);
        assert!(full(&app));
        // Asked twice (a second event before the first took): once.
        super::reopen(app.window(), true);
        app.window().set_maximized(false);
        press(&app, Key::F11);
        assert!(!full(&app));
        assert!(app.window().is_maximized(), "maximized again");

        app.window().set_maximized(false);
        super::reopen(app.window(), false);
        assert!(full(&app));
        press(&app, Key::F11);
        assert!(!full(&app));
        assert!(!app.window().is_maximized());
    }

    /// Typing in a field, the field keeps F11 as it keeps F8, and
    /// types neither; Escape gives the keys back.
    #[test]
    fn f11_in_a_field_is_as_the_panes_keys_are() {
        let (app, _state, _worker) = develop_window();
        // The title is on the Info tab.
        app.set_panel_tab("Info".into());
        crate::testing::settle(&app);
        let (at, size) = crate::testing::by_id(&app, "MetaSection::title-field");
        click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        type_text(&app, "Du");
        assert!(!app.get_right_hidden());
        press(&app, Key::F8);
        assert!(!app.get_right_hidden(), "the field keeps F8");
        press(&app, Key::F11);
        assert!(!full(&app), "the field keeps F11");
        assert_eq!(app.get_texts_typed().title, "Du", "nothing typed");
        press(&app, Key::Escape);
        press(&app, Key::F11);
        assert!(full(&app), "the window's again");
    }
}

// Ctrl+Shift+F is bound in every view and on every platform, so these
// run where F11 is not: Mac has no F11, and the cycle is its way in.
#[cfg(test)]
mod modes {
    use crate::App;
    use slint::platform::{Key, WindowEvent};
    use slint::ComponentHandle;

    /// Ctrl+Shift+`key`, held in the order a hand presses them.
    fn chord(app: &App, key: Key) {
        let (control, shift) = (
            slint::SharedString::from(Key::Control),
            slint::SharedString::from(Key::Shift),
        );
        let text = slint::SharedString::from(key);
        for e in [
            WindowEvent::KeyPressed {
                text: shift.clone(),
            },
            WindowEvent::KeyPressed {
                text: control.clone(),
            },
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyReleased { text: text.clone() },
            WindowEvent::KeyReleased {
                text: control.clone(),
            },
            WindowEvent::KeyReleased {
                text: shift.clone(),
            },
        ] {
            app.window().dispatch_event(e);
        }
        slint::platform::update_timers_and_animations();
    }

    fn prepared() -> (
        App,
        std::rc::Rc<crate::Shared>,
        std::rc::Rc<crate::worker::Worker>,
    ) {
        let app = crate::testing::window(2);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (state, worker) = crate::testing::state_for(&app, crate::testing::folder(2));
        crate::testing::settle(&app);
        (app, state, worker)
    }

    /// The cycle: the window, the screen with the menus (the frame over
    /// the screen's visible area, the menu bar and the Dock still
    /// there, the title bar hidden in place), the screen with the
    /// picture alone, and back to the window, the panels coming back as
    /// they were. The frame is AppKit's own, in `cover::mac`, which the
    /// tests' backend has no window for: what this can see is that no
    /// native full screen and no maximize is asked for.
    #[test]
    fn the_display_modes_cycle() {
        let (app, _state, _worker) = prepared();
        assert_eq!(app.get_display_mode(), 0);
        assert!(!app.window().is_fullscreen());

        chord(&app, Key::F);
        crate::testing::settle(&app);
        assert_eq!(app.get_display_mode(), 1);
        assert!(!app.window().is_fullscreen(), "no native full screen");
        assert!(!app.window().is_maximized(), "no maximize either");
        assert!(!app.invoke_picture_only_active(), "the UI as it was");

        chord(&app, Key::F);
        crate::testing::settle(&app);
        assert!(app.window().is_fullscreen(), "native full screen");
        assert_eq!(app.get_display_mode(), 2);
        assert!(app.invoke_picture_only_active(), "the picture alone");

        chord(&app, Key::F);
        crate::testing::settle(&app);
        assert!(!app.window().is_fullscreen(), "the window again");
        assert_eq!(app.get_display_mode(), 0);
        assert!(!app.window().is_maximized(), "as it was before the screen");
        assert!(!app.invoke_picture_only_active(), "the panels back");
        assert!(!app.get_left_hidden() && !app.get_top_hidden());
    }

    /// What Tab put away by hand before the cycle stays away: the mode
    /// restores only the panels it put away itself.
    #[test]
    fn the_bare_mode_leaves_a_hands_own_folds_alone() {
        let (app, _state, _worker) = prepared();
        crate::testing::press(&app, Key::F7);
        crate::testing::settle(&app);
        assert!(app.get_left_hidden(), "the panel put away by hand");
        chord(&app, Key::F);
        chord(&app, Key::F);
        crate::testing::settle(&app);
        assert!(app.invoke_picture_only_active());
        chord(&app, Key::F);
        crate::testing::settle(&app);
        assert!(app.get_left_hidden(), "the hand's own still away");
        assert!(!app.get_top_hidden(), "the bar Tab's back");
    }

    /// The window left full screen by the platform, as a Mac's green
    /// button does, is the window again, whatever mode it was in.
    #[test]
    fn leaving_full_screen_by_another_hand_is_the_window_again() {
        let (app, _state, _worker) = prepared();
        chord(&app, Key::F);
        chord(&app, Key::F);
        crate::testing::settle(&app);
        assert_eq!(app.get_display_mode(), 2);
        app.window().set_fullscreen(false);
        crate::testing::settle(&app);
        assert_eq!(app.get_display_mode(), 0);
        assert!(!app.invoke_picture_only_active(), "the panels back");
    }
}
