//! The negative conversion on the GPU: the per-pixel math of
//! `greycard_core::develop::negative`, one kernel, in the reference's
//! order.
//!
//! The auto black and white points are not measured here: they are a
//! histogram over the picture, which the CPU measures before the run
//! ([`greycard_core::develop::negative::resolve`]), and the uniform
//! carries the points in effect. So the options a run takes are
//! resolved ones: their black and white are the points in effect,
//! and their auto toggle says whether those points are the auto
//! ones. A run that hands the kernel unresolved auto options gets
//! the stored points, not the measured ones, and the picture is
//! wrong; [`Context::negative_image`] resolves them itself, and the
//! engine's device run resolves them from the picture before the
//! dispatch.
//!
//! The kernel also counts what the reference counts: pixels with any
//! channel at or below the pedestal floor, and how many channels
//! those are, in two atomics read back after the run, so the stats
//! are the GPU run's own.

use std::sync::OnceLock;

use greycard_core::develop::negative::{
    self as reference, FilmType, NegativeOptions, NegativeStats,
};
use greycard_core::develop::stock::{GRID_POINTS, StockCurve};
use greycard_core::image::WorkingImage;

use crate::plumbing::{
    PICTURE, PICTURE_OUT, STORAGE_BUFFER, groups, layout_at, picture_texture, picture_view,
    pipeline, storage_texture, uniform,
};
use crate::{Context, Error, Image, Result};

/// The shader's uniform, laid out as WGSL lays it out.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    size: [u32; 2],
    floor: f32,
    exposure: f32,
    film_type: u32,
    _pad: u32,
    // The vec4s align to 16 bytes, so the scalars' 24 bytes take a
    // second pad to 32: a Rust `[f32; 4]` aligns to 4, not 16, and
    // without it the uniform's fields would sit 8 bytes early.
    _pad2: [u32; 2],
    base_density: [f32; 4],
    balance: [f32; 4],
    black: [f32; 4],
    white: [f32; 4],
    /// Whether a stock curve rides along: 0 is the neutral
    /// conversion, 1 applies the curve after the mapping.
    has_curve: u32,
    _pad3: [u32; 3],
    // The stock curve's grid, 17 points a channel at inputs 0,
    // 1/16, ..., 1, packed five vec4s a channel (the last vec4's
    // tail is padding): the shader indexes it as
    // `curve[c * 5 + i / 4][i % 4]`.
    curve: [[f32; 4]; 15],
}

const _: () = assert!(std::mem::size_of::<Params>() == 352);

/// The film types, as the shader reads them.
const COLOR: u32 = 0;
const BLACK_WHITE: u32 = 1;

/// The apply's workgroup, the shader's.
const GROUP: u32 = 16;

/// The op's pipelines, built once per device.
pub(crate) struct Pipelines {
    layout: wgpu::BindGroupLayout,
    apply_half: wgpu::ComputePipeline,
    apply_full: wgpu::ComputePipeline,
    /// Stand-ins for the output a run does not write.
    spare_half: wgpu::Texture,
    spare_full: wgpu::Texture,
}

impl Pipelines {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("negative"),
            source: wgpu::ShaderSource::Wgsl(with_halves!("negative.wgsl").into()),
        });
        use wgpu::StorageTextureAccess::WriteOnly;
        use wgpu::TextureFormat::Rgba16Float;
        // The bindings as the shader numbers them.
        let layout = layout_at(
            device,
            "negative apply",
            &[
                (0, uniform(false)),
                (1, PICTURE),
                (2, STORAGE_BUFFER),
                (3, storage_texture(Rgba16Float, WriteOnly)),
                (4, PICTURE_OUT),
            ],
        );
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("negative apply"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let spare = |label: &str, format: wgpu::TextureFormat| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::STORAGE_BINDING,
                view_formats: &[],
            })
        };
        Self {
            apply_half: pipeline(device, &module, &pipeline_layout, "apply_half"),
            apply_full: pipeline(device, &module, &pipeline_layout, "apply_full"),
            spare_half: spare("negative spare half", Rgba16Float),
            spare_full: picture_texture(
                device,
                "negative spare full",
                (1, 1),
                wgpu::TextureUsages::STORAGE_BINDING,
            ),
            layout,
        }
    }
}

