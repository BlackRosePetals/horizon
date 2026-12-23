//! Vanilla's menu background blur (`GameRenderer.processBlurEffect`, the
//! `minecraft:blur` post chain): three rounds of a horizontal then a vertical
//! `post/box_blur` pass over the frame drawn so far, `menuBackgroundBlurriness`
//! framebuffer pixels wide, before the screen is drawn over it. Works in the
//! frame's own (gamma) values, as vanilla's main target does, and needs a
//! swapchain that can be copied from.
//!
//! On a software adapter (WARP, llvmpipe) and on integrated GPUs other than
//! Apple's the rounds run at half the frame's
//! width and height with half the radius: the same blur, a quarter of the
//! pixels. At full size they took 250 ms of a CPU per frame at 1440x900, and
//! every blurred menu ran at 3 FPS (#5185).

/// One [`MenuBlur::region`]: the quads of a [`crate::hud::HudBatch::blur_region`] run.
pub(crate) struct Region<'a> {
    pub target: &'a wgpu::TextureView,
    /// The frame's size in pixels.
    pub size: [u32; 2],
    /// The box around the run's quads in pixels, `[x0, y0, x1, y1]`.
    pub bounds: [f32; 4],
    pub strength: f32,
    pub vertices: &'a wgpu::Buffer,
    pub range: std::ops::Range<u32>,
    pub pixels_per_gui: f32,
}

/// `bounds` grown by `by` pixels and cut to a frame of `size`, as `[x, y, w, h]`: `None`
/// where nothing is left.
fn inflate([x0, y0, x1, y1]: [f32; 4], by: u32, size: [u32; 2]) -> Option<[u32; 4]> {
    let by = by as f32;
    let x = (x0 - by).floor().max(0.0) as u32;
    let y = (y0 - by).floor().max(0.0) as u32;
    let x1 = ((x1 + by).ceil().max(0.0) as u32).min(size[0]);
    let y1 = ((y1 + by).ceil().max(0.0) as u32).min(size[1]);
    (x < x1 && y < y1).then(|| [x, y, x1 - x, y1 - y])
}

fn uniform_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Menu blur pass"),
        size: std::mem::size_of::<Uniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// `blur.json`: the passes' directions, ping-ponging between the copied
/// frame and a swap texture; the last one writes the frame.
const PASSES: [[f32; 2]; 6] = [
    [1.0, 0.0],
    [0.0, 1.0],
    [1.0, 0.0],
    [0.0, 1.0],
    [1.0, 0.0],
    [0.0, 1.0],
];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    size_dir: [f32; 4],
    radius: [f32; 4],
}

