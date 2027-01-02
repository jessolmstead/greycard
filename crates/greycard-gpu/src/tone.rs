//! The tone sliders on the scene a film is about to print, on the GPU:
//! the picture's own six, as `greycard_render::finish::SceneTone` puts
//! them on. A move of one held at fit then sends up its numbers and the
//! regions' plane, the reduced picture being here already; a print of the
//! whole frame sends the frame up, as it does without them, but makes no
//! toned copy of it in memory. A mask's sliders are the CPU's, with the
//! rest of the masks' light.
//!
//! The arithmetic is the viewport's: `tone.wgsl` is a part of both
//! shaders. The CPU's is the reference, and the engine's tests, which
//! have both, hold this to it.

use std::sync::OnceLock;

use crate::plumbing::{
    PICTURE, PICTURE_OUT, SAMPLED, Uniforms, groups, layout, picture_texture, picture_view,
    pipeline, uniform,
};
use crate::{Context, Image, Result, build_once};

/// The shader as it is built: the tone sliders' shape and the regions'
/// read, which the viewport's has too, and the pass.
pub(crate) fn source() -> String {
    concat!(
        include_str!("tone.wgsl"),
        "\n",
        include_str!("tone_scene.wgsl")
    )
    .to_string()
}

/// The regions' plane of the scene (`finish::Guide`): a texel each of the
/// regions, the cells, and the regularizer of the line between them,
/// `width` by `height`, `scale` pixels of the whole picture to one.
#[derive(Debug, Clone, Copy)]
pub struct Regions<'a> {
    pub width: usize,
    pub height: usize,
    pub scale: usize,
    pub data: &'a [f32],
    pub cells: &'a [f32],
    pub hold: &'a [f32],
}

/// The sliders and where they sit in the frame, as `finish::SceneTone`
/// has them.
#[derive(Debug, Clone, Copy)]
pub struct SceneShape<'a> {
    pub contrast: f32,
    pub highlights: f32,
    pub midtones: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    /// The stops the film shows the scene at, and a merge's headroom
    /// among them.
    pub exposure: f32,
    pub headroom: f32,
    /// The display white the Whites aim at, in stops over mid grey.
    pub white: f32,
    /// The frame's median and top, in scene stops over mid grey.
    pub range: [f32; 2],
    /// None, or an empty one, places each pixel by its own luminance.
    pub regions: Option<Regions<'a>>,
    /// The regions' pixels to one of the picture's, each way.
    pub factor: [f32; 2],
}

/// The shader's uniform, laid out as WGSL lays it out.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    size: [u32; 2],
    y0: u32,
    has_guide: u32,
    range: [f32; 2],
    exposure: f32,
    headroom: f32,
    white: f32,
    factor_x: f32,
    factor_y: f32,
    cover: f32,
    contrast: f32,
    highlights: f32,
    midtones: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
    pad0: f32,
    pad1: f32,
}

/// The pass's pipeline, built on its first use.
pub(crate) struct Pipelines {
    layout: wgpu::BindGroupLayout,
    tone: wgpu::ComputePipeline,
}

pub(crate) type Built = OnceLock<std::result::Result<Pipelines, String>>;

impl Pipelines {
    fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene tone"),
            source: wgpu::ShaderSource::Wgsl(source().into()),
        });
        let layout = layout(
            device,
            "scene tone",
            &[uniform(true), PICTURE, SAMPLED, PICTURE_OUT],
        );
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene tone"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        Self {
            tone: pipeline(device, &module, &pl, "tone_scene"),
            layout,
        }
    }
}

/// The workgroup's edge, and the pixels a submission shapes at most, so a
/// slow card's driver never sees one pass over the whole picture.
const GROUP: u32 = 16;
const BAND_PIXELS: u32 = 8 << 20;

