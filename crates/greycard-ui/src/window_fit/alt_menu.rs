//! The mask brush's Alt kept from the menu bar on Windows.
//!
//! Windows gives the keyboard and the mouse to a window's menu bar when
//! Alt is let go of with no other key pressed. The window gets no
//! pointer events and is not redrawn until the menu closes, so a brush
//! erasing with Alt would stop with its cursor still an Erase.
//!
//! winit passes Alt's release on to Windows, which asks the window for
//! its menu with an `SC_KEYMENU` before the release is done with. That
//! one request is not passed on when the brush had the key. Alt with a
//! letter, Alt+Space, and F10 ask at other times and still work.

use std::cell::Cell;

/// Whose Alt it is, from its press to the end of its release.
#[derive(Default)]
struct AltKey {
    /// The brush was over the view at some point while the key was down.
    brush: Cell<bool>,
    /// The brush's release is being handled.
    releasing: Cell<bool>,
}

impl AltKey {
    /// The key down, or the repeat of one held. A new press forgets one
    /// whose release went to another window.
    fn pressed(&self, repeat: bool, brush: bool) {
        self.brush.set(brush || (repeat && self.brush.get()));
    }

    /// The key let go of. `handle` is what winit and Windows do with it.
    fn released<T>(&self, brush: bool, handle: impl FnOnce() -> T) -> T {
        self.releasing.set(self.brush.take() || brush);
        let result = handle();
        self.releasing.set(false);
        result
    }

    /// Whether a request for the menu by its key is dropped.
    fn drops_menu(&self) -> bool {
        self.releasing.get()
    }
}

#[cfg(windows)]
pub(crate) use windows::install;

#[cfg(windows)]
mod windows {
    use std::cell::OnceCell;

    use slint::ComponentHandle;
    use slint::winit_030::WinitWindowAccessor;
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_MENU;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SC_KEYMENU, WM_KEYDOWN, WM_KEYUP, WM_NCDESTROY, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    use super::AltKey;
    use crate::App;

    /// This hook's own number among the window's subclasses.
    const ID: usize = 0x6763_616d;

    struct Hook {
        app: slint::Weak<App>,
        alt: AltKey,
    }

    impl Hook {
        fn brush(&self) -> bool {
            self.app
                .upgrade()
                .is_some_and(|app| app.get_brush_has_alt())
        }
    }

    thread_local! {
        /// The one window's, on the thread it and its messages are on.
        static HOOK: OnceCell<Hook> = const { OnceCell::new() };
    }

    /// Takes the window's messages before winit does, from the first
    /// call that has a winit window.
    pub(crate) fn install(app: &App, window: &slint::Window) {
        if HOOK.with(|hook| hook.get().is_some()) {
            return;
        }
        let handle = window
            .with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
                _ => None,
            })
            .flatten();
        let Some(hwnd) = handle else {
            return;
        };
        HOOK.with(|hook| {
            hook.get_or_init(|| Hook {
                app: app.as_weak(),
                alt: AltKey::default(),
            });
        });
        // SAFETY: winit's live window, on the thread that made it, where
        // its events are handled. `heard` is a `SUBCLASSPROC`, and its
        // data is unused.
        if unsafe { SetWindowSubclass(hwnd, Some(heard), ID, 0) } == 0 {
            tracing::warn!("window: letting go of the mask brush's Alt may open the menu bar");
        }
    }

    unsafe extern "system" fn heard(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        // SAFETY: the arguments as Windows gave them, on the window's
        // own thread.
        let pass_on = || unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        if msg == WM_NCDESTROY {
            // SAFETY: as above. This is the window's last message.
            unsafe { RemoveWindowSubclass(hwnd, Some(heard), ID) };
            return pass_on();
        }
        // The thread may be ending, its statics gone.
        HOOK.try_with(|hook| {
            let hook = hook.get()?;
            match msg {
                WM_KEYDOWN | WM_SYSKEYDOWN if wparam == usize::from(VK_MENU) => {
                    // Bit 30: the key was down already.
                    hook.alt.pressed(lparam & (1 << 30) != 0, hook.brush());
                    None
                }
                WM_KEYUP | WM_SYSKEYUP if wparam == usize::from(VK_MENU) => {
                    Some(hook.alt.released(hook.brush(), pass_on))
                }
                // The low four bits are Windows' own. A letter's menu has
                // the letter in `lparam`.
                WM_SYSCOMMAND
                    if wparam & 0xfff0 == SC_KEYMENU as usize
                        && lparam == 0
                        && hook.alt.drops_menu() =>
                {
                    Some(0)
                }
                _ => None,
            }
        })
        .ok()
        .flatten()
        .unwrap_or_else(pass_on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a press and its release do to the menu asked for in between.
    fn drops(alt: &AltKey, at_press: bool, at_release: bool) -> bool {
        alt.pressed(false, at_press);
        let dropped = alt.released(at_release, || alt.drops_menu());
        assert!(!alt.drops_menu(), "only during the release");
        dropped
    }

    #[test]
    fn alt_let_go_by_the_brush_asks_for_no_menu() {
        let alt = AltKey::default();
        assert!(!drops(&alt, false, false), "no brush");
        assert!(drops(&alt, true, true));
        assert!(drops(&alt, true, false), "off the view since");
        assert!(drops(&alt, false, true), "onto the view since");
        assert!(!drops(&alt, false, false), "the last one forgotten");
    }

    /// A key held repeats, and the brush may cross the view between.
    #[test]
    fn a_held_alt_stays_the_brushs() {
        let alt = AltKey::default();
        alt.pressed(false, false);
        alt.pressed(true, true);
        alt.pressed(true, false);
        assert!(alt.released(false, || alt.drops_menu()));
    }

    /// Alt+Tab from the brush: the release goes to the other window.
    #[test]
    fn a_release_not_heard_is_forgotten_at_the_next_press() {
        let alt = AltKey::default();
        alt.pressed(false, true);
        assert!(!drops(&alt, false, false));
    }
}