pub struct MenuBlur {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    /// Draws a region's blurred pixels over the frame, inside its rounded rectangle.
    composite: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    /// One per pass, then the half-size copy's.
    uniforms: Vec<wgpu::Buffer>,
    /// The region passes' buffers, kept for the next frame, and how many this frame took.
    region_uniforms: Vec<wgpu::Buffer>,
    regions_taken: usize,
    /// The copied frame (`minecraft:main`) and `swap`; at half size, then the
    /// frame copied at full size.
    targets: Vec<(wgpu::Texture, wgpu::TextureView)>,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    /// Blur at half size (`new`'s `half`).
    half: bool,
    /// The frame size its targets had no room at (#13624): not tried again there until
    /// `release`.
    no_room: Option<[u32; 2]>,
}
impl MenuBlur {
    /// `format` is the swapchain's; the blur works in its non-sRGB view. `half`:
    /// the adapter is slow at it, so the blur runs at half size.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, half: bool) -> Self {
        let format = format.remove_srgb_suffix();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Menu blur"),
            source: wgpu::ShaderSource::Wgsl(include_str!("menu_blur.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Menu blur bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Menu blur"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Menu blur pass"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let composite = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Region blur"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_region"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<crate::hud::HudVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x2,
                        1 => Float32x2,
                        2 => Unorm8x4,
                        3 => Float32,
                        4 => Float32x2
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_region"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // The post chain's "bilinear": true inputs, clamped like render targets.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Menu blur"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniforms = (0..=PASSES.len()).map(|_| uniform_buffer(device)).collect();
        Self {
            layout,
            pipeline,
            composite,
            sampler,
            uniforms,
            region_uniforms: Vec::new(),
            regions_taken: 0,
            targets: Vec::new(),
            size: [0, 0],
            format,
            half,
            no_room: None,
        }
    }
    /// The size the blur's rounds run at for a frame of `size`.
    fn work_size(&self, size: [u32; 2]) -> [u32; 2] {
        if self.half {
            size.map(|s| s.div_ceil(2))
        } else {
            size
        }
    }
    /// Makes the targets for a frame of `size` where they are missing: `false` where there was
    /// no room for them (#13624), and the menu then draws over the frame unblurred. Nothing that
    /// failed is kept, the old ones go first, and that size is not tried again until `release`
    /// (the next screen that blurs). `source` needs it to be `true`.
    pub fn ready(&mut self, device: &wgpu::Device, size: [u32; 2]) -> bool {
        self.ensure(device, size);
        !self.targets.is_empty()
    }
    /// `ready` without its answer: the targets stay empty where there was no room.
    fn ensure(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        if self.size == size && !self.targets.is_empty() || self.no_room == Some(size) {
            return;
        }
        self.targets.clear();
        self.size = size;
        let work = self.work_size(size);
        let sizes = if self.half {
            vec![work, work, size]
        } else {
            vec![work, work]
        };
        let made = crate::gfx::frame_targets::made(
            device,
            crate::gfx::frame_targets::Kind::MenuBlur,
            || self.targets_at(device, sizes),
        );
        self.no_room = made.is_none().then_some(size);
        self.targets = made.unwrap_or_default();
    }
    fn targets_at(
        &self,
        device: &wgpu::Device,
        sizes: Vec<[u32; 2]>,
    ) -> Vec<(wgpu::Texture, wgpu::TextureView)> {
        sizes
            .into_iter()
            .map(|size| {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("Menu blur target"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                let view = texture.create_view(&Default::default());
                (texture, view)
            })
            .collect()
    }
    /// Give the targets' video memory back: no frame blurs until the next
    /// screen that does, which makes them again.
    pub fn release(&mut self) {
        self.targets.clear();
        self.no_room = None;
    }
    /// Blur `frame` (the swapchain texture) in place through `target`, its
    /// non-sRGB view, by `radius` pixels (`menuBackgroundBlurriness`).
    #[horizon_mod_api_macros::replaceable]
    pub fn apply(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::Texture,
        target: &wgpu::TextureView,
        size: [u32; 2],
        radius: f32,
        timing: Option<&mut crate::gfx::pack_timing::PassTiming>,
    ) {
        if !self.ready(device, size) {
            return;
        }
        let copy = self.source(device, size).0;
        encoder.copy_texture_to_texture(
            frame.as_image_copy(),
            copy.as_image_copy(),
            wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
        );
        self.blur(device, queue, encoder, target, size, radius, timing);
    }
    /// The blur's copy of a frame of `size`, for a picture drawn into it rather than copied
    /// (HDR output's composite, `Hdr::composite`), then `blur`.
    pub fn source(
        &mut self,
        device: &wgpu::Device,
        size: [u32; 2],
    ) -> (wgpu::Texture, wgpu::TextureView) {
        self.ready(device, size);
        self.targets[if self.half { 2 } else { 0 }].clone()
    }
    /// Blur what `source` holds into `target`, as `apply` blurs its copy of the frame.
    pub fn blur(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: [u32; 2],
        radius: f32,
        mut timing: Option<&mut crate::gfx::pack_timing::PassTiming>,
    ) {
        if !self.ready(device, size) {
            return;
        }
        let work = self.work_size(size);
        // Halved after rounding, so each strength keeps a kernel of its own at half size.
        let radius = radius.round_ties_even();
        let radius = if self.half { radius / 2.0 } else { radius };
        if self.half {
            // A radius of 0 samples each half-size pixel's 2x2 block at its shared
            // corner: their mean.
            let data = Uniform {
                size_dir: [size[0] as f32, size[1] as f32, 0.0, 0.0],
                radius: [0.0; 4],
            };
            let (source, output) = (&self.targets[2].1, &self.targets[0].1);
            queue.write_buffer(&self.uniforms[PASSES.len()], 0, bytemuck::bytes_of(&data));
            let uniform = &self.uniforms[PASSES.len()];
            self.pass(device, encoder, uniform, source, output, None, None);
        }
        for (i, dir) in PASSES.iter().enumerate() {
            let data = Uniform {
                size_dir: [work[0] as f32, work[1] as f32, dir[0], dir[1]],
                radius: [radius, 0.0, 0.0, 0.0],
            };
            let source = &self.targets[i % 2].1;
            // The last pass writes the frame; from half size it samples up as it blurs.
            let output = if i + 1 == PASSES.len() {
                target
            } else {
                &self.targets[(i + 1) % 2].1
            };
            queue.write_buffer(&self.uniforms[i], 0, bytemuck::bytes_of(&data));
            let uniform = &self.uniforms[i];
            let timing = timing.as_deref_mut();
            self.pass(device, encoder, uniform, source, output, None, timing);
        }
    }
    /// Lets this frame's regions write the buffers the last frame's used.
    pub(crate) fn begin_regions(&mut self) {
        self.regions_taken = 0;
    }
    /// A buffer holding `data` that no other pass of this frame uses: a queue write to a
    /// shared one would reach the passes of every region.
    fn region_uniform(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        data: Uniform,
    ) -> wgpu::Buffer {
        if self.regions_taken == self.region_uniforms.len() {
            self.region_uniforms.push(uniform_buffer(device));
        }
        let buffer = self.region_uniforms[self.regions_taken].clone();
        self.regions_taken += 1;
        queue.write_buffer(&buffer, 0, bytemuck::bytes_of(&data));
        buffer
    }
    /// Draws what `source` holds into `output` unchanged: a box blur of no width.
    pub(crate) fn copy_source(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        size: [u32; 2],
    ) {
        if !self.ready(device, size) {
            return;
        }
        let data = Uniform {
            size_dir: [size[0] as f32, size[1] as f32, 0.0, 0.0],
            radius: [0.0; 4],
        };
        let uniform = self.region_uniform(device, queue, data);
        let source = &self.targets[if self.half { 2 } else { 0 }].1;
        self.pass(device, encoder, &uniform, source, output, None, None);
    }
    /// Blur under the rounded rectangles of `region` what `source` holds, into `region.target`,
    /// which holds the same picture. Only the pixels the rectangles reach are worked on.
    pub(crate) fn region(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        region: &Region<'_>,
        mut timing: Option<&mut crate::gfx::pack_timing::PassTiming>,
    ) {
        let size = region.size;
        if !self.ready(device, size) {
            return;
        }
        let work = self.work_size(size);
        let radius = region.strength.round_ties_even();
        let radius = if self.half { radius / 2.0 } else { radius };
        // Three rounds reach three radii; the work outside that is never read.
        let reach = (3.0 * radius).ceil() as u32 + 2;
        let Some(scissor) = inflate(
            region.bounds,
            if self.half { 2 * reach } else { reach },
            size,
        ) else {
            return;
        };
        let scissor = if self.half {
            let [x, y, w, h] = scissor;
            let (x1, y1) = ((x + w).div_ceil(2), (y + h).div_ceil(2));
            [
                x / 2,
                y / 2,
                x1.min(work[0]) - x / 2,
                y1.min(work[1]) - y / 2,
            ]
        } else {
            scissor
        };
        if self.half {
            let data = Uniform {
                size_dir: [size[0] as f32, size[1] as f32, 0.0, 0.0],
                radius: [0.0; 4],
            };
            let uniform = self.region_uniform(device, queue, data);
            let (source, output) = (&self.targets[2].1, &self.targets[0].1);
            self.pass(
                device,
                encoder,
                &uniform,
                source,
                output,
                Some(scissor),
                None,
            );
        }
        for (i, dir) in PASSES.iter().enumerate() {
            let data = Uniform {
                size_dir: [work[0] as f32, work[1] as f32, dir[0], dir[1]],
                radius: [radius, 0.0, 0.0, 0.0],
            };
            let uniform = self.region_uniform(device, queue, data);
            let source = &self.targets[i % 2].1;
            let output = &self.targets[(i + 1) % 2].1;
            let timing = timing.as_deref_mut();
            self.pass(
                device,
                encoder,
                &uniform,
                source,
                output,
                Some(scissor),
                timing,
            );
        }
        let data = Uniform {
            size_dir: [size[0] as f32, size[1] as f32, region.pixels_per_gui, 0.0],
            radius: [0.0; 4],
        };
        let uniform = self.region_uniform(device, queue, data);
        let group = self.group(device, &self.targets[0].1, &uniform);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Region blur"),
            timestamp_writes: timing.and_then(|t| t.writes("Menu blur")),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: region.target,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.composite);
        pass.set_bind_group(0, &group, &[]);
        pass.set_vertex_buffer(0, region.vertices.slice(..));
        pass.draw(region.range.clone(), 0..1);
    }
    /// Copies the part of `frame` a region blur of `region` reads into the blur's source.
    pub(crate) fn copy_region(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::Texture,
        region: &Region<'_>,
    ) {
        if !self.ready(device, region.size) {
            return;
        }
        // As far as `region` reads: three radii, and half size's rounding.
        let reach = 6 * region.strength.ceil() as u32 + 8;
        let Some([x, y, width, height]) = inflate(region.bounds, reach, region.size) else {
            return;
        };
        let source = self.source(device, region.size).0;
        let origin = wgpu::Origin3d { x, y, z: 0 };
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                origin,
                ..frame.as_image_copy()
            },
            wgpu::TexelCopyTextureInfo {
                origin,
                ..source.as_image_copy()
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }
    fn group(
        &self,
        device: &wgpu::Device,
        source: &wgpu::TextureView,
        uniform: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Menu blur pass"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        })
    }
    /// One `box_blur` pass from `source` into `output`, cut to `scissor` (`[x, y, w, h]`).
    fn pass(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        uniform: &wgpu::Buffer,
        source: &wgpu::TextureView,
        output: &wgpu::TextureView,
        scissor: Option<[u32; 4]>,
        timing: Option<&mut crate::gfx::pack_timing::PassTiming>,
    ) {
        let group = self.group(device, source, uniform);
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: output,
            resolve_target: None,
            depth_slice: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Menu blur pass"),
            timestamp_writes: timing.and_then(|t| t.writes("Menu blur")),
            color_attachments: &attachments,
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        if let Some([x, y, w, h]) = scissor {
            pass.set_scissor_rect(x, y, w, h);
        }
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of hard stripes `stripe` pixels wide, blurred, read back.
    fn blurred(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        blur: &mut MenuBlur,
        size: [u32; 2],
        radius: f32,
        stripe: u32,
    ) -> Vec<u8> {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let stripes: Vec<u8> = (0..size[0] * size[1])
            .flat_map(|i| {
                if i % (2 * stripe) < stripe {
                    [255; 4]
                } else {
                    [0, 0, 0, 255]
                }
            })
            .collect();
        let frame = wgpu::util::DeviceExt::create_texture_with_data(
            device,
            queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &stripes,
        );
        let out = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(size[0] * size[1] * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        let view = frame.create_view(&Default::default());
        blur.apply(
            device,
            queue,
            &mut encoder,
            &frame,
            &view,
            size,
            radius,
            None,
        );
        encoder.copy_texture_to_buffer(
            frame.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &out,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size[0] * 4),
                    rows_per_image: None,
                },
            },
            extent,
        );
        queue.submit([encoder.finish()]);
        out.slice(..).map_async(wgpu::MapMode::Read, |_| ());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        out.slice(..).get_mapped_range().unwrap().to_vec()
    }

