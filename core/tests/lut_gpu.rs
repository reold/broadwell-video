//! Headless GPU test for the look-up table.
//!
//! Three claims, each rendered through the real `Pipelines` path:
//!
//! 1. With a look selected, the preview shows what the CPU `lut::sample` says
//!    the table holds. That catches a table bound upside down, an off-by-half
//!    texel, a strength that is ignored, and a look that is never uploaded.
//! 2. The export reconstructs to the same colour as the preview. Preview and
//!    export drift is the one bug class this pipeline exists to avoid, and it is
//!    the reason the LUT is sampled from one shared WGSL function.
//! 3. No look leaves the picture alone, and a half strength lands between the
//!    picture and the table.
//!
//! If no Vulkan adapter is available these tests **fail**, unless
//! `HWA_ALLOW_NO_GPU=1` is set. A skipped GPU test and a passing one look
//! identical otherwise.

use hwa_core::looks::Look;
use hwa_core::lut;
use hwa_core::state::{GradeParams, Transform};
use hwa_core::{gpu, state};
use std::sync::mpsc;

const VW: u32 = 64;
const VH: u32 = 36;

/// Passed through the grade untouched by a LUT look's parameters, so the only
/// thing between the source and the expected value is the table itself.
const COLOURS: [[f32; 3]; 3] = [[0.20, 0.20, 0.20], [0.55, 0.42, 0.30], [0.80, 0.74, 0.24]];

struct Fixture {
    host: grafting::HostWgpuContext,
    pipelines: gpu::Pipelines,
}

fn fixture() -> Option<Fixture> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    desc.backends = wgpu::Backends::VULKAN;
    let instance = wgpu::Instance::new(desc);

    let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    })) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("request_adapter failed: {e:?}");
            return None;
        }
    };

    let device_desc = wgpu::DeviceDescriptor {
        label: Some("lut-test"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        memory_hints: wgpu::MemoryHints::default(),
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        trace: wgpu::Trace::Off,
    };
    let host = match grafting::vulkan_dmabuf::create_dmabuf_host_context(&adapter, &device_desc) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("create_dmabuf_host_context failed: {e:?}");
            return None;
        }
    };

    let pipelines = gpu::build_pipelines(&host, wgpu::TextureFormat::Rgba8Unorm, VW, VH);
    Some(Fixture { host, pipelines })
}

macro_rules! fixture_or_skip {
    () => {
        match fixture() {
            Some(fx) => fx,
            None => {
                assert!(
                    std::env::var_os("HWA_ALLOW_NO_GPU").is_some(),
                    "no Vulkan adapter available, so this test would pass \
                     without exercising anything. Run with HWA_ALLOW_NO_GPU=1 \
                     to acknowledge a GPU-less environment."
                );
                eprintln!("no Vulkan adapter; skipping LUT test (HWA_ALLOW_NO_GPU set)");
                return;
            }
        }
    };
}

/// RGB to the limited-range YUV an H.264 decoder hands this pipeline.
fn encode(rgb: [f32; 3]) -> (u8, u8, u8) {
    let (r, g, b) = (rgb[0], rgb[1], rgb[2]);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let u = (b - y) / 1.8556;
    let v = (r - y) / 1.5748;
    let q = |x: f32| (x + 0.5).clamp(0.0, 255.0) as u8;
    (q(16.0 + 219.0 * y), q(128.0 + 224.0 * u), q(128.0 + 224.0 * v))
}

/// The exact inverse the shaders run, so the comparison is against the colour
/// the GPU is given and not against a rounded copy of it.
fn decode(y: u8, cb: u8, cr: u8) -> [f32; 3] {
    let y = (y as f32 / 255.0 - 16.0 / 255.0) * (255.0 / 219.0);
    let u = (cb as f32 / 255.0 - 128.0 / 255.0) * (255.0 / 224.0);
    let v = (cr as f32 / 255.0 - 128.0 / 255.0) * (255.0 / 224.0);
    [
        (y + 1.5748 * v).clamp(0.0, 1.0),
        (y - 0.1873 * u - 0.4681 * v).clamp(0.0, 1.0),
        (y + 1.8556 * u).clamp(0.0, 1.0),
    ]
}

/// The source planes for one flat colour: Y at full size, UV at half.
fn source_planes(
    fx: &Fixture,
    yuv: (u8, u8, u8),
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Texture, wgpu::TextureView) {
    let device = &fx.host.device;
    let queue = &fx.host.queue;

    let y_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("lut-src-y"),
        size: wgpu::Extent3d {
            width: VW,
            height: VH,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &y_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &vec![yuv.0; (VW * VH) as usize],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(VW),
            rows_per_image: Some(VH),
        },
        wgpu::Extent3d {
            width: VW,
            height: VH,
            depth_or_array_layers: 1,
        },
    );

    let uv_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("lut-src-uv"),
        size: wgpu::Extent3d {
            width: VW / 2,
            height: VH / 2,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rg8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut uv = Vec::with_capacity((VW / 2 * VH / 2 * 2) as usize);
    for _ in 0..(VW / 2 * VH / 2) {
        uv.push(yuv.1);
        uv.push(yuv.2);
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &uv_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &uv,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(VW / 2 * 2),
            rows_per_image: Some(VH / 2),
        },
        wgpu::Extent3d {
            width: VW / 2,
            height: VH / 2,
            depth_or_array_layers: 1,
        },
    );

    let y_view = y_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let uv_view = uv_tex.create_view(&wgpu::TextureViewDescriptor::default());
    (y_tex, y_view, uv_tex, uv_view)
}

