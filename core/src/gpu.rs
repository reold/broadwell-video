pub struct Pipelines {
    // Preview
    pub grade_pipeline: wgpu::ComputePipeline,
    pub grade_bgl: wgpu::BindGroupLayout,
    #[allow(dead_code)]
    pub out_texture: wgpu::Texture,
    pub out_view: wgpu::TextureView,

    // Export Y
    pub grade_y_pipeline: wgpu::ComputePipeline,
    pub grade_y_bgl: wgpu::BindGroupLayout,
    pub out_y_texture: wgpu::Texture,
    pub out_y_view: wgpu::TextureView,

    // Export UV
    pub grade_uv_pipeline: wgpu::ComputePipeline,
    pub grade_uv_bgl: wgpu::BindGroupLayout,
    pub out_uv_texture: wgpu::Texture,
    pub out_uv_view: wgpu::TextureView,

    // Preview blit (bind group is built per-frame in app.rs)
    pub blit_pipeline: wgpu::RenderPipeline,
    pub blit_bgl: wgpu::BindGroupLayout,
    pub blit_sampler: wgpu::Sampler,

    // Diagnostic: N chained no-op effect passes
    pub noop_pipeline: wgpu::ComputePipeline,
    pub noop_bgl: wgpu::BindGroupLayout,
    #[allow(dead_code)]
    pub ping_a_texture: wgpu::Texture,
    pub ping_a_view: wgpu::TextureView,
    #[allow(dead_code)]
    pub ping_b_texture: wgpu::Texture,
    pub ping_b_view: wgpu::TextureView,

    /// Letterbox parameters: x = video aspect (w/h), y = target aspect (w/h).
    pub blit_uniform: wgpu::Buffer,
    /// The grade parameters, shared by the preview and export grade shaders.
    pub grade_uniform: wgpu::Buffer,
    /// The active look-up table as a 3D texture (binding 4 of every grade
    /// shader). A 2-cube identity when no look is active, so the binding is
    /// always valid and "no look" is one uniform value, not a missing resource.
    pub lut_texture: wgpu::Texture,
    pub lut_view: wgpu::TextureView,
    pub lut_sampler: wgpu::Sampler,
    /// Which `lut::table` index `lut_view` holds, so a look change is one upload.
    pub lut_index: Option<u8>,
}

/// Size of the `blit_uniform` contents: a single `vec4<f32>`.
pub const BLIT_UNIFORM_SIZE: u64 = 16;

/// Size of the grade parameters: three `vec4<f32>` -- the four sliders, the
/// placement, and the look index plus strength.
pub const GRADE_UNIFORM_SIZE: u64 = 48;

/// The look and placement this project shipped before either was adjustable.
///
/// exposure, contrast, saturation, gamma; scale, offset x, offset y, rotation;
/// look index, look strength, pad, pad. Kept as the buffer's initial contents so
/// a project with nothing set on it renders exactly as it always did.
pub const GRADE_NEUTRAL: [f32; 12] = [
    0.0, 1.0, 1.4, 1.1, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
];

/// The uniform contents for one clip's grade, in the order the shaders declare.
///
/// Shared by the render loop and the GPU tests so the two cannot disagree about
/// where a field lives.
pub fn grade_uniform_values(
    params: &crate::state::GradeParams,
    placement: &crate::state::Transform,
) -> [f32; 12] {
    let mut values = [0.0f32; 12];
    values[..4].copy_from_slice(&params.to_array());
    values[4..8].copy_from_slice(&placement.to_array());
    values[8] = params.lut as f32;
    // No table means no sampling at all, whatever strength was left behind.
    values[9] = if params.lut == 0 {
        0.0
    } else {
        params.lut_strength.clamp(0.0, 1.0)
    };
    values
}

/// `(video_aspect, target_aspect, 0, 0)` for `blit.wgsl`.
///
/// `video_aspect` is width / height and already folds in any non-square
/// pixels (see `ffmpeg::display_aspect`).
pub fn letterbox_params(video_aspect: f32, target_w: u32, target_h: u32) -> [f32; 4] {
    let tw = target_w.max(1) as f32;
    let th = target_h.max(1) as f32;
    [video_aspect.max(0.000001), tw / th, 0.0, 0.0]
}