/// Where the result goes: the viewport's half-float texture, or full
/// floats for the sharpen or a read back.
enum Output<'a> {
    Half(&'a wgpu::Texture),
    Full(&'a wgpu::Texture),
}

impl Context {
    /// [`greycard_core::develop::negative::negative`] on a picture
    /// already on the GPU, with resolved options (see the module
    /// doc): the result a new [`Image`] for the next stage to read,
    /// in full floats, with its own threshold to find, and the stats
    /// the reference gives. Waits for the GPU, for the stats.
    pub fn negative(
        &self,
        image: &Image,
        options: &NegativeOptions,
    ) -> Result<(Image, NegativeStats)> {
        let (w, h) = (image.width, image.height);
        self.scoped("the negative conversion", || {
            let texture = picture_texture(
                &self.device,
                "after the negative conversion, full floats",
                (w, h),
                wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
            );
            let stats = self.negative_into(image, options, Output::Full(&texture))?;
            Ok((
                Image {
                    texture,
                    width: w,
                    height: h,
                    threshold: OnceLock::new(),
                },
                stats,
            ))
        })
    }

    /// The same, the result into `out`, a texture from
    /// [`Context::viewport_texture`] of the picture's size, its alpha
    /// zero: for the viewport when the sharpen is off.
    pub fn negative_to_viewport(
        &self,
        image: &Image,
        options: &NegativeOptions,
        out: &wgpu::Texture,
    ) -> Result<NegativeStats> {
        if out.width() != image.width || out.height() != image.height {
            return Err(Error::Unsupported(format!(
                "a {}x{} output for a {}x{} picture",
                out.width(),
                out.height(),
                image.width,
                image.height
            )));
        }
        self.scoped("the negative conversion", || {
            self.negative_into(image, options, Output::Half(out))
        })
    }

    /// The reference's own signature: the negative conversion on a
    /// working image in place, the auto points resolved from it.
    /// Uploads, runs and reads back, so it is for the CLI and the
    /// tests, not a slider. A Slide leaves the picture alone, as the
    /// reference does.
    pub fn negative_image(
        &self,
        image: &mut WorkingImage,
        options: &NegativeOptions,
    ) -> Result<NegativeStats> {
        if options.film_type == FilmType::Slide {
            return Ok(reference::negative(image, options));
        }
        let resolved = reference::resolve(image, options);
        let uploaded = self.upload(image)?;
        let (out, stats) = self.negative(&uploaded, &resolved)?;
        *image = self.download(&out)?;
        Ok(stats)
    }

    fn negative_params(&self, params: Params) -> wgpu::Buffer {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("negative params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue
            .write_buffer(&buffer, 0, bytemuck::bytes_of(&params));
        buffer
    }

    fn negative_into(
        &self,
        image: &Image,
        options: &NegativeOptions,
        out: Output<'_>,
    ) -> Result<NegativeStats> {
        let p = &self.negative;
        let (w, h) = (image.width, image.height);
        // A black and white run shares one base and one balance, as
        // the reference does: the mean needs no picture, so it is
        // shared here rather than asked of the caller. The points
        // stay the caller's: they are the resolved ones, measured
        // from the picture or taken from the roll before the run.
        let (base, balance) = match options.film_type {
            FilmType::BlackWhiteNegative => {
                let mean = |v: [f32; 3]| (v[0] + v[1] + v[2]) / 3.0;
                ([mean(options.base); 3], [mean(options.balance); 3])
            }
            _ => (options.base, options.balance),
        };
        // The uniform's numbers are the reference's own, computed
        // here in f32 as the reference computes them, so the two
        // cannot drift apart: the base's density, and the balance
        // and the exposure in density.
        let base_density = base.map(|b| -b.max(reference::FLOOR).log10());
        // The stock curve's grid, packed five vec4s a channel: the
        // shader reads the same grid the reference samples, so a
        // curve lands identically on both paths. None is the
        // neutral conversion, and the packed grid stays zero.
        let (has_curve, curve) = match options.stock_curve {
            Some(curve) => (1, pack_curve(&curve)),
            None => (0, [[0.0; 4]; 15]),
        };
        let params = Params {
            size: [w, h],
            floor: reference::FLOOR,
            exposure: options.exposure * reference::DENSITY_PER_STOP,
            film_type: match options.film_type {
                FilmType::ColorNegative => COLOR,
                FilmType::BlackWhiteNegative => BLACK_WHITE,
                FilmType::Slide => {
                    return Err(Error::Unsupported(
                        "a Slide has no conversion to run on the GPU".into(),
                    ));
                }
            },
            _pad: 0,
            _pad2: [0, 0],
            base_density: [base_density[0], base_density[1], base_density[2], 0.0],
            balance: [
                balance[0] * reference::DENSITY_PER_STOP,
                balance[1] * reference::DENSITY_PER_STOP,
                balance[2] * reference::DENSITY_PER_STOP,
                0.0,
            ],
            black: [options.black[0], options.black[1], options.black[2], 0.0],
            white: [options.white[0], options.white[1], options.white[2], 0.0],
            has_curve,
            _pad3: [0; 3],
            curve,
        };
        let params = self.negative_params(params);
        // The counts, zeroed before the dispatch: a fresh buffer is
        // zeroed by the device, and the write says so anyway.
        let counts = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("negative counts"),
            size: 8,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&counts, 0, &[0u8; 8]);
        let (out_half, out_full) = match out {
            Output::Half(t) => (t, &p.spare_full),
            Output::Full(t) => (&p.spare_half, t),
        };
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("negative apply"),
            layout: &p.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&picture_view(&image.texture)),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: counts.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&view(out_half)),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&picture_view(out_full)),
                },
            ],
        });
        let mut encoder = self.encoder("negative apply");
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(match out {
                Output::Half(_) => &p.apply_half,
                Output::Full(_) => &p.apply_full,
            });
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(groups(w, GROUP), groups(h, GROUP), 1);
        }
        self.queue.submit(Some(encoder.finish()));
        let counts = self.read_buffer(&counts, 0, 8)?;
        let counts: &[u32] = bytemuck::cast_slice(&counts);
        // The base and the points the run used: the resolved ones,
        // the base shared for black and white as the reference
        // shares it.
        Ok(NegativeStats {
            base,
            black: options.black,
            white: options.white,
            auto: options.auto_black_white,
            clipped: counts[0] as usize,
            floor_channels: counts[1] as usize,
        })
    }
}

