//! Pipelines and layouts. All are created at start-up, so no shader compiles during flight.
use crate::{gpu, GpuGenPatch, DEPTH, MAX_BATCH};
use pvu_world::noise::OctaveBase;
use pvu_world::terrain::{Shape, Vertex, OCTAVES, PATCH_VERTS};
use wgpu::{BindingType as B, ShaderStages as S};

macro_rules! wgsl {
    ($($f:literal),+) => { concat!($(include_str!(concat!("../shaders/", $f, ".wgsl")), "\n"),+) };
}
pub(crate) const BAKE: &str = wgsl!("noise", "terrain_fn", "cube", "surface", "bake");

pub(crate) fn uniform(dynamic: bool) -> B {
    B::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: dynamic, min_binding_size: None }
}
pub(crate) fn storage(read_only: bool) -> B {
    B::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None }
}
fn texture(view_dimension: wgpu::TextureViewDimension) -> B {
    B::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension, multisampled: false }
}
pub(crate) fn storage_texture(format: wgpu::TextureFormat, view_dimension: wgpu::TextureViewDimension) -> B {
    B::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format, view_dimension }
}

pub struct Pipelines {
    pub frame_layout: wgpu::BindGroupLayout,
    pub view_layout: wgpu::BindGroupLayout,
    pub terrain_layout: wgpu::BindGroupLayout,
    pub lut_layout: wgpu::BindGroupLayout,
    /// One read-only list: cloud cards or trees.
    pub card_layout: wgpu::BindGroupLayout,
    pub grow_layout: wgpu::BindGroupLayout,
    pub grow_trees: wgpu::ComputePipeline,
    pub terrain: wgpu::RenderPipeline,
    pub tree: wgpu::RenderPipeline,
    pub tree_shade: wgpu::RenderPipeline,
    pub body: wgpu::RenderPipeline,
    /// For a planet that fades in.
    pub body_over: wgpu::RenderPipeline,
    pub sky: wgpu::RenderPipeline,
    pub star: wgpu::RenderPipeline,
    pub ring: wgpu::RenderPipeline,
    pub cloud: wgpu::RenderPipeline,
    pub card: wgpu::RenderPipeline,
    pub rock: wgpu::RenderPipeline,
    pub rock_shadow: wgpu::RenderPipeline,
    pub plant: wgpu::RenderPipeline,
    pub falls: wgpu::RenderPipeline,
    pub sea: wgpu::RenderPipeline,
    pub rock_layout: wgpu::BindGroupLayout,
    pub transmittance: wgpu::ComputePipeline,
    pub sky_view: wgpu::ComputePipeline,
    pub air: wgpu::ComputePipeline,
}

