//! Small wgpu helpers, textures, and the one-off bakes at load time.
use crate::pipelines::{storage, storage_texture, uniform, BAKE};
use crate::MAX_BODIES;
use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use pvu_world::noise::OctaveBase;
use pvu_world::system::{Kind, System};
use pvu_world::terrain::{octave_bases, Shape};
use wgpu::{TextureFormat as F, TextureUsages as U, TextureViewDimension as D};

pub const TRANS: (u32, u32) = (128, 32);
pub const SKY: (u32, u32) = (64, 128);
pub const AIR: (u32, u32, u32) = (32, 64, 24);
const CLOUD_RES: u32 = 512;
const SPACE_RES: u32 = 256;
const BODY_RES: u32 = 256;
const BODY_MIPS: u32 = 6;
const TILE_RES: u32 = 256;
pub const SHADE_RES: u32 = 2048;
const BILLOW_RES: u32 = 512;
const BILLOW_MIPS: u32 = 8;
const CARD_RES: u32 = 256;
const CARD_MIPS: u32 = 5;

pub fn buffer(device: &wgpu::Device, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false })
}
pub fn layout(device: &wgpu::Device, label: &str, visibility: wgpu::ShaderStages, types: &[wgpu::BindingType]) -> wgpu::BindGroupLayout {
    let entries: Vec<_> = types.iter().enumerate().map(|(i, &ty)| wgpu::BindGroupLayoutEntry { binding: i as u32, visibility, ty, count: None }).collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &entries })
}
pub fn group(device: &wgpu::Device, label: &str, layout: &wgpu::BindGroupLayout, res: &[wgpu::BindingResource]) -> wgpu::BindGroup {
    let entries: Vec<_> = res.iter().enumerate().map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r.clone() }).collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout, entries: &entries })
}
pub fn pipeline_layout(device: &wgpu::Device, groups: &[&wgpu::BindGroupLayout]) -> wgpu::PipelineLayout {
    let g: Vec<_> = groups.iter().map(|g| Some(*g)).collect();
    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &g, immediate_size: 0 })
}
pub fn shader(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
    explain_errors(label, source);
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(source.into()) })
}
/// The device only says that a shader is wrong. This says what and where; `scripts/check.py` finds the file.
#[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
fn explain_errors(label: &str, source: &str) {
    use wgpu::naga::{front::wgsl, valid};
    let (what, at) = match wgsl::parse_str(source) {
        Err(e) => (e.message().to_string(), e.location(source)),
        Ok(m) => match valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::all()).validate(&m) {
            Ok(_) => return,
            Err(e) => {
                let (mut what, mut cause) = (e.as_inner().to_string(), std::error::Error::source(e.as_inner()));
                while let Some(c) = cause {
                    what += &format!(": {c}");
                    cause = c.source();
                }
                (what, e.location(source))
            }
        },
    };
    let line = at.and_then(|l| source.lines().nth(l.line_number as usize - 1)).unwrap_or("");
    panic!("shader '{label}': {what}\nline: {line}");
}
pub fn compute(device: &wgpu::Device, layout: &wgpu::PipelineLayout, module: &wgpu::ShaderModule, entry: &str) -> wgpu::ComputePipeline {
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry),
        layout: Some(layout),
        module,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        cache: None,
    })
}

pub struct Textures {
    pub linear: wgpu::Sampler,
    pub repeat: wgpu::Sampler,
    pub transmittance: wgpu::TextureView,
    pub sky: wgpu::TextureView,
    pub air: wgpu::TextureView,
    pub clouds: wgpu::TextureView,
    pub tile: wgpu::TextureView,
    pub space: wgpu::TextureView,
    pub cards: wgpu::TextureView,
    pub billow: wgpu::TextureView,
    /// Landmark shadows: a fine map near the head and a wide one.
    pub shade: wgpu::TextureView,
    pub shade_layers: [wgpu::TextureView; 2],
    pub dummy_shade: wgpu::TextureView,
    pub compare: wgpu::Sampler,
    pub bodies: wgpu::TextureView,
    pub dummy_2d: wgpu::TextureView,
    pub dummy_3d: wgpu::TextureView,
    pub dummy_out_2d: wgpu::TextureView,
    pub dummy_out_3d: wgpu::TextureView,
    clouds_tex: wgpu::Texture,
    cards_tex: wgpu::Texture,
    billow_tex: wgpu::Texture,
    space_tex: wgpu::Texture,
    bodies_tex: wgpu::Texture,
}

