use super::*;
use crate::screen_effects::{Blend, ScreenVertex};

/// A GUI pack's shape of `position_tex_color` (GameUI's cursor): the vertex stage knows the
/// overlay by its corners and alpha, the fragment stage reads GL's window space.
const VSH: &str = "#version 330\n\
    layout(std140) uniform Projection { mat4 ProjMat; };\n\
    layout(std140) uniform DynamicTransforms { mat4 ModelViewMat; mat4 TextureMat; vec4 ColorModulator; vec3 ModelOffset; };\n\
    in vec3 Position;\nin vec2 UV0;\nin vec4 Color;\n\
    out vec2 texCoord0;\nflat out float overlay;\n\
    void main() {\n\
        overlay = abs(Position.z + 0.5) < 1e-4 && abs(abs(Position.x) - 1.0) < 1e-4\n\
            && abs(abs(Position.y) - 1.0) < 1e-4 && abs(Color.a - 0.1) < 0.02 ? 1.0 : 0.0;\n\
        gl_Position = ProjMat * ModelViewMat * vec4(Position, 1.0);\n\
        texCoord0 = UV0;\n\
    }\n";

const FSH: &str = "#version 330\n\
    layout(std140) uniform Globals { ivec3 CameraBlockPos; float GlintAlpha; vec3 CameraOffset; float GameTime; vec2 ScreenSize; int MenuBlurRadius; int UseRgss; };\n\
    uniform sampler2D Sampler0;\n\
    in vec2 texCoord0;\nflat in float overlay;\n\
    out vec4 fragColor;\n\
    void main() {\n\
        if (overlay < 0.5) discard;\n\
        bool bottom = gl_FragCoord.y < ScreenSize.y * 0.25;\n\
        bool down = dFdy(texCoord0.y) < 0.0;\n\
        fragColor = vec4(bottom ? 1.0 : 0.0, down ? 1.0 : 0.0, float(textureSize(Sampler0, 0).x) / 255.0, 1.0);\n\
    }\n";

fn program() -> CoreProgram {
    crate::core_shader::translate_core_mapped(
        VSH,
        FSH,
        &[],
        &|_| None,
        &GLUE,
        &|_| false,
        Some(&OUTPUT),
    )
    .expect("the pack's shaders translate")
}

/// `renderWater` at yaw 0 and pitch 0, brightness 1.
fn overlay() -> ScreenQuad {
    let uv = [[4.0, 4.0], [0.0, 4.0], [0.0, 0.0], [4.0, 0.0]];
    ScreenQuad {
        vertices: std::array::from_fn(|i| ScreenVertex {
            pos: [0.0, 0.0, 0.0, 1.0],
            uv: uv[i],
            rect: [0.0, 0.0, 1.0, 1.0],
            color: [1.0, 1.0, 1.0, 0.1],
        }),
        blend: Blend::Alpha,
        sampling: 0,
        water: true,
    }
}

#[test]
fn the_pack_reads_vanillas_corners_uvs_and_eight_bit_colour() {
    let v = vertices(&overlay());
    assert_eq!(v.map(|v| v.position), CORNERS);
    assert_eq!(v[0].uv, [4.0, 4.0]);
    assert_eq!(v[2].uv, [0.0, 0.0]);
    // ARGB.colorFromFloat(0.1, 1, 1, 1): floor(0.1 * 255) = 25.
    assert!(v.iter().all(|v| v.color == [255, 255, 255, 25]));
}

#[test]
fn gl_window_space_rewrites_the_packs_frag_coord_and_dfdy_only() {
    let program = program();
    let fragment = format!("{:?}", program.fragment);
    // The pack's helpers are in the module, and nothing names GL's builtins any more but the
    // glue's own reads.
    assert!(fragment.contains("hz_gl_dFdy"), "{fragment}");
    assert!(fragment.contains("hz_gl_frag_coord"), "{fragment}");
}

/// Drawn into a 64-pixel target: the pack's bottom quarter (GL's window space) is the target's
/// bottom quarter, its `dFdy` runs upwards as GL's, and `Sampler0` is the sprite as its own
/// texture.
#[test]
fn a_pack_overlay_draws_in_gls_window_space() {
    let _gpu = crate::gfx::test_gpu::lock();
    let Some((_, device, queue)) = crate::gfx::test_gpu::optional_device() else {
        return;
    };
    const SIZE: u32 = 64;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = |size: u32, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    };
    // An 8-texel atlas whose top-left quarter is the sprite.
    let atlas = texture(
        8,
        wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
    );
    let sprite = Rect {
        u0: 0.0,
        v0: 0.0,
        u1: 0.5,
        v1: 0.5,
        w: 4,
        h: 4,
    };
    let water = CoreWater::new(
        &device,
        &queue,
        format,
        &program(),
        &atlas,
        sprite,
        TextureFlags::default(),
    )
    .expect("the overlay pipeline");
    let mut globals = [0u8; 48];
    globals[32..40].copy_from_slice(bytemuck::cast_slice(&[SIZE as f32, SIZE as f32]));
    let projection = Mat4::from_cols_array(&crate::camera::hand_projection(
        70.0,
        SIZE as f32,
        SIZE as f32,
        1024.0,
    ));
    water.write(
        &queue,
        &overlay(),
        globals,
        projection,
        ([0.0; 4], [0.0; 6]),
    );
    let indices = wgpu::util::DeviceExt::create_buffer_init(
        &device,
        &wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&[0u32, 1, 2, 0, 2, 3]),
            usage: wgpu::BufferUsages::INDEX,
        },
    );
    let color = texture(
        SIZE,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(SIZE * SIZE * 4),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let view = color.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        water.draw(&mut pass);
    }
    encoder.copy_texture_to_buffer(
        color.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &read,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * 4),
                rows_per_image: Some(SIZE),
            },
        },
        color.size(),
    );
    queue.submit([encoder.finish()]);
    read.slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let pixels = read.slice(..).get_mapped_range().unwrap().to_vec();
    let at = |x: u32, y: u32| {
        let i = ((y * SIZE + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // Row 0 is the target's top. Opaque output over a clear target: the colour as written.
    assert_eq!(at(32, 4), [0, 255, 4, 255], "top");
    assert_eq!(at(32, 60), [255, 255, 4, 255], "bottom");
}