impl Pipelines {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, samples: u32) -> Self {
        use wgpu::TextureViewDimension as D;
        let all = S::VERTEX | S::FRAGMENT | S::COMPUTE;
        let sampler = B::Sampler(wgpu::SamplerBindingType::Filtering);
        let frame_layout = gpu::layout(device, "frame", all, &[
            uniform(false),
            sampler,
            sampler,
            texture(D::D2),
            texture(D::D2),
            texture(D::D3),
            texture(D::Cube),
            texture(D::D2),
            texture(D::Cube),
            texture(D::CubeArray),
            uniform(false),
            texture(D::D2Array),
            texture(D::D2Array),
            B::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: D::D2Array, multisampled: false },
            B::Sampler(wgpu::SamplerBindingType::Comparison),
        ]);
        let rock_layout = gpu::layout(device, "landmarks", S::VERTEX, &[storage(true), storage(true), storage(true)]);
        let card_layout = gpu::layout(device, "cloud cards", S::VERTEX | S::FRAGMENT, &[storage(true)]);
        let view_layout = gpu::layout(device, "view", S::VERTEX, &[uniform(true)]);
        let terrain_layout = gpu::layout(device, "terrain", S::VERTEX | S::COMPUTE, &[storage(true), storage(true)]);
        let half = wgpu::TextureFormat::Rgba16Float;
        let lut_layout = gpu::layout(device, "lut", S::COMPUTE, &[storage_texture(half, D::D2), storage_texture(half, D::D2), storage_texture(half, D::D3)]);

        let terrain_mod = gpu::shader(device, "terrain", wgsl!("common", "cube", "surface", "patch", "terrain"));
        let tree_mod = gpu::shader(device, "trees", wgsl!("common", "tree", "trees"));
        let grow_mod = gpu::shader(device, "grow trees", wgsl!("common", "cube", "surface", "patch", "tree", "trees_grow"));
        let grow_layout = gpu::layout(device, "grow trees", S::COMPUTE, &[storage(false), storage(false), uniform(false)]);
        let grow_pl = gpu::pipeline_layout(device, &[&frame_layout, &grow_layout, &terrain_layout]);
        let space_mod = gpu::shader(device, "space", wgsl!("common", "cube", "space"));
        let rock_mod = gpu::shader(device, "landmarks", wgsl!("common", "landmark"));
        let sea_mod = gpu::shader(device, "cloud sea", wgsl!("common", "sea"));
        let rock_pl = gpu::pipeline_layout(device, &[&frame_layout, &view_layout, &rock_layout]);
        let atmo_mod = gpu::shader(device, "atmosphere", wgsl!("common", "atmosphere"));
        let terrain_pl = gpu::pipeline_layout(device, &[&frame_layout, &view_layout, &terrain_layout]);
        let space_pl = gpu::pipeline_layout(device, &[&frame_layout, &view_layout]);
        let card_pl = gpu::pipeline_layout(device, &[&frame_layout, &view_layout, &card_layout]);
        let lut_pl = gpu::pipeline_layout(device, &[&frame_layout, &lut_layout]);

        struct Draw<'a> {
            module: &'a wgpu::ShaderModule,
            layout: &'a wgpu::PipelineLayout,
            vs: &'a str,
            fs: &'a str,
            write: bool,
            cull: bool,
            blend: bool,
            /// Instances come from a list of numbers.
            list: bool,
        }
        let list = [Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![0 => Uint32] })];
        let make = |d: Draw| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(d.fs),
                layout: Some(d.layout),
                vertex: wgpu::VertexState { module: d.module, entry_point: Some(d.vs), compilation_options: Default::default(), buffers: if d.list { &list } else { &[] } },
                primitive: wgpu::PrimitiveState { cull_mode: d.cull.then_some(wgpu::Face::Back), ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(d.write),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: d.module,
                    entry_point: Some(d.fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: d.blend.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let space = |vs, fs, write, cull, blend| make(Draw { module: &space_mod, layout: &space_pl, vs, fs, write, cull, blend, list: false });
        Self {
            terrain: make(Draw { module: &terrain_mod, layout: &terrain_pl, vs: "vs", fs: "fs", write: true, cull: true, blend: false, list: true }),
            tree_shade: make(Draw { module: &tree_mod, layout: &card_pl, vs: "shade_vs", fs: "shade_fs", write: false, cull: false, blend: true, list: false }),
            tree: make(Draw { module: &tree_mod, layout: &card_pl, vs: "tree_vs", fs: "tree_fs", write: true, cull: false, blend: false, list: false }),
            body: space("body_vs", "body_fs", true, true, false),
            body_over: space("body_vs", "body_fs", false, true, true),
            sky: space("sky_vs", "sky_fs", false, false, false),
            star: space("star_vs", "star_fs", false, false, true),
            ring: space("ring_vs", "ring_fs", false, false, true),
            cloud: space("cloud_vs", "cloud_fs", false, false, true),
            rock: make(Draw { module: &rock_mod, layout: &rock_pl, vs: "rock_vs", fs: "rock_fs", write: true, cull: true, blend: false, list: false }),
            plant: make(Draw { module: &rock_mod, layout: &rock_pl, vs: "part_vs", fs: "plant_fs", write: true, cull: false, blend: false, list: false }),
            falls: make(Draw { module: &rock_mod, layout: &rock_pl, vs: "part_vs", fs: "falls_fs", write: false, cull: false, blend: true, list: false }),
            sea: make(Draw { module: &sea_mod, layout: &space_pl, vs: "sea_vs", fs: "sea_fs", write: true, cull: false, blend: true, list: false }),
            rock_shadow: device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("landmark shadows"),
                layout: Some(&rock_pl),
                vertex: wgpu::VertexState { module: &rock_mod, entry_point: Some("rock_shadow_vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: None,
                multiview_mask: None,
                cache: None,
            }),
            rock_layout,
            card: make(Draw { module: &space_mod, layout: &card_pl, vs: "card_vs", fs: "card_fs", write: false, cull: false, blend: true, list: false }),
            transmittance: gpu::compute(device, &lut_pl, &atmo_mod, "transmittance"),
            sky_view: gpu::compute(device, &lut_pl, &atmo_mod, "sky_view"),
            air: gpu::compute(device, &lut_pl, &atmo_mod, "air_volume"),
            frame_layout,
            view_layout,
            terrain_layout,
            lut_layout,
            card_layout,
            grow_trees: gpu::compute(device, &grow_pl, &grow_mod, "grow_trees"),
            grow_layout,
        }
    }
}