/// Four bytes per texel, rows packed tight on return.
fn read_back(
    fx: &Fixture,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let device = &fx.host.device;
    let row_bytes = width * 4;
    let bytes_per_row = row_bytes.div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("lut-readback"),
        size: (bytes_per_row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("lut-readback-encoder"),
    });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    fx.host.queue.submit([enc.finish()]);

    let slice = buffer.slice(..);
    let (tx, rx) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .ok();
    rx.recv().expect("map callback dropped").expect("map failed");

    let mut out = vec![0u8; (row_bytes * height) as usize];
    {
        let data = slice.get_mapped_range().expect("mapped range");
        for row in 0..height as usize {
            let start = row * bytes_per_row as usize;
            out[row * row_bytes as usize..(row + 1) * row_bytes as usize]
                .copy_from_slice(&data[start..start + row_bytes as usize]);
        }
    }
    buffer.unmap();
    out
}

/// Run the clip's grade exactly as the render loop does, and read the top-left
/// pixel of the preview output.
fn preview_pixel(fx: &mut Fixture, yuv: (u8, u8, u8), params: &GradeParams) -> [u8; 3] {
    let device = fx.host.device.clone();
    let queue = fx.host.queue.clone();
    let (_y_tex, y_view, _uv_tex, uv_view) = source_planes(fx, yuv);

    fx.pipelines.ensure_lut(&device, &queue, params.lut);
    fx.pipelines.set_grade_params(
        &queue,
        gpu::grade_uniform_values(params, &Transform::default()),
    );

    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("lut-preview-bg"),
        layout: &fx.pipelines.grade_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&y_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&uv_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&fx.pipelines.out_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: fx.pipelines.grade_uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&fx.pipelines.lut_view),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(&fx.pipelines.lut_sampler),
            },
        ],
    });

    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("lut-preview"),
    });
    {
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("lut-preview-pass"),
            timestamp_writes: None,
        });
        cp.set_pipeline(&fx.pipelines.grade_pipeline);
        cp.set_bind_group(0, &bg, &[]);
        cp.dispatch_workgroups(VW.div_ceil(8), VH.div_ceil(8), 1);
    }
    queue.submit([enc.finish()]);

    let pixels = read_back(fx, &fx.pipelines.out_texture, VW, VH);
    [pixels[0], pixels[1], pixels[2]]
}

/// Run the export's two packed passes and rebuild the colour from what was
/// written, the way a decoder reading the file would.
fn export_pixel(fx: &mut Fixture, yuv: (u8, u8, u8), params: &GradeParams) -> [f32; 3] {
    let device = fx.host.device.clone();
    let queue = fx.host.queue.clone();
    let (_y_tex, y_view, _uv_tex, uv_view) = source_planes(fx, yuv);

    fx.pipelines.ensure_lut(&device, &queue, params.lut);
    fx.pipelines.set_grade_params(
        &queue,
        gpu::grade_uniform_values(params, &Transform::default()),
    );

    let bg_y = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("lut-export-y-bg"),
        layout: &fx.pipelines.grade_y_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&y_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&uv_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&fx.pipelines.out_y_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: fx.pipelines.grade_uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&fx.pipelines.lut_view),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(&fx.pipelines.lut_sampler),
            },
        ],
    });
    let bg_uv = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("lut-export-uv-bg"),
        layout: &fx.pipelines.grade_uv_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&y_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&uv_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&fx.pipelines.out_uv_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: fx.pipelines.grade_uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&fx.pipelines.lut_view),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(&fx.pipelines.lut_sampler),
            },
        ],
    });

    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("lut-export"),
    });
    {
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("lut-export-y-pass"),
            timestamp_writes: None,
        });
        cp.set_pipeline(&fx.pipelines.grade_y_pipeline);
        cp.set_bind_group(0, &bg_y, &[]);
        cp.dispatch_workgroups(VW.div_ceil(8), VH.div_ceil(8), 1);
    }
    {
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("lut-export-uv-pass"),
            timestamp_writes: None,
        });
        cp.set_pipeline(&fx.pipelines.grade_uv_pipeline);
        cp.set_bind_group(0, &bg_uv, &[]);
        cp.dispatch_workgroups(
            (VW / 2).div_ceil(8),
            (VH / 2).div_ceil(8),
            1,
        );
    }
    queue.submit([enc.finish()]);

    let y_bytes = read_back(fx, &fx.pipelines.out_y_texture, VW / 4, VH);
    let uv_bytes = read_back(fx, &fx.pipelines.out_uv_texture, VW / 4, VH / 2);
    // Texel (0, 0) holds four luma samples; the colour is flat, so the first is
    // the one for this pixel. The UV texel packs cb0, cr0, cb1, cr1.
    let y = y_bytes[0];
    let cb = uv_bytes[0];
    let cr = uv_bytes[1];
    decode(y, cb, cr)
}

