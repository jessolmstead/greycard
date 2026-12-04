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
//! We tag the layer with the monitor profile the table was built for
//! instead. On that display ColorSync's conversion is the identity,
//! so the picture is converted once and keeps the display's gamut;
//! moved to another display it is converted from that profile to the
//! new one, as any tagged picture is. sRGB is tagged sRGB, as wgpu
//! has it. Slint draws its own controls as sRGB values into the same
//! layer, so under a wide profile they are shown unmatched, as they
//! were before 30.0.2 and as they are on Linux: greys as they are,
//! colors a little stronger.
//!
//! wgpu tags the layer again at every `configure` (a resize, an
//! outdated surface), so the tag is checked after each frame is drawn
//! and before it is presented, when every `configure` for that frame
//! is done.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2_core_foundation::{CFData, CFRetained, CFString};
use objc2_core_graphics::{
    CGColorSpace, CGColorSpaceModel, kCGColorSpaceAdobeRGB1998, kCGColorSpaceDisplayP3,
    kCGColorSpaceSRGB,
};
use objc2_quartz_core::{CALayer, CAMetalLayer};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::display::{Lut3d, MonitorProfile};
use crate::export;

/// The space made for a monitor profile, made once per change of
/// profile rather than per frame; `None` only if not even sRGB could
/// be made, and the layer is then left as wgpu tags it.
struct Made {
    monitor: MonitorProfile,
    space: Option<CFRetained<CGColorSpace>>,
    /// Whether the log has said the layer took it.
    said: bool,
}

thread_local! {
    static MADE: RefCell<Option<Made>> = const { RefCell::new(None) };
}

/// Tags the window's Metal layer with `monitor`'s space where it has
/// another. Called on the main thread after a frame is drawn.
pub(crate) fn follow(window: &slint::Window, monitor: &MonitorProfile) {
    MADE.with(|made| {
        let mut made = made.borrow_mut();
        if made.as_ref().is_none_or(|m| m.monitor != *monitor) {
            *made = Some(Made {
                monitor: monitor.clone(),
                space: space_for(monitor),
                said: false,
            });
        }
        let Some(made) = made.as_mut() else {
            return;
        };
        let Some(space) = made.space.as_deref() else {
            return;
        };
        let retagged = window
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
                let same = layer
                    .colorspace()
                    .is_some_and(|current| std::ptr::eq(&*current, space));
                if !same {
                    layer.setColorspace(Some(space));
                }
                !same
            })
            .unwrap_or(false);
        if retagged && !made.said {
            made.said = true;
            tracing::info!(
                "window surface tagged {}, the viewport's space: ColorSync converts it to the \
                 display once",
                made.monitor.key()
            );
        } else if retagged {
            tracing::debug!("window surface tagged {} again", made.monitor.key());
        }
    });
}

/// The CGColorSpace for `monitor`: a standard by its name, a file
/// from its ICC data. sRGB, said, when that cannot be made, or when
/// the display table falls back to sRGB for it (`sync_display`), so
/// the tag never names a profile the values are not in.
fn space_for(monitor: &MonitorProfile) -> Option<CFRetained<CGColorSpace>> {
    let named = |name: &CFString| CGColorSpace::with_name(Some(name));
    // SAFETY (each `unsafe` below that reads a `kCGColorSpace`):
    // CoreGraphics' constant names, read as the statics they are.
    let srgb = || named(unsafe { kCGColorSpaceSRGB });
    let space = match monitor {
        MonitorProfile::Srgb => return srgb(),
        MonitorProfile::DisplayP3 => named(unsafe { kCGColorSpaceDisplayP3 }),
        MonitorProfile::AdobeRgb => named(unsafe { kCGColorSpaceAdobeRGB1998 }),
        MonitorProfile::File(path) => {
            if let Err(e) = Lut3d::build(export::Space::Srgb, monitor, None) {
                tracing::warn!(
                    "window surface left sRGB: the display table cannot use {}: {e:#}",
                    path.display()
                );
                return srgb();
            }
            match std::fs::read(path) {
                Ok(icc) => {
                    let data = CFData::from_bytes(&icc);
                    // SAFETY: the argument is a CFData, as the call takes.
                    unsafe { CGColorSpace::with_icc_data(Some(&data)) }
                }
                Err(e) => {
                    tracing::warn!("window surface left sRGB: {}: {e}", path.display());
                    return srgb();
                }
            }
        }
    };
    space
        .filter(|s| CGColorSpace::model(Some(&**s)) == CGColorSpaceModel::RGB)
        .or_else(|| {
            tracing::warn!(
                "window surface left sRGB: ColorSync makes no RGB space of {}",
                monitor.key()
            );
            srgb()
        })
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