/// Patch generation and the pool it writes to.
pub struct Gen {
    pub shapes: wgpu::Buffer,
    pub octaves: wgpu::Buffer,
    pub inputs: wgpu::Buffer,
    pub bounds: wgpu::Buffer,
    pub pool: wgpu::Buffer,
    pub group: wgpu::BindGroup,
    pub heights: wgpu::ComputePipeline,
    pub finish: wgpu::ComputePipeline,
}

impl Gen {
    pub fn new(device: &wgpu::Device, slots: u32) -> Self {
        use wgpu::BufferUsages as U;
        let st = U::STORAGE | U::COPY_DST;
        let wide = (37 * 37 * MAX_BATCH * 16) as u64;
        let shapes = gpu::buffer(device, "shape", size_of::<Shape>() as u64, st);
        let octaves = gpu::buffer(device, "octaves", (size_of::<OctaveBase>() * OCTAVES * MAX_BATCH) as u64, st);
        let inputs = gpu::buffer(device, "gen inputs", (size_of::<GpuGenPatch>() * MAX_BATCH) as u64, st);
        let bounds = gpu::buffer(device, "bounds", (8 * MAX_BATCH) as u64, st | U::COPY_SRC);
        let pool = gpu::buffer(device, "patch pool", (slots as usize * PATCH_VERTS * size_of::<Vertex>()) as u64, st | U::COPY_SRC);
        let (a, b) = (gpu::buffer(device, "scratch", wide, U::STORAGE), gpu::buffer(device, "scratch material", wide, U::STORAGE));
        let layout = gpu::layout(device, "gen", S::COMPUTE, &[storage(true), storage(true), storage(true), storage(false), storage(false), storage(false), storage(false)]);
        let group = gpu::group(device, "gen", &layout, &[
            shapes.as_entire_binding(),
            octaves.as_entire_binding(),
            inputs.as_entire_binding(),
            a.as_entire_binding(),
            b.as_entire_binding(),
            pool.as_entire_binding(),
            bounds.as_entire_binding(),
        ]);
        let module = gpu::shader(device, "generate", wgsl!("noise", "terrain_fn", "cube", "gen_patch"));
        let pl = gpu::pipeline_layout(device, &[&layout]);
        Self {
            heights: gpu::compute(device, &pl, &module, "heights"),
            finish: gpu::compute(device, &pl, &module, "finish"),
            shapes,
            octaves,
            inputs,
            bounds,
            pool,
            group,
        }
    }
    pub fn set_shape(&self, queue: &wgpu::Queue, s: &Shape) {
        queue.write_buffer(&self.shapes, 0, bytemuck::bytes_of(s));
    }
}
