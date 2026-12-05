//! The interface's re-encoding in the renderer the window ships with,
//! femtovg on wgpu, our vendored copy: what a Mac sets for a window
//! tagged with the monitor's space (`layer_space`). Drawn off any
//! window, on a platform of the test's own whose window adapter
//! renders to a texture we read back.
//!
//! Fills and pixel buffers come out re-encoded, a native texture (how
//! the picture comes) as it went in, and with no re-encoding set, as
//! everywhere but a Mac, everything as it went in.

use std::cell::Cell;
use std::rc::{Rc, Weak};

use greycard_gpu::wgpu as gpu;
use greycard_viewport::display::{MonitorProfile, SrgbTo};
use slint::platform::femtovg_renderer::FemtoVGWGPURenderer;
use slint::platform::{Platform, PlatformError, Renderer, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize};

// No edition, as the editor's own build sets none.
#[allow(deprecated)]
mod swatches_ui {
    slint::slint! {
        export component Swatches inherits Window {
            in property <image> buffer;
            in property <image> native;
            background: #1a1a1a;
            // #6ea8ff and #e0645c, which Rust's tokens cannot hold.
            Rectangle { x: 64px; y: 0; width: 64px; height: 64px; background: rgb(110, 168, 255); }
            Rectangle { x: 128px; y: 0; width: 64px; height: 64px; background: rgb(224, 100, 92); }
            Image { x: 0; y: 64px; width: 64px; height: 64px; source: root.buffer; }
            Image { x: 64px; y: 64px; width: 64px; height: 64px; source: root.native; }
        }
    }
}
use swatches_ui::Swatches;

struct Adapter {
    window: slint::Window,
    renderer: FemtoVGWGPURenderer,
    size: Cell<PhysicalSize>,
}

impl WindowAdapter for Adapter {
    fn window(&self) -> &slint::Window {
        &self.window
    }
    fn size(&self) -> PhysicalSize {
        self.size.get()
    }
    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }
}

struct Headless(Rc<Adapter>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

// A row of the read back a multiple of wgpu's 256 bytes.
const W: u32 = 256;
const H: u32 = 128;

fn render(adapter: &Adapter, device: &gpu::Device, queue: &gpu::Queue) -> Vec<u8> {
    let texture = device.create_texture(&gpu::TextureDescriptor {
        label: Some("swatches"),
        size: gpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format: gpu::TextureFormat::Rgba8Unorm,
        usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    adapter
        .renderer
        .render_to_texture(&texture)
        .expect("rendering the swatches");
    let row = W * 4;
    let buffer = device.create_buffer(&gpu::BufferDescriptor {
        label: Some("swatches read back"),
        size: u64::from(row * H),
        usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        gpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(H),
            },
        },
        gpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(gpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(gpu::PollType::wait_indefinitely())
        .expect("waiting for the read back");
    rx.recv()
        .expect("map callback")
        .expect("mapping the read back");
    slice
        .get_mapped_range()
        .expect("reading the read back")
        .to_vec()
}

/// The pixel at the middle of the 64 px swatch at `(column, row)`.
fn swatch(frame: &[u8], column: u32, row: u32) -> [u8; 3] {
    let (x, y) = (column * 64 + 32, row * 64 + 32);
    let i = ((y * W + x) * 4) as usize;
    [frame[i], frame[i + 1], frame[i + 2]]
}

const GREY: [u8; 3] = [0x1a; 3];
const ACCENT: [u8; 3] = [0x6e, 0xa8, 0xff];
const RED: [u8; 3] = [0xe0, 0x64, 0x5c];

/// The window's background, the two fills, the buffer, and the
/// native texture, as read back.
fn swatches(frame: &[u8]) -> [[u8; 3]; 5] {
    [
        swatch(frame, 3, 0),
        swatch(frame, 1, 0),
        swatch(frame, 2, 0),
        swatch(frame, 0, 1),
        swatch(frame, 1, 1),
    ]
}

#[test]
fn fills_and_buffers_are_re_encoded_and_a_native_texture_is_not() {
    let Some((device, queue)) = greycard_viewport::testing::device("interface_colors") else {
        return;
    };
    let instance = greycard_gpu::instance();
    let adapter = Rc::new_cyclic(|weak: &Weak<Adapter>| Adapter {
        window: slint::Window::new(weak.clone() as Weak<dyn WindowAdapter>),
        renderer: FemtoVGWGPURenderer::new(instance, device.clone(), queue.clone())
            .expect("a femtovg renderer"),
        size: Cell::new(PhysicalSize::new(W, H)),
    });
    slint::platform::set_platform(Box::new(Headless(adapter.clone()))).expect("our platform");
    let ui = Swatches::new().expect("the swatches");
    let mut grey = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(64, 64);
    for p in grey.make_mut_slice() {
        *p = slint::Rgb8Pixel {
            r: GREY[0],
            g: GREY[1],
            b: GREY[2],
        };
    }
    ui.set_buffer(slint::Image::from_rgb8(grey));
    let native = {
        use gpu::util::DeviceExt;
        let texels: Vec<u8> = (0..64 * 64)
            .flat_map(|_| [GREY[0], GREY[1], GREY[2], 255])
            .collect();
        device.create_texture_with_data(
            &queue,
            &gpu::TextureDescriptor {
                label: Some("native"),
                size: gpu::Extent3d {
                    width: 64,
                    height: 64,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: gpu::TextureFormat::Rgba8Unorm,
                // Slint imports only a texture it could draw into.
                usage: gpu::TextureUsages::TEXTURE_BINDING
                    | gpu::TextureUsages::RENDER_ATTACHMENT
                    | gpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            gpu::util::TextureDataOrder::LayerMajor,
            &texels,
        )
    };
    ui.set_native(slint::Image::try_from(native).expect("the texture imports"));
    ui.show().expect("showing the swatches");

    // With none set, everything as it went in.
    let plain = [GREY, ACCENT, RED, GREY, GREY];
    assert_eq!(swatches(&render(&adapter, &device, &queue)), plain);

    // Adobe RGB's, the one whose curve is not sRGB's.
    let to = Rc::new(
        SrgbTo::new(&MonitorProfile::AdobeRgb)
            .expect("Adobe RGB's transform")
            .expect("not sRGB"),
    );
    let reencoded = |c: [u8; 3]| {
        let mut px = [[c[0], c[1], c[2], 255]];
        to.apply(&mut px);
        [px[0][0], px[0][1], px[0][2]]
    };
    let want = [
        reencoded(GREY),
        reencoded(ACCENT),
        reencoded(RED),
        reencoded(GREY),
        GREY,
    ];
    assert_ne!(want[0], GREY, "Adobe RGB moves the grey");
    let c = to.clone();
    i_slint_renderer_femtovg::set_interface_colors(Some(Rc::new(move |px: &mut [[u8; 4]]| {
        c.apply(px)
    })));
    assert_eq!(
        swatches(&render(&adapter, &device, &queue)),
        want,
        "the background, the fills, and the buffer re-encoded; the native texture not"
    );

    // Taken off again, the caches made under it are dropped.
    i_slint_renderer_femtovg::set_interface_colors(None);
    assert_eq!(swatches(&render(&adapter, &device, &queue)), plain);
}