fn max_diff(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3)
        .map(|k| (a[k] as i32 - b[k] as i32).abs())
        .max()
        .unwrap_or(0)
}

/// With a look on the clip, the preview must show the table's own value.
#[test]
fn the_preview_shows_the_table() {
    let mut fx = fixture_or_skip!();

    for look in Look::LUTS {
        let params = look.params();
        assert_ne!(params.lut, 0, "{} has no table", look.name());
        let (size, table) = lut::table(params.lut);
        assert_eq!(size, lut::SIZE as u32, "{} was not resampled", look.name());

        for rgb in COLOURS {
            let yuv = encode(rgb);
            let shown = decode(yuv.0, yuv.1, yuv.2);
            let want = lut::sample(&table, shown);
            let want = [want[0], want[1], want[2]];
            let got = preview_pixel(&mut fx, yuv, &params);
            assert!(
                max_diff(got, want) <= 2,
                "{} at {rgb:?}: GPU {got:?} vs table {want:?}",
                look.name()
            );
        }
    }
}

/// The export must write the same look the preview showed. This is the bug
/// class the three shaders share one `looked()` function to prevent.
#[test]
fn the_export_matches_the_preview() {
    let mut fx = fixture_or_skip!();

    for look in Look::LUTS {
        let params = look.params();
        for rgb in COLOURS {
            let yuv = encode(rgb);
            let shown = preview_pixel(&mut fx, yuv, &params);
            let written = export_pixel(&mut fx, yuv, &params);
            let written = [
                (written[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                (written[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                (written[2] * 255.0).round().clamp(0.0, 255.0) as u8,
            ];
            assert!(
                max_diff(shown, written) <= 3,
                "{} at {rgb:?}: preview {shown:?} vs export {written:?}",
                look.name()
            );
        }
    }
}

/// No look is a no-op, and half strength lands between the picture and the
/// table. Together these catch a look that is bound but never sampled.
#[test]
fn strength_controls_how_much_of_the_table_is_used() {
    let mut fx = fixture_or_skip!();
    let look = Look::LUTS[0];
    let full = look.params();
    // Identity sliders: `GradeParams::default()` is the "Original" preset,
    // which already saturates, so it is not the untouched picture.
    let none = GradeParams {
        exposure: 0.0,
        contrast: 1.0,
        saturation: 1.0,
        gamma: 1.0,
        lut: 0,
        lut_strength: 1.0,
    };
    let mut half = full;
    half.lut_strength = 0.5;

    for rgb in COLOURS {
        let yuv = encode(rgb);
        let plain = preview_pixel(&mut fx, yuv, &none);
        let all = preview_pixel(&mut fx, yuv, &full);
        let some = preview_pixel(&mut fx, yuv, &half);

        let shown = decode(yuv.0, yuv.1, yuv.2);
        let shown = [
            (shown[0] * 255.0).round() as u8,
            (shown[1] * 255.0).round() as u8,
            (shown[2] * 255.0).round() as u8,
        ];
        assert!(
            max_diff(plain, shown) <= 2,
            "no look changed {rgb:?}: {plain:?} vs {shown:?}"
        );
        assert!(
            max_diff(all, plain) > 2,
            "{} did nothing to {rgb:?}",
            look.name()
        );
        for k in 0..3 {
            let (lo, hi) = (
                plain[k].min(all[k]) as i32 - 2,
                plain[k].max(all[k]) as i32 + 2,
            );
            assert!(
                (some[k] as i32) >= lo && (some[k] as i32) <= hi,
                "half strength at {rgb:?} channel {k} left the range: \
                 plain {plain:?}, half {some:?}, full {all:?}"
            );
        }
    }
}

/// The state side of the same contract: a look chosen from the menu is one
/// undo step, and it round-trips through JSON with its table attached.
#[test]
fn a_lut_look_survives_json_and_one_undo_step() {
    let mut s = state::EditorState::new();
    s.clips = vec![state::Clip::new(0, 1000)];
    s.refresh_duration();

    let look = Look::LUTS[2];
    s.clips[0]
        .effects
        .push(state::Effect::Grade(GradeParams::default()));
    let before = s.clips[0].effects[0];
    s.push_edit(state::Edit::SetEffect {
        clip: 0,
        at: 0,
        before,
        after: state::Effect::Grade(look.params()),
    });

    let json = serde_json::to_string(&s.clips[0]).expect("serialize");
    let back: state::Clip = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back.grade().lut, look.lut_index());
    assert_eq!(s.undo_depth(), 1);

    s.undo();
    assert_eq!(s.clips[0].grade().lut, 0, "undo left the table on the clip");
}