impl Pipelines {
    /// Update the grade parameters. Call before submitting the frame.
    pub fn set_grade_params(&self, queue: &wgpu::Queue, params: [f32; 12]) {
        queue.write_buffer(&self.grade_uniform, 0, bytemuck::cast_slice(&params));
    }

    /// Upload the table for `index`, if it is not the one already bound.
    ///
    /// Called from the render loop once per frame: the comparison is two bytes,
    /// and it means a look change costs one upload rather than one per frame.
    /// The old texture is dropped here; wgpu keeps it alive until the last bind
    /// group that refers to it has finished.
    pub fn ensure_lut(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, index: u8) {
        if self.lut_index == Some(index) {
            return;
        }
        let (size, table) = crate::lut::table(index);
        self.lut_texture = make_lut_texture(device, queue, size, &table);
        self.lut_view = self
            .lut_texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.lut_index = Some(index);
    }

    /// Update the letterbox parameters. Call before submitting the frame.
    pub fn set_letterbox(
        &self,
        queue: &wgpu::Queue,
        video_aspect: f32,
        target_w: u32,
        target_h: u32,
    ) {
        let params = letterbox_params(video_aspect, target_w, target_h);
        queue.write_buffer(&self.blit_uniform, 0, bytemuck::cast_slice(&params));
    }

    /// Bind `source` as the blit input, together with the letterbox uniform
    /// (binding 2), so `set_letterbox` must have run for this frame.
    pub fn blit_bind_group(
        &self,
        device: &wgpu::Device,
        source: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit-bg"),
            layout: &self.blit_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Sampler(&self.blit_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.blit_uniform.as_entire_binding(),
                },
            ],
        })
    }
}

fn make_yuv_grade_bgl(
    device: &wgpu::Device,
    storage_format: wgpu::TextureFormat,
    label: &str,
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: storage_format,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
            // The grade parameters. One layout for all three grade shaders, so
            // the preview and the export cannot drift apart without failing to
            // build.
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(GRADE_UNIFORM_SIZE),
                },
                count: None,
            },
            // The look-up table. Filtering on all three axes is what makes one
            // texture fetch a trilinear read of a 33³ (or 2³) cube.
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D3,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// A 3D texture holding one look-up table, red fastest, as a 3D upload wants.
fn make_lut_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: u32,
    table: &[u8],
) -> wgpu::Texture {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("lut-3d"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: size,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        table,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size * 4),
            rows_per_image: Some(size),
        },
        wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: size,
        },
    );
    texture
}

fn make_grade_pipeline(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    shader: &wgpu::ShaderModule,
    label: &str,
) -> wgpu::ComputePipeline {
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(bgl)],
        immediate_size: 0,
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&pl),
        module: shader,
        entry_point: Some("main"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    })
}

fn make_noop_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("noop-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
        ],
    })
}

