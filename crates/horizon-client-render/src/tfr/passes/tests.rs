use super::*;

fn validate_wgsl(name: &str, src: &str) {
    let module = naga::front::wgsl::parse_str(src)
        .unwrap_or_else(|e| panic!("{name} WGSL parse error: {e}"));
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    validator
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name} WGSL validation error: {e:?}"));
}

#[test]
fn wgsl_sources_validate() {
    for (name, src) in [
        ("motion", MOTION_WGSL),
        ("prepare", PREPARE_WGSL),
        ("compose", COMPOSE_WGSL),
        ("blit", BLIT_WGSL),
        ("depth_copy", DEPTH_COPY_WGSL),
    ] {
        assert!(!src.trim().is_empty(), "{name} shader is empty");
        validate_wgsl(name, src);
    }
}

#[test]
fn param_layouts_match_expected_size() {
    assert_eq!(std::mem::size_of::<MotionParams>(), 4 * (16 + 16 + 4 + 4));
    assert_eq!(std::mem::size_of::<PrepareParams>(), 16);
    assert_eq!(std::mem::size_of::<ComposeParams>(), 32);
}

#[test]
fn backward_lookup_uses_negative_forward_motion() {
    let uv = history_uv_from_forward_motion([0.5, 0.5], [0.1, -0.05], 1.0);
    assert!((uv[0] - 0.4).abs() < 1.0e-6);
    assert!((uv[1] - 0.55).abs() < 1.0e-6);
}

