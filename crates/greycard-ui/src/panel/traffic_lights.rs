//! The traffic lights on the toolbar's middle line under the macOS
//! themes. There the title bar is one with the toolbar
//! (`startup::titled`), and AppKit stands the lights in a title bar of
//! its own height, 28 points, above the 52 px toolbar's middle, where
//! a Mac app with a unified toolbar has them on it. So the title bar's
//! container is made as tall as the toolbar and each light centred in
//! it, as Electron's `trafficLightPosition` does; again whenever AppKit
//! may have laid them out anew (a resize, the focus, a frame drawn),
//! only when they are off the line.

/// The toolbar's height in Slint's logical pixels: `Theme.toolbar-height`
/// under the Studio themes, the unified title bar's strip under the
/// others and over the lightbox, which has no toolbar
/// (`toolbar-h`, app.slint).
#[cfg(any(target_os = "macos", test))]
const TOOLBAR: f64 = 52.0;
#[cfg(any(target_os = "macos", test))]
const STRIP: f64 = 28.0;

/// The height the lights are centred in, in Slint's logical pixels.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn band(mac_theme: bool, lightbox: bool) -> f64 {
    if mac_theme && !lightbox {
        TOOLBAR
    } else {
        STRIP
    }
}

/// Where a light's bottom edge stands in a band `height` points tall,
/// for a light `light` points tall: the middle, on a whole point.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn light_y(height: f64, light: f64) -> f64 {
    ((height - light) / 2.0).round()
}

/// The lights centred in a band `logical` Slint pixels tall, Slint
/// drawing `slint_scale` pixels to the logical one (the display's and
/// the user's scale), AppKit `backing` to the point. Nothing in full
/// screen, where AppKit keeps the title bar in a window of its own.
#[cfg(target_os = "macos")]
pub(crate) fn center(
    window: &slint::winit_030::winit::window::Window,
    logical: f64,
    slint_scale: f32,
) {
    use objc2_app_kit::{NSView, NSWindowButton};
    use objc2_foundation::NSPoint;
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    if window.fullscreen().is_some() {
        return;
    }
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    // SAFETY: winit's handle names the window's live content view, and
    // its event hook, where this runs, is on the main thread AppKit
    // wants.
    let view: &NSView = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    let Some(ns_window) = view.window() else {
        return;
    };
    let Some(close) = ns_window.standardWindowButton(NSWindowButton::CloseButton) else {
        return;
    };
    let backing = window.scale_factor();
    if backing <= 0.0 {
        return;
    }
    let height = logical * f64::from(slint_scale) / backing;
    let y = light_y(height, close.frame().size.height);
    if (close.frame().origin.y - y).abs() < 0.5 {
        return;
    }
    // SAFETY: the light's superviews are the window's title bar and its
    // container, the window's own while it lives.
    let Some(container) = (unsafe { close.superview() }).and_then(|bar| unsafe { bar.superview() })
    else {
        return;
    };
    let mut frame = container.frame();
    frame.size.height = height;
    frame.origin.y = ns_window.frame().size.height - height;
    container.setFrame(frame);
    for kind in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        if let Some(light) = ns_window.standardWindowButton(kind) {
            let at = light.frame().origin;
            light.setFrameOrigin(NSPoint::new(
                at.x,
                light_y(height, light.frame().size.height),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 52 px toolbar under the Studio themes; the strip elsewhere
    /// and over the lightbox, which hides the toolbar.
    #[test]
    fn the_lights_stand_in_the_toolbar_only_where_it_shows() {
        assert_eq!(band(true, false), 52.0);
        assert_eq!(band(true, true), 28.0);
        assert_eq!(band(false, false), 28.0);
    }

    /// A 14 point light in the 52 point toolbar stands 19 points up,
    /// its middle on the toolbar's; an odd remainder rounds.
    #[test]
    fn a_light_stands_on_the_middle_line() {
        assert_eq!(light_y(52.0, 14.0), 19.0);
        assert_eq!(light_y(28.0, 14.0), 7.0);
        assert_eq!(light_y(52.0, 13.0), 20.0);
    }
}
