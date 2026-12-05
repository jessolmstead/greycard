// Added by greycard on 2026-12-04 (GPL-3.0-or-later, as greycard is).
//
// The interface's colors re-encoded for a window whose surface is not
// sRGB. A Mac's window can be tagged with the monitor's color space so
// a picture already encoded for that monitor is shown as it is; the
// interface, drawn as sRGB values, would then be read through that
// space and change (greys darker under Adobe RGB's 2.2 curve). With a
// re-encoding set, every color the renderer draws (fills, strokes,
// text, shadows, gradient stops, the clear) and every pixel buffer it
// uploads (icons, thumbnails, Rust-drawn images) is re-encoded first,
// so the window server shows them as an sRGB window would. A native
// texture, which is how the picture comes, is drawn as it is.
//
// None is set by default, and then nothing changes: every color and
// buffer goes to femtovg as it came.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use i_slint_core::graphics::{Rgba8Pixel, SharedImageBuffer, SharedPixelBuffer};

/// Re-encodes straight (not premultiplied) RGBA in place, alpha left as
/// it is.
pub type Reencode = Rc<dyn Fn(&mut [[u8; 4]])>;

thread_local! {
    static NOW: RefCell<Option<Reencode>> = const { RefCell::new(None) };
    /// Moved at every `set_interface_colors`: the renderer empties its
    /// caches, made under the last re-encoding, when it sees a change.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    /// Colors re-encoded since the last change, a frame drawing the
    /// same few hundred over and over.
    static MEMO: RefCell<HashMap<[u8; 4], [u8; 4]>> = RefCell::new(HashMap::new());
}

/// Sets how what the renderer draws on this thread is re-encoded, or
/// `None` to draw it as it comes, the default. The renderer drops what
/// it has cached at its next frame, so everything is drawn again under
/// the new one.
pub fn set_interface_colors(reencode: Option<Reencode>) {
    NOW.with(|n| *n.borrow_mut() = reencode);
    MEMO.with(|m| m.borrow_mut().clear());
    GENERATION.with(|g| g.set(g.get() + 1));
}

pub(crate) fn generation() -> u64 {
    GENERATION.with(Cell::get)
}

fn now() -> Option<Reencode> {
    NOW.with(|n| n.borrow().clone())
}

/// One straight RGBA color, re-encoded.
pub(crate) fn color(rgba: [u8; 4]) -> [u8; 4] {
    let Some(reencode) = now() else {
        return rgba;
    };
    if let Some(done) = MEMO.with(|m| m.borrow().get(&rgba).copied()) {
        return done;
    }
    let mut px = [rgba];
    reencode(&mut px);
    MEMO.with(|m| {
        let mut memo = m.borrow_mut();
        // Fades pass through colors of their own: kept within bounds.
        if memo.len() >= 1 << 16 {
            memo.clear();
        }
        memo.insert(rgba, px[0]);
    });
    px[0]
}

/// Premultiplied RGBA bytes, re-encoded, or `None` with no re-encoding
/// set. Each pixel is taken back to straight, re-encoded, and
/// premultiplied again; a transparent one stays as it is.
pub(crate) fn premultiplied(data: &[u8]) -> Option<Vec<u8>> {
    let reencode = now()?;
    let mut px: Vec<[u8; 4]> = data
        .chunks_exact(4)
        .map(|p| {
            let a = u32::from(p[3]);
            let straight = |c: u8| {
                if a == 0 { 0 } else { ((u32::from(c) * 255 + a / 2) / a).min(255) as u8 }
            };
            [straight(p[0]), straight(p[1]), straight(p[2]), p[3]]
        })
        .collect();
    reencode(&mut px);
    Some(
        px.iter()
            .flat_map(|&[r, g, b, a]| {
                let a32 = u32::from(a);
                let times = |c: u8| ((u32::from(c) * a32 + 127) / 255) as u8;
                [times(r), times(g), times(b), a]
            })
            .collect(),
    )
}

/// A pixel buffer about to be uploaded, re-encoded, or `None` to upload
/// it as it is: no re-encoding set, or a format left alone.
pub(crate) fn buffer(buffer: &SharedImageBuffer) -> Option<SharedImageBuffer> {
    let reencode = now()?;
    let straight = |px: Vec<[u8; 4]>, width: u32, height: u32| {
        let mut px = px;
        reencode(&mut px);
        let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
        for (o, [r, g, b, a]) in out.make_mut_slice().iter_mut().zip(px) {
            *o = Rgba8Pixel { r, g, b, a };
        }
        out
    };
    match buffer {
        SharedImageBuffer::RGB8(b) => {
            let px = b.as_slice().iter().map(|p| [p.r, p.g, p.b, 255]).collect();
            Some(SharedImageBuffer::RGBA8(straight(px, b.width(), b.height())))
        }
        SharedImageBuffer::RGBA8(b) => {
            let px = b.as_slice().iter().map(|p| [p.r, p.g, p.b, p.a]).collect();
            Some(SharedImageBuffer::RGBA8(straight(px, b.width(), b.height())))
        }
        SharedImageBuffer::RGBA8Premultiplied(b) => {
            let bytes = premultiplied(b.as_bytes())?;
            let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(b.width(), b.height());
            out.make_mut_bytes().copy_from_slice(&bytes);
            Some(SharedImageBuffer::RGBA8Premultiplied(out))
        }
        #[cfg(feature = "image-pixel-format-gray8")]
        SharedImageBuffer::Gray8(b) => {
            let px = b.as_slice().iter().map(|&p| [p.0, p.0, p.0, 255]).collect();
            Some(SharedImageBuffer::RGBA8(straight(px, b.width(), b.height())))
        }
        _ => None,
    }
}