impl Context {
    /// `image`, a developed scene on the device, with `shape` on it, as
    /// another picture there. `image` is left as it was, for the next
    /// move.
    pub fn tone_scene(&self, image: &Image, shape: &SceneShape) -> Result<Image> {
        let pipes = build_once(
            &self.scene_tone,
            &self.device,
            "building the scene tone's pipeline",
            || Pipelines::new(&self.device),
        )?;
        let (w, h) = self.fits(image.width as usize, image.height as usize)?;
        self.scoped("the tone on the scene", || {
            let guide = self.regions(shape.regions.as_ref());
            let out = picture_texture(
                &self.device,
                "toned, full floats",
                (w, h),
                wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
            );
            let band = (BAND_PIXELS / w).max(1).next_multiple_of(GROUP);
            let uniforms = Uniforms::new(
                &self.device,
                "scene tone params",
                u64::from(h.div_ceil(band)),
            );
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scene tone"),
                layout: &pipes.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniforms.binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&picture_view(&image.texture)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(
                            &guide.create_view(&Default::default()),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&picture_view(&out)),
                    },
                ],
            });
            let params = Params {
                size: [w, h],
                y0: 0,
                has_guide: u32::from(has_regions(shape.regions.as_ref())),
                range: shape.range,
                exposure: shape.exposure,
                headroom: shape.headroom,
                white: shape.white,
                factor_x: shape.factor[0],
                factor_y: shape.factor[1],
                cover: shape.regions.map_or(1.0, |r| (r.width * r.scale) as f32),
                contrast: shape.contrast,
                highlights: shape.highlights,
                midtones: shape.midtones,
                shadows: shape.shadows,
                whites: shape.whites,
                blacks: shape.blacks,
                ..Default::default()
            };
            for y0 in (0..h).step_by(band as usize) {
                let slot = uniforms.push(&self.queue, &Params { y0, ..params });
                let mut encoder = self.encoder("scene tone");
                {
                    let mut pass = encoder.begin_compute_pass(&Default::default());
                    pass.set_pipeline(&pipes.tone);
                    pass.set_bind_group(0, &bind, &[slot]);
                    pass.dispatch_workgroups(groups(w, GROUP), groups(band.min(h - y0), GROUP), 1);
                }
                self.queue.submit(Some(encoder.finish()));
            }
            Ok(Image {
                texture: out,
                width: w,
                height: h,
                threshold: OnceLock::new(),
            })
        })
    }

    /// The regions' plane as the shader reads it, or a texel where there
    /// is none, since a binding is never empty.
    fn regions(&self, regions: Option<&Regions>) -> wgpu::Texture {
        let plane = regions.filter(|r| has_regions(Some(*r)));
        let (w, h) = plane.map_or((1, 1), |r| (r.width as u32, r.height as u32));
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene tone regions"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        if let Some(r) = plane {
            let texels: Vec<[f32; 4]> = (r.data.iter())
                .zip(r.cells)
                .zip(r.hold)
                .map(|((v, c), h)| [*v, *c, *h, 0.0])
                .collect();
            self.queue.write_texture(
                texture.as_image_copy(),
                bytemuck::cast_slice(&texels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 16),
                    rows_per_image: Some(h),
                },
                size,
            );
        }
        texture
    }
}

/// Whether there are regions to read, as many of each as the plane is
/// large.
fn has_regions(regions: Option<&Regions>) -> bool {
    regions.is_some_and(|r| {
        let n = r.width * r.height;
        n > 0 && r.data.len() == n && r.cells.len() == n && r.hold.len() == n
    })
}

#[cfg(test)]
mod tests {
    use super::{Params, source};
    use std::mem::offset_of;

    /// The shader parses and validates without a device.
    #[test]
    fn the_shader_parses_and_validates() {
        let source = source();
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("tone_scene.wgsl:\n{}", e.emit_to_string(&source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("tone_scene.wgsl: {e:?}"));
    }

    /// The uniform sits where the WGSL puts it.
    #[test]
    fn the_params_are_laid_out_as_the_shader_reads_them() {
        crate::wgsl_layout::assert_laid_out(
            &source(),
            "Params",
            std::mem::size_of::<Params>(),
            &[
                ("size", offset_of!(Params, size)),
                ("y0", offset_of!(Params, y0)),
                ("has_guide", offset_of!(Params, has_guide)),
                ("range", offset_of!(Params, range)),
                ("exposure", offset_of!(Params, exposure)),
                ("headroom", offset_of!(Params, headroom)),
                ("white", offset_of!(Params, white)),
                ("factor_x", offset_of!(Params, factor_x)),
                ("factor_y", offset_of!(Params, factor_y)),
                ("cover", offset_of!(Params, cover)),
                ("contrast", offset_of!(Params, contrast)),
                ("highlights", offset_of!(Params, highlights)),
                ("midtones", offset_of!(Params, midtones)),
                ("shadows", offset_of!(Params, shadows)),
                ("whites", offset_of!(Params, whites)),
                ("blacks", offset_of!(Params, blacks)),
            ],
        );
    }
}