/// The stock curve's grid as the shader packs it: five vec4s a
/// channel, 17 grid points and three padding slots a channel, so
/// the shader reads grid point `i` of channel `c` at
/// `curve[c * 5 + i / 4][i % 4]`.
fn pack_curve(curve: &StockCurve) -> [[f32; 4]; 15] {
    let mut packed = [[0.0; 4]; 15];
    for c in 0..3 {
        for i in 0..GRID_POINTS {
            packed[c * 5 + i / 4][i % 4] = curve.points[c][i];
        }
    }
    packed
}

#[cfg(test)]
mod tests {
    /// The shader parses and validates without a device, so a typo is
    /// found by the suite and not by a black viewport.
    #[test]
    fn the_shader_parses_and_validates() {
        let source = with_halves!("negative.wgsl");
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("negative.wgsl:\n{}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("negative.wgsl: {e:?}"));
    }

    /// The uniform's fields sit where the WGSL struct puts them.
    #[test]
    fn the_params_are_laid_out_as_the_shader_reads_them() {
        use super::Params;
        use std::mem::offset_of;
        assert_eq!(offset_of!(Params, size), 0);
        assert_eq!(offset_of!(Params, floor), 8);
        assert_eq!(offset_of!(Params, exposure), 12);
        assert_eq!(offset_of!(Params, film_type), 16);
        assert_eq!(offset_of!(Params, base_density), 32);
        assert_eq!(offset_of!(Params, balance), 48);
        assert_eq!(offset_of!(Params, black), 64);
        assert_eq!(offset_of!(Params, white), 80);
        assert_eq!(offset_of!(Params, has_curve), 96);
        assert_eq!(offset_of!(Params, curve), 112);
        assert_eq!(std::mem::size_of::<Params>(), 352);
        // And the shader's struct is the same size.
        let source = with_halves!("negative.wgsl");
        let module = naga::front::wgsl::parse_str(source).expect("the shader parses");
        let mut layouter = naga::proc::Layouter::default();
        layouter
            .update(module.to_ctx())
            .expect("the shader lays out");
        let (handle, _) = module
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some("Params"))
            .expect("the shader's Params");
        assert_eq!(
            layouter[handle].size as usize,
            std::mem::size_of::<Params>()
        );
    }
}