impl Textures {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let sampler = |address, anisotropy_clamp| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: None,
                address_mode_u: address,
                address_mode_v: address,
                address_mode_w: address,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp,
                ..Default::default()
            })
        };
        let tex = |label, (w, h, d): (u32, u32, u32), three_d: bool, mips, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: d },
                mip_level_count: mips,
                sample_count: 1,
                dimension: if three_d { wgpu::TextureDimension::D3 } else { wgpu::TextureDimension::D2 },
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let lut = U::TEXTURE_BINDING | U::STORAGE_BINDING;
        let view = |t: &wgpu::Texture, d| t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(d), ..Default::default() });
        let clouds_tex = tex("clouds", (CLOUD_RES, CLOUD_RES, 6), false, 1, F::Rgba8Unorm, lut);
        let space_tex = tex("space", (SPACE_RES, SPACE_RES, 6), false, 1, F::Rgba8Unorm, lut);
        let bodies_tex = tex("bodies", (BODY_RES, BODY_RES, 6 * MAX_BODIES as u32), false, BODY_MIPS, F::Rgba8Unorm, lut);
        let cards_tex = tex("cloud cards", (CARD_RES, CARD_RES, 6), false, CARD_MIPS, F::Rgba8Unorm, lut);
        let billow_tex = tex("billows", (BILLOW_RES, BILLOW_RES, 1), false, BILLOW_MIPS, F::Rgba8Unorm, lut);
        let depth = U::TEXTURE_BINDING | U::RENDER_ATTACHMENT;
        let shade_tex = tex("landmark shadows", (SHADE_RES, SHADE_RES, 2), false, 1, crate::DEPTH, depth);
        let dummy_shade = tex("dummy", (1, 1, 2), false, 1, crate::DEPTH, depth);
        let tile = tex("tile", (TILE_RES, TILE_RES, 1), false, TILE_RES.ilog2() + 1, F::Rgba8Unorm, U::TEXTURE_BINDING | U::COPY_DST);
        fill_tile(queue, &tile);
        Self {
            linear: sampler(wgpu::AddressMode::ClampToEdge, 1),
            repeat: sampler(wgpu::AddressMode::Repeat, 1),
            transmittance: view(&tex("transmittance", (TRANS.0, TRANS.1, 1), false, 1, F::Rgba16Float, lut), D::D2),
            sky: view(&tex("sky", (SKY.0, SKY.1, 1), false, 1, F::Rgba16Float, lut), D::D2),
            air: view(&tex("air", AIR, true, 1, F::Rgba16Float, lut), D::D3),
            clouds: view(&clouds_tex, D::Cube),
            tile: view(&tile, D::D2),
            space: view(&space_tex, D::Cube),
            cards: view(&cards_tex, D::D2Array),
            billow: view(&billow_tex, D::D2Array),
            shade: view(&shade_tex, D::D2Array),
            shade_layers: [0, 1].map(|i| shade_tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(D::D2), base_array_layer: i, array_layer_count: Some(1), ..Default::default() })),
            dummy_shade: view(&dummy_shade, D::D2Array),
            compare: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare: Some(wgpu::CompareFunction::GreaterEqual),
                ..Default::default()
            }),
            bodies: view(&bodies_tex, D::CubeArray),
            dummy_2d: view(&tex("dummy", (1, 1, 1), false, 1, F::Rgba16Float, lut), D::D2),
            dummy_3d: view(&tex("dummy", (1, 1, 1), true, 1, F::Rgba16Float, lut), D::D3),
            dummy_out_2d: view(&tex("dummy", (1, 1, 1), false, 1, F::Rgba16Float, lut), D::D2),
            dummy_out_3d: view(&tex("dummy", (1, 1, 1), true, 1, F::Rgba16Float, lut), D::D3),
            clouds_tex,
            cards_tex,
            billow_tex,
            space_tex,
            bodies_tex,
        }
    }
}