#[test]
fn deterministic_fill_picks_first_valid_else_neutral() {
    assert_eq!(
        deterministic_fill_select([false, false, true, true]),
        Some(2)
    );
    assert_eq!(deterministic_fill_select([false, false]), None);
    assert_eq!(FILL_NEUTRAL_RGBA, [0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn format_support_matches_wgsl_contract() {
    assert!(formats_supported(
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureFormat::Rgba8Unorm
    ));
    assert!(!formats_supported(
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::TextureFormat::Rgba8Unorm
    ));
    assert!(!formats_supported(
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureFormat::R32Float
    ));
}

#[test]
#[should_panic(expected = "unsupported TFR formats")]
fn unsupported_formats_are_rejected() {
    assert_supported_formats(
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::TextureFormat::Rgba8Unorm,
    );
}

#[test]
fn size_and_motion_scale() {
    let s = TfrSize::new(1920, 1080);
    assert_eq!(s.motion_size(), TfrSize::new(960, 540));
    assert_eq!(TfrSize::new(3, 3).motion_size(), TfrSize::new(2, 2));
    assert!(!TfrSize::new(0, 10).is_valid());
}

#[test]
fn compose_search_matches_uniform_motion_field() {
    // Motion stores forward m = target - source. For uniform shift, m is constant.
    // Compose should recover source ~= dst - m*strength.
    let texel = [64.0, 64.0];
    let motion = [0.08_f32, -0.03_f32];
    let dst = [0.52_f32, 0.41_f32];
    let got = compose_search_source_cpu(dst, texel, 1.0, |_| (motion, true)).unwrap();
    let expected = compose_clamp_uv([dst[0] - motion[0], dst[1] - motion[1]], texel);
    assert!((got[0] - expected[0]).abs() < 1.0e-6);
    assert!((got[1] - expected[1]).abs() < 1.0e-6);

    // Near the boundary the source leaves the reference: a pan-revealed strip takes the
    // hole fill instead of a stretched border texel.
    let dst = [0.02_f32, 0.98_f32];
    let got = compose_search_source_cpu(dst, [32.0, 32.0], 1.0, |_| ([0.05, -0.05], true));
    assert_eq!(got, None);
}

#[test]
fn compose_search_rejects_a_source_that_does_not_land_on_the_destination() {
    // Motion -0.25 left of U=0.5 and +0.25 at or right of it: the search bounces between
    // 0.25 and 0.75, and neither projects back to 0.5 (0.25 lands on 0.0, 0.75 on 1.0).
    let got = compose_search_source_cpu([0.5, 0.5], [64.0, 64.0], 1.0, |uv| {
        (
            if uv[0] < 0.5 {
                [-0.25, 0.0]
            } else {
                [0.25, 0.0]
            },
            true,
        )
    });
    assert_eq!(got, None);
}

#[test]
fn compose_search_uses_dst_hint_and_rejects_invalid() {
    let texel = [64.0, 64.0];
    // Invalid at first (clamped) src, but valid motion at dst gives deterministic hint.
    let dst = [0.001_f32, 0.5_f32];
    let clamped_dst = compose_clamp_uv(dst, texel);
    assert!(clamped_dst[0] > dst[0]);
    let hint_motion = [-0.05_f32, 0.0_f32];
    let got = compose_search_source_cpu(dst, texel, 1.0, |uv| {
        if (uv[0] - dst[0]).abs() < 1.0e-6 && (uv[1] - dst[1]).abs() < 1.0e-6 {
            (hint_motion, true)
        } else if (uv[0] - clamped_dst[0]).abs() < 1.0e-6 && (uv[1] - clamped_dst[1]).abs() < 1.0e-6
        {
            ([0.0, 0.0], false)
        } else {
            // final source after hint must be valid and carry the same motion
            (hint_motion, true)
        }
    })
    .unwrap();
    let expected = compose_clamp_uv([dst[0] - hint_motion[0], dst[1] - hint_motion[1]], texel);
    assert!(
        (got[0] - expected[0]).abs() < 1.0e-6,
        "{got:?} {expected:?}"
    );
    assert!(
        (got[1] - expected[1]).abs() < 1.0e-6,
        "{got:?} {expected:?}"
    );

    // No valid motion anywhere -> no source.
    let none = compose_search_source_cpu([0.5, 0.5], texel, 1.0, |_| ([0.0, 0.0], false));
    assert!(none.is_none());
}

#[test]
fn gpu_resources_smoke_if_device_available() {
    let Some((device, _queue)) = test_device() else {
        return;
    };
    let Some(mut res) = TfrGpuResources::new(&device, 64, 32) else {
        return;
    };
    assert_eq!(res.scene_size, TfrSize::new(64, 32));
    assert_eq!(res.motion_size, TfrSize::new(32, 16));
    assert!(res.ensure(&device, 64, 32));
    assert!(res.resize(&device, 48, 24));
    assert_eq!(res.scene_size, TfrSize::new(48, 24));
    let pipelines = TfrPipelines::new(&device, SUPPORTED_COLOR_FORMAT, SUPPORTED_EDGE_FORMAT);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("tfr-smoke"),
    });
    res.record_blit(
        &device,
        &pipelines,
        &mut encoder,
        &res.history_color_view,
        &res.linear_sampler,
        &res.compose_out_view,
        res.scene_size.width,
        res.scene_size.height,
    );
    res.record_blit(
        &device,
        &pipelines,
        &mut encoder,
        &res.history_color_view,
        &res.linear_sampler,
        &res.compose_out_view,
        res.scene_size.width,
        res.scene_size.height,
    );
    assert_eq!(
        res.bind_group_creates(),
        1,
        "bind group should be cached for same inputs"
    );
    assert!(res.resize(&device, 32, 16));
    res.record_blit(
        &device,
        &pipelines,
        &mut encoder,
        &res.history_color_view,
        &res.linear_sampler,
        &res.compose_out_view,
        res.scene_size.width,
        res.scene_size.height,
    );
    assert_eq!(
        res.bind_group_creates(),
        1,
        "resize recreates resources/cache; next record creates once"
    );
}

#[test]
fn depth_contract_wgsl_declarations() {
    // prepare reads scene depth as a depth texture; motion reads a sampleable float copy.
    assert!(PREPARE_WGSL.contains("@group(0) @binding(1) var scene_depth: texture_depth_2d;"));
    assert!(MOTION_WGSL.contains("@group(0) @binding(0) var depth_tex: texture_2d<f32>;"));
    assert!(DEPTH_COPY_WGSL.contains("@group(0) @binding(0) var depth_src: texture_depth_2d;"));
    assert!(DEPTH_COPY_WGSL.contains("texture_storage_2d<r32float, write>"));
}

#[test]
fn depth_contract_bind_groups_validate_on_device() {
    let Some((device, _queue)) = test_device() else {
        return;
    };
    let pipelines = TfrPipelines::new(&device, SUPPORTED_COLOR_FORMAT, SUPPORTED_EDGE_FORMAT);
    let Some(res) = TfrGpuResources::new(&device, 64, 32) else {
        return;
    };
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tfr-test scene depth (Depth32Float)"),
        size: wgpu::Extent3d {
            width: 64,
            height: 32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
    let params = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("tfr-test params"),
        size: std::mem::size_of::<PrepareParams>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let motion_params = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("tfr-test motion params"),
        size: std::mem::size_of::<MotionParams>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    // Depth32Float view must satisfy prepare b1 (texture_depth_2d, Depth layout).
    // R32Float copy must satisfy motion b0 (texture_2d<f32>, non-filterable float).
    // The motion group is also dispatched: its uniform size is only checked there.
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let _prepare = pipelines.prepare_bind_group(
        &device,
        &res.history_color_view,
        &depth_view,
        &res.linear_sampler,
        &res.compose_out_view,
        &res.edge_view,
        &params,
    );
    let motion = pipelines.motion_bind_group(
        &device,
        &res.history_depth_view,
        &res.motion_view,
        &motion_params,
    );
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("tfr-test motion dispatch"),
    });
    pipelines.encode_motion(&mut encoder, &motion, 32, 16);
    let _commands = encoder.finish();
    let _copy = pipelines.depth_copy_bind_group(&device, &depth_view, &res.history_depth_view);
    assert!(
        pollster::block_on(scope.pop()).is_none(),
        "prepare/motion/depth-copy bind groups must validate with their depth contracts"
    );
}

#[test]
fn bind_group_cache_uses_handle_identity_not_addresses() {
    let Some((device, _queue)) = test_device() else {
        return;
    };
    let pipelines = TfrPipelines::new(&device, SUPPORTED_COLOR_FORMAT, SUPPORTED_EDGE_FORMAT);
    let Some(res) = TfrGpuResources::new(&device, 64, 32) else {
        return;
    };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("tfr-cache-identity"),
    });
    let view1 = res
        .history_color
        .create_view(&wgpu::TextureViewDescriptor::default());
    res.record_blit(
        &device,
        &pipelines,
        &mut encoder,
        &view1,
        &res.linear_sampler,
        &res.compose_out_view,
        64,
        32,
    );
    assert_eq!(res.bind_group_creates(), 1);
    drop(view1);
    // A new view over the same texture is a different handle, even if the allocator
    // reuses the memory address of the dropped view. Handle-identity keys must notice.
    let view2 = res
        .history_color
        .create_view(&wgpu::TextureViewDescriptor::default());
    res.record_blit(
        &device,
        &pipelines,
        &mut encoder,
        &view2,
        &res.linear_sampler,
        &res.compose_out_view,
        64,
        32,
    );
    assert_eq!(
        res.bind_group_creates(),
        2,
        "a replaced view must recreate the bind group"
    );
}
