//! A Mac's window tagged with the space the viewport's values are in.
//!
//! macOS color-matches every layer from the color space it is tagged
//! with to the display it is on. Since wgpu-hal 30.0.2 the Metal
//! surface's `configure` tags its `CAMetalLayer` sRGB on every call
//! (30.0.1 left it untagged, which macOS passes through unmatched).
//! The viewport's values are already the monitor's, through the
//! display table, so on a wide-gamut display the window server took
//! them for sRGB and converted them a second time: a flatter picture
//! than the export in Preview, unless the monitor was sRGB.
//!
//! We tag the layer with the monitor profile the table is built for
//! (the MONITOR section's choice, `monitor_settings`) instead. On that
//! display ColorSync's conversion is the identity, so the picture is
//! converted once and keeps the display's gamut; moved to another
//! display it is converted from that profile to the new one, as any
//! tagged picture is. sRGB is tagged sRGB, as wgpu has it. A chosen
//! ICC file that differs from macOS's own profile for the display is
//! now converted by ColorSync from that file to the display's profile,
//! where before 30.0.2 its values were shown as they were. Slint draws
//! its own controls as sRGB values into the same layer, so under a
//! wide profile they are shown unmatched, as they were before 30.0.2
//! and as they are on Linux: greys as they are, colors a little
//! stronger.
//!
//! wgpu tags the layer again at every `configure` (a resize, an
//! outdated surface), so the tag is checked after each frame is drawn
//! and before it is presented, when every `configure` for that frame
//! is done. It follows the choice from the first frame, whether or not
//! a picture is open.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2_core_foundation::{CFData, CFRetained, CFString};
use objc2_core_graphics::{
    CGColorSpace, CGColorSpaceModel, kCGColorSpaceAdobeRGB1998, kCGColorSpaceDisplayP3,
    kCGColorSpaceSRGB,
};
use objc2_quartz_core::{CALayer, CAMetalLayer};
use slint::SharedString;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::display::{Lut3d, Monitor, MonitorProfile};
use crate::{App, export};

/// The MONITOR section's choice as the panel has it: the choice, the
/// monitor named for System, and the file.
type Choice = (SharedString, SharedString, SharedString);

/// The tag made for a choice, made once per change of it rather than
/// per frame. `space` is `None` for a layer left untagged.
struct Made {
    choice: Choice,
    monitor: MonitorProfile,
    space: Option<CFRetained<CGColorSpace>>,
    /// Whether the log has said the layer took it.
    said: bool,
}

thread_local! {
    static MADE: RefCell<Option<Made>> = const { RefCell::new(None) };
}

/// Tags the window's Metal layer for the MONITOR section's choice
/// where it has another tag. Called on the main thread after each
/// frame is drawn.
pub(crate) fn follow(app: &App, monitors: &[Monitor]) {
    use slint::ComponentHandle;
    let choice = (
        app.get_display_profile(),
        app.get_display_monitor(),
        app.get_display_file(),
    );
    MADE.with(|made| {
        let mut made = made.borrow_mut();
        if made.as_ref().is_none_or(|m| m.choice != choice) {
            let (monitor, _) = crate::panel::startup::monitor_settings(app, monitors);
            *made = Some(Made {
                space: space_for(&monitor),
                choice,
                monitor,
                said: false,
            });
        }
        let Some(made) = made.as_mut() else {
            return;
        };
        let space = made.space.as_deref();
        let retagged = app
            .window()
            .with_winit_window(|w| {
                let Ok(handle) = w.window_handle() else {
                    return false;
                };
                let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
                    return false;
                };
                // SAFETY: winit's live NSView, borrowed for the
                // closure, asked on the main thread.
                let Some(layer) = (unsafe { metal_layer(handle.ns_view.cast().as_ref()) }) else {
                    return false;
                };
                // By content (CFEqual): Core Animation may hand back
                // a copy of the space it was given.
                let same = match (layer.colorspace(), space) {
                    (Some(current), Some(space)) => *current == *space,
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    layer.setColorspace(space);
                }
                !same
            })
            .unwrap_or(false);
        let tag = if made.space.is_some() {
            made.monitor.key()
        } else {
            "nothing".to_string()
        };
        if retagged && !made.said {
            made.said = true;
            tracing::info!(
                "window surface tagged {tag} for the viewport's {}: ColorSync converts it to \
                 the display once",
                made.monitor.key()
            );
        } else if retagged {
            tracing::debug!("window surface tagged {tag} again");
        }
    });
}

/// The tag for `monitor`: a standard by its name, a file from its ICC
/// data. sRGB, said, where the display table falls back to sRGB for
/// it (`sync_display`), so the tag never names a profile the values
/// are not in. `None`, said, for a file the table is built from but
/// ColorSync makes no RGB space of: the layer is left untagged, and
/// macOS shows its values as they are, one conversion (ours) where
/// the file describes this display, rather than taking the file's
/// values for sRGB and converting them again.
fn space_for(monitor: &MonitorProfile) -> Option<CFRetained<CGColorSpace>> {
    let named = |name: &CFString| CGColorSpace::with_name(Some(name));
    // SAFETY (each `unsafe` below that reads a `kCGColorSpace`):
    // CoreGraphics' constant names, read as the statics they are.
    let srgb = || named(unsafe { kCGColorSpaceSRGB });
    let rgb =
        |s: &CFRetained<CGColorSpace>| CGColorSpace::model(Some(&**s)) == CGColorSpaceModel::RGB;
    match monitor {
        MonitorProfile::Srgb => srgb(),
        MonitorProfile::DisplayP3 => named(unsafe { kCGColorSpaceDisplayP3 }).or_else(srgb),
        MonitorProfile::AdobeRgb => named(unsafe { kCGColorSpaceAdobeRGB1998 }).or_else(srgb),
        MonitorProfile::File(path) => {
            if let Err(e) = Lut3d::build(export::Space::Srgb, monitor, None) {
                tracing::warn!(
                    "window surface tagged sRGB: the display table cannot use {}: {e:#}",
                    path.display()
                );
                return srgb();
            }
            let icc = match std::fs::read(path) {
                Ok(icc) => icc,
                Err(e) => {
                    tracing::warn!("window surface tagged sRGB: {}: {e}", path.display());
                    return srgb();
                }
            };
            let data = CFData::from_bytes(&icc);
            // SAFETY: the argument is a CFData, as the call takes.
            let space = unsafe { CGColorSpace::with_icc_data(Some(&data)) }.filter(rgb);
            if space.is_none() {
                tracing::warn!(
                    "window surface left untagged: ColorSync makes no RGB space of {}, \
                     which the display table uses; its values are shown as they are",
                    path.display()
                );
            }
            space
        }
    }
}

/// The Metal layer wgpu draws the window into: the view's own layer
/// when that is one, else the sublayer it added (`raw-window-metal`),
/// the last added when there are more.
///
/// # Safety
///
/// `view` is a live NSView, and this runs on the main thread.
unsafe fn metal_layer(view: &objc2::runtime::AnyObject) -> Option<Retained<CAMetalLayer>> {
    let root: Option<Retained<CALayer>> = unsafe { objc2::msg_send![view, layer] };
    let root = root?;
    match root.downcast::<CAMetalLayer>() {
        Ok(layer) => Some(layer),
        Err(root) => {
            // SAFETY: read on the main thread, where the layers change.
            let sublayers = unsafe { root.sublayers() }?;
            sublayers
                .iter()
                .filter_map(|l| l.downcast::<CAMetalLayer>().ok())
                .last()
        }
    }
}