fn make_ping_texture(device: &wgpu::Device, label: &str, vw: u32, vh: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: vw,
            height: vh,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

pub fn build_pipelines(
    host: &grafting::HostWgpuContext,
    surface_format: wgpu::TextureFormat,
    vw: u32,
    vh: u32,
) -> Pipelines {
    let uv_w = vw / 2;
    let uv_h = vh / 2;
    let device = &host.device;

    // Preview RGBA output (the grade target).
    let out_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("graded-rgba"),
        size: wgpu::Extent3d {
            width: vw,
            height: vh,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let out_view = out_texture.create_view(&wgpu::TextureViewDescriptor::default());

    // Ping-pong intermediates for the diagnostic effect chain.
    let ping_a_texture = make_ping_texture(device, "ping-a", vw, vh);
    let ping_a_view = ping_a_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let ping_b_texture = make_ping_texture(device, "ping-b", vw, vh);
    let ping_b_view = ping_b_texture.create_view(&wgpu::TextureViewDescriptor::default());

    // Export Y (packed R32Uint).
    let y_tex_w = vw / 4;
    let out_y_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("graded-y-packed"),
        size: wgpu::Extent3d {
            width: y_tex_w,
            height: vh,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Uint,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let out_y_view = out_y_texture.create_view(&wgpu::TextureViewDescriptor::default());

    // Export UV (packed R32Uint).
    let uv_tex_w = uv_w / 2;
    let out_uv_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("graded-uv-packed"),
        size: wgpu::Extent3d {
            width: uv_tex_w,
            height: uv_h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Uint,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let out_uv_view = out_uv_texture.create_view(&wgpu::TextureViewDescriptor::default());

    // Shaders
    let grade_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("grade-shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("grade.wgsl").into()),
    });
    let grade_y_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("grade-y-shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("grade_y.wgsl").into()),
    });
    let grade_uv_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("grade-uv-shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("grade_uv.wgsl").into()),
    });
    let noop_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("noop-shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("noop.wgsl").into()),
    });

    let grade_bgl = make_yuv_grade_bgl(device, wgpu::TextureFormat::Rgba8Unorm, "grade-bgl");
    let grade_y_bgl = make_yuv_grade_bgl(device, wgpu::TextureFormat::R32Uint, "grade-y-bgl");
    let grade_uv_bgl = make_yuv_grade_bgl(device, wgpu::TextureFormat::R32Uint, "grade-uv-bgl");
    let noop_bgl = make_noop_bgl(device);

    let grade_pipeline = make_grade_pipeline(device, &grade_bgl, &grade_shader, "grade-pipeline");
    let grade_y_pipeline =
        make_grade_pipeline(device, &grade_y_bgl, &grade_y_shader, "grade-y-pipeline");
    let grade_uv_pipeline =
        make_grade_pipeline(device, &grade_uv_bgl, &grade_uv_shader, "grade-uv-pipeline");
    let noop_pipeline = make_grade_pipeline(device, &noop_bgl, &noop_shader, "noop-pipeline");

    // Blit pipeline
    let blit_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("blit-shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("blit.wgsl").into()),
    });
    let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("blit-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(BLIT_UNIFORM_SIZE),
                },
                count: None,
            },
        ],
    });
    let blit_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("blit-pl"),
        bind_group_layouts: &[Some(&blit_bgl)],
        immediate_size: 0,
    });
    let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("blit-pipeline"),
        layout: Some(&blit_pl),
        vertex: wgpu::VertexState {
            module: &blit_shader,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &blit_shader,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format: surface_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    let blit_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("blit-sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    // Letterbox parameters, rewritten every frame from the live surface size.
    let grade_uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("grade-uniform"),
        size: GRADE_UNIFORM_SIZE,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    host.queue
        .write_buffer(&grade_uniform, 0, bytemuck::cast_slice(&GRADE_NEUTRAL));

    let blit_uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("blit-uniform"),
        size: BLIT_UNIFORM_SIZE,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    // Neutral default (no bars) so the uniform is never read uninitialised
    // before the first `set_letterbox` call.
    let neutral = letterbox_params(vw as f32 / vh.max(1) as f32, vw, vh);
    host.queue
        .write_buffer(&blit_uniform, 0, bytemuck::cast_slice(&neutral));

    // The table the grade samples, and the sampler that makes a fetch trilinear.
    let lut_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("lut-sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let (lut_size, lut_table) = crate::lut::table(0);
    let lut_texture = make_lut_texture(device, &host.queue, lut_size, &lut_table);
    let lut_view = lut_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let lut_index = Some(0);

    Pipelines {
        grade_pipeline,
        grade_bgl,
        out_texture,
        out_view,
        grade_y_pipeline,
        grade_y_bgl,
        out_y_texture,
        out_y_view,
        grade_uv_pipeline,
        grade_uv_bgl,
        out_uv_texture,
        out_uv_view,
        blit_pipeline,
        blit_bgl,
        blit_sampler,
        blit_uniform,
        grade_uniform,
        lut_texture,
        lut_view,
        lut_sampler,
        lut_index,
        noop_pipeline,
        noop_bgl,
        ping_a_texture,
        ping_a_view,
        ping_b_texture,
        ping_b_view,
    }
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub struct CacheKey {
    pub dev: u64,
    pub ino: u64,
    pub offset: u64,
    pub modifier: u64,
}

pub struct CachedNv12 {
    #[allow(dead_code)]
    pub y_texture: wgpu::Texture,
    #[allow(dead_code)]
    pub uv_texture: wgpu::Texture,
    pub y_view: wgpu::TextureView,
    pub uv_view: wgpu::TextureView,
}