/// Four independent channels of seamless noise, with mip levels.
fn fill_tile(queue: &wgpu::Queue, tex: &wgpu::Texture) {
    let n = TILE_RES as usize;
    let hash = |x: u32, y: u32, s: u32| {
        let mut h = x.wrapping_mul(0x8da6b343) ^ y.wrapping_mul(0xd8163841) ^ s.wrapping_mul(0xcb1ab31f);
        h = (h ^ (h >> 15)).wrapping_mul(0x2c1b3c6d);
        h = (h ^ (h >> 12)).wrapping_mul(0x297a2d39);
        (h ^ (h >> 15)) as f32 / u32::MAX as f32
    };
    let mut level = vec![[0f32; 4]; n * n];
    for (c, first) in [3u32, 4, 2, 5].into_iter().enumerate() {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for y in 0..n {
            for x in 0..n {
                let (mut v, mut a) = (0.0, 0.5);
                for o in first..8 {
                    let cells = 1u32 << o;
                    let (fx, fy) = (x as f32 * cells as f32 / n as f32, y as f32 * cells as f32 / n as f32);
                    let (ix, iy) = (fx as u32, fy as u32);
                    let s = |t: f32| t * t * (3.0 - 2.0 * t);
                    let (tx, ty) = (s(fx.fract()), s(fy.fract()));
                    let h = |i: u32, j: u32| hash((ix + i) % cells, (iy + j) % cells, c as u32 * 16 + o);
                    v += a * ((h(0, 0) * (1.0 - tx) + h(1, 0) * tx) * (1.0 - ty) + (h(0, 1) * (1.0 - tx) + h(1, 1) * tx) * ty);
                    a *= 0.55;
                }
                level[y * n + x][c] = v;
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        for p in &mut level {
            p[c] = (p[c] - lo) / (hi - lo);
        }
    }
    let mut size = n;
    for mip in 0..tex.mip_level_count() {
        let bytes: Vec<u8> = level.iter().flatten().map(|v| (v * 255.0 + 0.5) as u8).collect();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: tex, mip_level: mip, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &bytes,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size as u32 * 4), rows_per_image: None },
            wgpu::Extent3d { width: size as u32, height: size as u32, depth_or_array_layers: 1 },
        );
        if size > 1 {
            let half = size / 2;
            level = (0..half * half)
                .map(|i| {
                    let (x, y) = (i % half * 2, i / half * 2);
                    std::array::from_fn(|c| (level[y * size + x][c] + level[y * size + x + 1][c] + level[(y + 1) * size + x][c] + level[(y + 1) * size + x + 1][c]) * 0.25)
                })
                .collect();
            size = half;
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Bake {
    shape: u32,
    face_base: u32,
    seed: f32,
    res: f32,
    pal: [[f32; 4]; 8],
}

/// Cloud patterns, deep space, and every planet as seen from afar.
pub fn bake(device: &wgpu::Device, queue: &wgpu::Queue, tex: &Textures, system: &System) {
    let st = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
    let n = system.bodies.len().min(MAX_BODIES);
    let shapes: Vec<Shape> = system.bodies[..n].iter().map(|b| b.shape).collect();
    let oct: Vec<OctaveBase> = system.bodies[..n].iter().flat_map(|b| octave_bases(DVec3::ZERO, b.seed, b.shape.scale)).collect();
    let shape_buf = buffer(device, "bake shapes", (shapes.len() * size_of::<Shape>()) as u64, st);
    let oct_buf = buffer(device, "bake octaves", (oct.len() * size_of::<OctaveBase>()) as u64, st);
    queue.write_buffer(&shape_buf, 0, bytemuck::cast_slice(&shapes));
    queue.write_buffer(&oct_buf, 0, bytemuck::cast_slice(&oct));

    let layout = layout(device, "bake", wgpu::ShaderStages::COMPUTE, &[storage(true), storage(true), uniform(false), storage_texture(F::Rgba8Unorm, D::D2Array)]);
    let pl = pipeline_layout(device, &[&layout]);
    let module = shader(device, "bake", BAKE);
    let mut enc = device.create_command_encoder(&Default::default());
    let mut run = |pipeline: &wgpu::ComputePipeline, target: &wgpu::Texture, mip: u32, b: Bake| {
        let u = buffer(device, "bake uniform", size_of::<Bake>() as u64, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        queue.write_buffer(&u, 0, bytemuck::bytes_of(&b));
        let view = target.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(D::D2Array),
            base_mip_level: mip,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let g = group(device, "bake", &layout, &[shape_buf.as_entire_binding(), oct_buf.as_entire_binding(), u.as_entire_binding(), wgpu::BindingResource::TextureView(&view)]);
        let mut pass = enc.begin_compute_pass(&Default::default());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &g, &[]);
        let groups = (b.res as u32).div_ceil(8);
        pass.dispatch_workgroups(groups, groups, 6);
    };
    let base = Bake { shape: 0, face_base: 0, seed: (system.seed % 997) as f32 * 1.37, res: CLOUD_RES as f32, pal: [[0.0; 4]; 8] };
    run(&compute(device, &pl, &module, "clouds"), &tex.clouds_tex, 0, base);
    run(&compute(device, &pl, &module, "space"), &tex.space_tex, 0, Bake { res: SPACE_RES as f32, ..base });
    let cards = compute(device, &pl, &module, "cards");
    for mip in 0..CARD_MIPS {
        run(&cards, &tex.cards_tex, mip, Bake { res: (CARD_RES >> mip) as f32, ..base });
    }
    let billows = compute(device, &pl, &module, "billows");
    for mip in 0..BILLOW_MIPS {
        run(&billows, &tex.billow_tex, mip, Bake { res: (BILLOW_RES >> mip) as f32, ..base });
    }
    let planet = compute(device, &pl, &module, "planet");
    for (i, b) in system.bodies[..n].iter().enumerate() {
        let p = &b.palette;
        let mut pal = [p.lush, p.dry, p.rock, p.strata, p.sand, p.snow, p.shallow, p.deep].map(|c| c.extend(0.0).to_array());
        pal[0][3] = if b.kind == Kind::Terrain { b.atmosphere.clouds } else { 0.0 };
        pal[1][3] = b.sea.is_some() as u32 as f32;
        for mip in 0..BODY_MIPS {
            run(&planet, &tex.bodies_tex, mip, Bake { shape: i as u32, face_base: i as u32 * 6, seed: (b.seed % 997) as f32 * 0.73, res: (BODY_RES >> mip) as f32, pal });
        }
    }
    queue.submit([enc.finish()]);
}