    /// Released between two screens, the blur makes its targets again and
    /// blurs the same.
    #[test]
    fn blurs_the_same_after_its_targets_were_released() {
        let _gpu = crate::gfx::test_gpu::lock();
        let Some((_, device, queue)) = crate::gfx::test_gpu::optional_device() else {
            return;
        };
        let mut blur = MenuBlur::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb, false);
        let size = [64, 8];
        let first = blurred(&device, &queue, &mut blur, size, 2.0, 2);
        // The stripes are blurred into greys.
        assert!(first.chunks(4).any(|p| p[0] != 0 && p[0] != 255));
        blur.release();
        assert_eq!(blurred(&device, &queue, &mut blur, size, 2.0, 2), first);
    }

    /// Without the room for its targets (#13624) the blur leaves the frame as drawn and keeps
    /// none of them. It doesn't try that size again while the screen stays (`ready`), and the
    /// next screen that blurs, with room, blurs as ever.
    #[test]
    #[ignore = "requires a Vulkan/Metal/DX12 adapter"]
    fn without_room_the_menu_is_not_blurred_and_the_next_screen_blurs() {
        let _gpu = crate::gfx::test_gpu::lock();
        let Some((_, device, queue)) = crate::gfx::test_gpu::optional_device() else {
            return;
        };
        let mut blur = MenuBlur::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb, false);
        let size = [64, 8];
        crate::gfx::frame_targets::NO_ROOM.set(1);
        let unblurred = blurred(&device, &queue, &mut blur, size, 2.0, 2);
        assert_eq!(crate::gfx::frame_targets::NO_ROOM.get(), 0);
        // The stripes as drawn, and nothing that failed is kept.
        assert!(unblurred.chunks(4).all(|p| p[0] == 0 || p[0] == 255));
        assert!(blur.targets.is_empty());
        assert!(!blur.ready(&device, size));
        assert!(blur.targets.is_empty());
        // The screen closed; the next one blurs.
        blur.release();
        let next = blurred(&device, &queue, &mut blur, size, 2.0, 2);
        assert!(next.chunks(4).any(|p| p[0] != 0 && p[0] != 255));
    }

    /// On a software adapter the blur runs at half size and still blurs the
    /// frame much as at full size: stripes two pixels wide turn to an even grey.
    #[test]
    fn the_half_size_blur_blurs_like_the_full_size_one() {
        let _gpu = crate::gfx::test_gpu::lock();
        let Some((_, device, queue)) = crate::gfx::test_gpu::optional_device() else {
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let size = [64, 8];
        let full = blurred(
            &device,
            &queue,
            &mut MenuBlur::new(&device, format, false),
            size,
            2.0,
            2,
        );
        let half = blurred(
            &device,
            &queue,
            &mut MenuBlur::new(&device, format, true),
            size,
            2.0,
            2,
        );
        // Away from the edges, both are within a few levels of the stripes' mean grey.
        for row in 0..size[1] as usize {
            for x in 8..56 {
                let at = (row * size[0] as usize + x) * 4;
                for (name, frame) in [("full", &full), ("half", &half)] {
                    let v = frame[at];
                    assert!((120..=136).contains(&v), "{name} size: {v} at ({x}, {row})");
                }
            }
        }
    }

    /// Halving the radius merges no two blur strengths.
    #[test]
    fn the_half_size_blur_tells_every_strength_apart() {
        let _gpu = crate::gfx::test_gpu::lock();
        let Some((_, device, queue)) = crate::gfx::test_gpu::optional_device() else {
            return;
        };
        let mut blur = MenuBlur::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb, true);
        // Every strength above zero, over one hard edge.
        let frames: Vec<_> = (1..=10)
            .map(|r| blurred(&device, &queue, &mut blur, [64, 8], r as f32, 32))
            .collect();
        for (i, a) in frames.iter().enumerate() {
            for b in &frames[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    /// A region blur changes the pixels inside its rounded rectangle and no others, at
    /// either size.
    #[test]
    fn a_region_blurs_only_inside_its_rounded_rectangle() {
        let _gpu = crate::gfx::test_gpu::lock();
        let Some((_, device, queue)) = crate::gfx::test_gpu::optional_device() else {
            return;
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let size = [128, 64];
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        // Stripes two pixels wide.
        let stripes: Vec<u8> = (0..size[0] * size[1])
            .flat_map(|i| if i % 4 < 2 { [255; 4] } else { [0, 0, 0, 255] })
            .collect();
        for half in [false, true] {
            let frame = wgpu::util::DeviceExt::create_texture_with_data(
                &device,
                &queue,
                &wgpu::TextureDescriptor {
                    label: None,
                    size: extent,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::COPY_SRC
                        | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &stripes,
            );
            let view = frame.create_view(&Default::default());
            // GUI units of two pixels: the rectangle is x 32..96, y 16..48.
            let mut hud = crate::hud::HudBatch::scratch(size);
            hud.blur_region([16.0, 8.0, 32.0, 16.0], 6.0, 4.0);
            let vertices = wgpu::util::DeviceExt::create_buffer_init(
                &device,
                &wgpu::util::BufferInitDescriptor {
                    label: None,
                    contents: bytemuck::cast_slice(&hud.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                },
            );
            let out = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: u64::from(size[0] * size[1] * 4),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut blur = MenuBlur::new(&device, format, half);
            let region = Region {
                target: &view,
                size,
                bounds: [32.0, 16.0, 96.0, 48.0],
                strength: 4.0,
                vertices: &vertices,
                range: 0..6,
                pixels_per_gui: 2.0,
            };
            let mut encoder = device.create_command_encoder(&Default::default());
            blur.copy_region(&device, &mut encoder, &frame, &region);
            blur.region(&device, &queue, &mut encoder, &region, None);
            encoder.copy_texture_to_buffer(
                frame.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &out,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(size[0] * 4),
                        rows_per_image: None,
                    },
                },
                extent,
            );
            queue.submit([encoder.finish()]);
            out.slice(..).map_async(wgpu::MapMode::Read, |_| ());
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            let pixels = out.slice(..).get_mapped_range().unwrap().to_vec();
            let at = |x: u32, y: u32| ((y * size[0] + x) * 4) as usize;
            // Outside, and in the rounded-off corner, the stripes as they were.
            for [x, y] in [
                [0, 0],
                [31, 32],
                [96, 32],
                [64, 15],
                [64, 48],
                [32, 16],
                [95, 47],
            ] {
                let at = at(x, y);
                assert_eq!(pixels[at], stripes[at], "half {half}: ({x}, {y})");
            }
            // Inside, up to the straight edges, an even grey.
            for [x, y] in [[33, 32], [64, 17], [64, 32], [94, 32], [64, 46]] {
                let v = pixels[at(x, y)];
                assert!((100..=156).contains(&v), "half {half}: {v} at ({x}, {y})");
            }
        }
    }

    #[test]
    fn box_blur_shader_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("menu_blur.wgsl")).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }
}
