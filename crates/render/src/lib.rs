//! Draws a frame description for any number of eyes. Owns all GPU memory; nothing is
//! allocated after start-up except when the render size changes.
mod banks;
mod gpu;
mod landmarks;
mod pipelines;
mod uniforms;

use bytemuck::Zeroable;
use glam::{DVec3, Mat4, Vec3, Vec4};
use pipelines::{Gen, Pipelines};
use pvu_stream::{DrawPatch, Quarter, Request, MORPH_START};
use pvu_world::cube::GRID;
use pvu_world::noise::OctaveBase;
use pvu_world::style::Style;
use pvu_world::system::{Body, Kind, System};
use pvu_world::terrain::{self, Vertex, OCTAVES, PATCH_VERTS, SIDE};
use std::sync::{Arc, Mutex};
pub use uniforms::*;

pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const MAX_DRAWS: usize = 1024;
/// Cells with single trees, cells with groves, and cells with grass and stones.
pub const MAX_SCATTER: usize = 96 + 64 + 64;
const TREE_RANGE: f32 = 1750.0;
const TREES_PER_PATCH: u32 = 256;
const TREE_VERTS: u32 = 30;
const TREE_BYTES: u64 = 48;
pub const MAX_BODIES: usize = 8;
pub const MAX_EYES: usize = 2;
pub const MAX_BATCH: usize = 32;
const STARS: u32 = 6000;
const READBACKS: usize = 8;
const VIEW_STRIDE: u64 = 256;
/// GPU stages that report their time, when the device supports timestamps.
pub const STAGES: [&str; 4] = ["generate", "atmosphere", "left eye", "right eye"];

/// Implementation choices that can be switched while running. See docs/EXPERIMENTS.md.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Variants {
    /// Generate patches on the GPU (true) or with the CPU reference (false).
    pub gpu_generation: bool,
    /// Evaluate haze per pixel instead of per vertex.
    pub haze_per_pixel: bool,
    /// Hide hairline gaps between patches with skirts.
    pub skirts: bool,
    pub trees: bool,
    /// Towering cloud banks in the distance.
    pub banks: bool,
    /// The cloud sea's surface.
    pub sea: bool,
    /// Giant rocks, their plants and waterfalls.
    pub rocks: bool,
    /// Draw ground that a closed cloud sea hides.
    pub under: bool,
    pub debug_levels: bool,
}
impl Default for Variants {
    fn default() -> Self {
        Self { gpu_generation: true, haze_per_pixel: false, skirts: true, trees: true, banks: true, sea: true, rocks: true, under: false, debug_levels: false }
    }
}
impl Variants {
    /// Parses `key=value` pairs, separated by commas. Returns unknown parts.
    pub fn apply(&mut self, text: &str) -> Vec<String> {
        let mut bad = Vec::new();
        for part in text.split(',').filter(|p| !p.is_empty()) {
            match part {
                "gen=gpu" => self.gpu_generation = true,
                "gen=cpu" => self.gpu_generation = false,
                "haze=pixel" => self.haze_per_pixel = true,
                "haze=vertex" => self.haze_per_pixel = false,
                "skirts=on" => self.skirts = true,
                "skirts=off" => self.skirts = false,
                "trees=on" => self.trees = true,
                "trees=off" => self.trees = false,
                "banks=on" => self.banks = true,
                "banks=off" => self.banks = false,
                "sea=on" => self.sea = true,
                "sea=off" => self.sea = false,
                "under=on" => self.under = true,
                "under=off" => self.under = false,
                "rocks=on" => self.rocks = true,
                "rocks=off" => self.rocks = false,
                "levels=on" => self.debug_levels = true,
                "levels=off" => self.debug_levels = false,
                _ => bad.push(part.to_string()),
            }
        }
        bad
    }
}

/// One eye: where to draw, and its projection relative to the head.
pub struct Eye<'a> {
    pub target: &'a wgpu::TextureView,
    pub view: EyeView,
}

#[derive(Clone, Copy, Debug)]
pub struct EyeView {
    /// Reversed-Z, infinite far plane, head-relative.
    pub view_proj: Mat4,
    pub offset: Vec3,
}

impl EyeView {
    /// `tan`: tangents of the half angles left, right, down, up (left and down negative).
    pub fn new(rotation: glam::Quat, offset: Vec3, tan: [f32; 4], near: f32) -> Self {
        let [l, r, b, t] = tan;
        let proj = Mat4::from_cols(
            Vec4::new(2.0 / (r - l), 0.0, 0.0, 0.0),
            Vec4::new(0.0, 2.0 / (t - b), 0.0, 0.0),
            Vec4::new((r + l) / (r - l), (t + b) / (t - b), 0.0, -1.0),
            Vec4::new(0.0, 0.0, near, 0.0),
        );
        let view = Mat4::from_rotation_translation(rotation, offset).inverse();
        Self { view_proj: proj * view, offset }
    }

    /// Side planes for culling, head-relative and normalised.
    pub fn planes(&self) -> [Vec4; 4] {
        let m = self.view_proj;
        let (x, y, w) = (m.row(0), m.row(1), m.row(3));
        [w + x, w - x, w + y, w - y].map(|p| p / p.truncate().length())
    }
}

/// Everything the renderer needs to know about one moment.
pub struct Frame<'a> {
    /// Head position in the system, metres from the sun.
    pub head: DVec3,
    pub time: f64,
    pub system: &'a System,
    /// The body with terrain and atmosphere, if any is near.
    pub active: Option<usize>,
    /// How far the active planet has faded in: 0 shows only its picture from afar, 1 only its ground and air.
    pub arrived: f32,
    pub draws: &'a [DrawPatch],
    /// Patches that carry trees.
    pub scatter: &'a [DrawPatch],
    /// Patches that carry groves, further out.
    pub groves: &'a [DrawPatch],
    /// Small patches that carry grass and stones, close by.
    pub near: &'a [DrawPatch],
    pub requests: &'a [Request],
    pub style: &'a Style,
}

struct Readback {
    buf: wgpu::Buffer,
    slots: Vec<u32>,
    state: Arc<Mutex<MapState>>,
    frame: u64,
}
#[derive(PartialEq, Clone, Copy)]
enum MapState {
    Idle,
    Waiting,
    Done,
}

struct TimingSlot {
    buf: wgpu::Buffer,
    state: Arc<Mutex<MapState>>,
    /// Which stages ran in that frame; the others would repeat an old time.
    ran: [bool; 4],
    frame: u64,
}

struct Timing {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    ring: Vec<TimingSlot>,
    period: f32,
}

struct Targets {
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    samples: u32,
    p: Pipelines,
    gen: Gen,
    globals: wgpu::Buffer,
    views: wgpu::Buffer,
    bodies: wgpu::Buffer,
    draws: wgpu::Buffer,
    scatter: wgpu::Buffer,
    scatter_count: u32,
    /// Sphere detail of each other body this frame.
    body_grids: [u32; MAX_BODIES],
    pool: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// For every quarter of a patch, in full and with every second vertex: first index, indices without skirts, with skirts.
    index_ranges: [(u32, u32, u32); 8],
    /// Which patches to draw with each range, one list after the other.
    parts: wgpu::Buffer,
    part_draws: Vec<(usize, u32, u32)>,
    frame_bg: wgpu::BindGroup,
    /// For the passes that write the lookup tables the main group reads.
    lut_bg: [wgpu::BindGroup; 2],
    lut_out: [wgpu::BindGroup; 2],
    view_bg: wgpu::BindGroup,
    terrain_bg: wgpu::BindGroup,
    /// Scatter patches and pool, read while choosing trees.
    candidates_bg: wgpu::BindGroup,
    grow_bg: wgpu::BindGroup,
    tree_bg: wgpu::BindGroup,
    tree_args: wgpu::Buffer,
    tree_seen: wgpu::Buffer,
    /// How many trees recent frames drew, for the statistics.
    tree_counts: Vec<(wgpu::Buffer, Arc<Mutex<MapState>>)>,
    tree_count: u32,
    landmarks: landmarks::Landmarks,
    shade_bg: wgpu::BindGroup,
    shade_layers: [wgpu::TextureView; 2],
    sea_indices: wgpu::Buffer,
    sea_count: u32,
    banks: banks::Banks,
    card_buf: wgpu::Buffer,
    card_bg: wgpu::BindGroup,
    card_count: u32,
    targets: Option<Targets>,
    readbacks: Vec<Readback>,
    completed: Vec<(u32, f32, f32)>,
    timing: Option<Timing>,
    gpu_ms: Vec<[f32; 4]>,
    active: Option<usize>,
    arriving: bool,
    frame_no: u64,
    cloud_altitude: f32,
    scratch_draws: Vec<GpuPatch>,
    cpu_patch: Vec<Vertex>,
    pub variants: Variants,
    pub stats: RenderStats,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct RenderStats {
    pub patches: u32,
    /// Triangles submitted for all eyes.
    pub triangles: u32,
    pub draw_calls: u32,
    pub generated: u32,
}

/// Limits and features the engine asks for.
pub fn device_descriptor(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
    let wanted = wgpu::Features::TIMESTAMP_QUERY;
    wgpu::DeviceDescriptor {
        label: Some("pvu"),
        required_features: adapter.features() & wanted,
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    }
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, samples: u32, slots: u32, system: &System) -> Self {
        let p = Pipelines::new(device, format, samples);
        let gen = Gen::new(device, slots);
        let tex = gpu::Textures::new(device, queue);

        let uniform = |label, size| gpu::buffer(device, label, size, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let globals = uniform("globals", size_of::<Globals>() as u64);
        let views = uniform("views", VIEW_STRIDE * MAX_EYES as u64);
        let bodies = uniform("bodies", (size_of::<GpuBody>() * MAX_BODIES) as u64);
        let draws = gpu::buffer(device, "draws", (size_of::<GpuPatch>() * MAX_DRAWS) as u64, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        let scatter = gpu::buffer(device, "scatter", (size_of::<GpuPatch>() * MAX_SCATTER) as u64, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        let pool = gen.pool.clone();
        let (index_data, index_ranges) = grid_indices();
        let parts = gpu::buffer(device, "patch parts", (MAX_DRAWS * 16) as u64, wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST);
        let indices = gpu::buffer(device, "indices", (index_data.len() * 2) as u64, wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST);
        queue.write_buffer(&indices, 0, bytemuck::cast_slice(&index_data));

        let frame_group = |trans: &wgpu::TextureView, sky: &wgpu::TextureView, air: &wgpu::TextureView, shade: &wgpu::TextureView| {
            use wgpu::BindingResource::{Sampler, TextureView};
            gpu::group(device, "frame", &p.frame_layout, &[
                globals.as_entire_binding(),
                Sampler(&tex.linear),
                Sampler(&tex.repeat),
                TextureView(trans),
                TextureView(sky),
                TextureView(air),
                TextureView(&tex.clouds),
                TextureView(&tex.tile),
                TextureView(&tex.space),
                TextureView(&tex.bodies),
                bodies.as_entire_binding(),
                TextureView(&tex.cards),
                TextureView(&tex.billow),
                TextureView(shade),
                Sampler(&tex.compare),
            ])
        };
        let frame_bg = frame_group(&tex.transmittance, &tex.sky, &tex.air, &tex.shade);
        // For drawing the shadow maps, which the main group reads.
        let shade_bg = frame_group(&tex.transmittance, &tex.sky, &tex.air, &tex.dummy_shade);
        let lut_bg = [
            frame_group(&tex.dummy_2d, &tex.dummy_2d, &tex.dummy_3d, &tex.dummy_shade),
            frame_group(&tex.transmittance, &tex.dummy_2d, &tex.dummy_3d, &tex.dummy_shade),
        ];
        // A texture cannot be read and written in one dispatch, so each step sees stand-ins for the rest.
        let lut_out = [[&tex.transmittance, &tex.dummy_out_2d, &tex.dummy_out_3d], [&tex.dummy_out_2d, &tex.sky, &tex.air]]
            .map(|v| gpu::group(device, "lut out", &p.lut_layout, &v.map(wgpu::BindingResource::TextureView)));
        let view_bg = gpu::group(device, "view", &p.view_layout, &[wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &views,
            offset: 0,
            size: wgpu::BufferSize::new(size_of::<GpuView>() as u64),
        })]);
        let terrain_bg = gpu::group(device, "terrain", &p.terrain_layout, &[draws.as_entire_binding(), pool.as_entire_binding()]);

        let candidates_bg = gpu::group(device, "tree candidates", &p.terrain_layout, &[scatter.as_entire_binding(), pool.as_entire_binding()]);
        use wgpu::BufferUsages as U;
        let trees = gpu::buffer(device, "trees", MAX_SCATTER as u64 * TREES_PER_PATCH as u64 * TREE_BYTES, U::STORAGE);
        let tree_args = gpu::buffer(device, "tree count", 32, U::STORAGE | U::INDIRECT | U::COPY_DST | U::COPY_SRC);
        let tree_seen = gpu::buffer(device, "tree culling", 144, U::UNIFORM | U::COPY_DST);
        let grow_bg = gpu::group(device, "grow trees", &p.grow_layout, &[trees.as_entire_binding(), tree_args.as_entire_binding(), tree_seen.as_entire_binding()]);
        let tree_bg = gpu::group(device, "trees", &p.card_layout, &[trees.as_entire_binding()]);
        let tree_counts = (0..4).map(|_| (gpu::buffer(device, "tree count readback", 16, U::MAP_READ | U::COPY_DST), Arc::new(Mutex::new(MapState::Idle)))).collect();

        let card_buf = gpu::buffer(device, "cloud cards", (size_of::<banks::Card>() * banks::MAX_CARDS) as u64, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        let card_bg = gpu::group(device, "cloud cards", &p.card_layout, &[card_buf.as_entire_binding()]);

        let landmarks = landmarks::Landmarks::new(device, queue, &p.rock_layout, system.seed);
        let sea = sea_indices();
        let sea_indices = gpu::buffer(device, "cloud sea indices", (sea.len() * 2) as u64, wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST);
        queue.write_buffer(&sea_indices, 0, bytemuck::cast_slice(&sea));

        gpu::bake(device, queue, &tex, system);

        let readbacks = (0..READBACKS)
            .map(|_| Readback {
                buf: gpu::buffer(device, "bounds readback", (MAX_BATCH * 8) as u64, wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST),
                slots: Vec::with_capacity(MAX_BATCH),
                state: Arc::new(Mutex::new(MapState::Idle)),
                frame: 0,
            })
            .collect();
        let timing = device.features().contains(wgpu::Features::TIMESTAMP_QUERY).then(|| Timing {
            set: device.create_query_set(&wgpu::QuerySetDescriptor { label: None, ty: wgpu::QueryType::Timestamp, count: 8 }),
            resolve: gpu::buffer(device, "timestamps", 256, wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            ring: (0..8)
                .map(|_| TimingSlot {
                    buf: gpu::buffer(device, "timestamps readback", 64, wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST),
                    state: Arc::new(Mutex::new(MapState::Idle)),
                    ran: [false; 4],
                    frame: 0,
                })
                .collect(),
            period: queue.get_timestamp_period(),
        });

        Self {
            device: device.clone(),
            queue: queue.clone(),
            format,
            samples,
            p,
            gen,
            globals,
            views,
            bodies,
            draws,
            scatter,
            scatter_count: 0,
            body_grids: [0; MAX_BODIES],
            pool,
            indices,
            index_ranges,
            parts,
            part_draws: Vec::with_capacity(8),
            frame_bg,
            lut_bg,
            lut_out,
            view_bg,
            terrain_bg,
            candidates_bg,
            grow_bg,
            tree_bg,
            tree_args,
            tree_seen,
            tree_counts,
            tree_count: 0,
            landmarks,
            shade_bg,
            shade_layers: tex.shade_layers,
            sea_indices,
            sea_count: sea.len() as u32,
            banks: Default::default(),
            card_buf,
            card_bg,
            card_count: 0,
            targets: None,
            readbacks,
            completed: Vec::with_capacity(64),
            timing,
            gpu_ms: Vec::with_capacity(16),
            active: None,
            arriving: false,
            frame_no: 0,
            cloud_altitude: 4200.0,
            scratch_draws: Vec::with_capacity(MAX_DRAWS),
            cpu_patch: vec![Vertex::zeroed(); PATCH_VERTS],
            variants: Variants::default(),
            stats: RenderStats::default(),
        }
    }

    /// Patches that finished generating: (slot, lowest, highest). Call once per frame, before streaming.
    /// Patches are held back for at least two frames so replays stay repeatable on fast devices.
    pub fn poll_completed(&mut self, wait: bool) -> std::vec::Drain<'_, (u32, f32, f32)> {
        for r in &mut self.readbacks {
            if r.slots.is_empty() || r.frame + 2 > self.frame_no + 1 {
                continue;
            }
            if wait && *r.state.lock().unwrap() == MapState::Waiting {
                let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
            }
            let mut st = r.state.lock().unwrap();
            if *st == MapState::Done {
                {
                    let data = r.buf.slice(..).get_mapped_range().expect("mapped");
                    let b: &[i32] = bytemuck::cast_slice(&data);
                    for (i, &slot) in r.slots.iter().enumerate().filter(|(_, s)| **s != u32::MAX) {
                        self.completed.push((slot, b[i * 2] as f32 / 8.0, b[i * 2 + 1] as f32 / 8.0));
                    }
                }
                r.buf.unmap();
                r.slots.clear();
                *st = MapState::Idle;
            }
        }
        self.completed.drain(..)
    }

    /// Drops results that are still on their way, for example after leaving a planet.
    pub fn forget_in_flight(&mut self) {
        for r in &mut self.readbacks {
            if !r.slots.is_empty() {
                r.slots.iter_mut().for_each(|s| *s = u32::MAX);
            }
        }
    }

    /// True when a new batch can be submitted this frame.
    pub fn can_generate(&self) -> bool {
        !self.variants.gpu_generation || self.readbacks.iter().any(|r| r.slots.is_empty())
    }

    /// Milliseconds per stage of the frames that finished since the last call, each once and in order.
    /// Empty when the device cannot measure them. With `wait`, no frame is skipped.
    pub fn gpu_times(&mut self, wait: bool) -> &[[f32; 4]] {
        self.gpu_ms.clear();
        let Some(t) = &self.timing else { return &self.gpu_ms };
        let full = t.ring.iter().all(|s| *s.state.lock().unwrap() != MapState::Idle);
        let _ = self.device.poll(if wait && full { wgpu::PollType::wait_indefinitely() } else { wgpu::PollType::Poll });
        let mut done: Vec<&TimingSlot> = t.ring.iter().filter(|s| *s.state.lock().unwrap() == MapState::Done).collect();
        done.sort_unstable_by_key(|s| s.frame);
        for s in done {
            {
                let data = s.buf.slice(..).get_mapped_range().expect("mapped");
                let q: &[u64] = bytemuck::cast_slice(&data);
                let ms = |i: usize| if s.ran[i] { q[i * 2 + 1].saturating_sub(q[i * 2]) as f32 * t.period / 1e6 } else { 0.0 };
                self.gpu_ms.push([ms(0), ms(1), ms(2), ms(3)]);
            }
            s.buf.unmap();
            *s.state.lock().unwrap() = MapState::Idle;
        }
        &self.gpu_ms
    }

    pub fn render(&mut self, frame: &Frame, size: (u32, u32), eyes: &[Eye]) {
        assert!(eyes.len() <= MAX_EYES);
        self.frame_no += 1;
        self.stats = RenderStats::default();
        self.ensure_targets(size);
        let body = frame.active.map(|i| &frame.system.bodies[i]);
        let new_planet = self.active != frame.active;
        self.active = frame.active;
        if let (true, Some(b)) = (new_planet, body) {
            self.gen.set_shape(&self.queue, &b.shape);
            self.banks = banks::Banks::new(b);
            self.landmarks.set_planet(b);
        }

        if let Some(b) = body {
            let sun = (-b.position).normalize();
            let x = sun.any_orthonormal_vector();
            let planes: Vec<_> = eyes.iter().map(|e| e.view.planes()).collect();
            self.landmarks.update(&self.queue, frame.head - b.position, b.radius(), [sun, x, sun.cross(x)], &planes);
        }
        self.write_uniforms(frame, body, eyes);
        self.write_scatter(frame, eyes);
        self.card_count = 0;
        if let (Some(b), true) = (body, self.variants.banks) {
            let cards = self.banks.visible(frame.head - b.position, b.radius());
            self.card_count = cards.len() as u32;
            self.queue.write_buffer(&self.card_buf, 0, bytemuck::cast_slice(cards));
        }
        self.arriving = body.is_some() && frame.arrived < 1.0;
        let others = self.write_bodies(frame);

        let mut enc = self.device.create_command_encoder(&Default::default());
        let pending = match body {
            Some(b) if !frame.requests.is_empty() => self.generate(&mut enc, b, frame.requests),
            _ => None,
        };
        for &(map, first, count) in &self.landmarks.shade_draws {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("landmark shadows"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shade_layers[map],
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let l = &self.landmarks;
            let (start, n) = l.versions[map];
            pass.set_pipeline(&self.p.rock_shadow);
            pass.set_bind_group(0, &self.shade_bg, &[]);
            pass.set_bind_group(1, &self.view_bg, &[0]);
            pass.set_bind_group(2, &l.shadow_bind, &[]);
            pass.set_index_buffer(l.indices.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(start..start + n, 0, first..first + count);
        }
        if body.is_some() {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("atmosphere"), timestamp_writes: self.stamp(1) });
            if new_planet {
                pass.set_bind_group(1, &self.lut_out[0], &[]);
                pass.set_bind_group(0, &self.lut_bg[0], &[]);
                pass.set_pipeline(&self.p.transmittance);
                pass.dispatch_workgroups(gpu::TRANS.0.div_ceil(8), gpu::TRANS.1.div_ceil(8), 1);
            }
            pass.set_bind_group(1, &self.lut_out[1], &[]);
            pass.set_bind_group(0, &self.lut_bg[1], &[]);
            pass.set_pipeline(&self.p.sky_view);
            pass.dispatch_workgroups(gpu::SKY.0.div_ceil(8), gpu::SKY.1.div_ceil(8), 1);
            pass.set_pipeline(&self.p.air);
            pass.dispatch_workgroups(gpu::AIR.0.div_ceil(8), gpu::AIR.1.div_ceil(8), 1);
            if self.scatter_count > 0 {
                pass.set_pipeline(&self.p.grow_trees);
                pass.set_bind_group(0, &self.frame_bg, &[]);
                pass.set_bind_group(1, &self.grow_bg, &[]);
                pass.set_bind_group(2, &self.candidates_bg, &[]);
                pass.dispatch_workgroups((self.scatter_count * TREES_PER_PATCH).div_ceil(64), 1, 1);
            }
        }
        for (i, eye) in eyes.iter().enumerate() {
            self.draw_eye(&mut enc, i, eye, body, others);
        }
        let counted = (self.scatter_count > 0).then(|| self.tree_counts.iter().position(|(_, s)| *s.lock().unwrap() == MapState::Idle)).flatten();
        if let Some(i) = counted {
            enc.copy_buffer_to_buffer(&self.tree_args, 0, &self.tree_counts[i].0, 0, 16);
        }
        let stamps = self.resolve_timing(&mut enc, [pending.is_some(), body.is_some(), true, eyes.len() > 1]);
        self.queue.submit([enc.finish()]);
        if let Some(i) = pending {
            map(&self.readbacks[i].buf, &self.readbacks[i].state);
        }
        if let Some(i) = counted {
            map(&self.tree_counts[i].0, &self.tree_counts[i].1);
        }
        if let (Some(i), Some(t)) = (stamps, &self.timing) {
            map(&t.ring[i].buf, &t.ring[i].state);
        }
    }

    fn stamp(&self, stage: u32) -> Option<wgpu::ComputePassTimestampWrites<'_>> {
        self.timing.as_ref().map(|t| wgpu::ComputePassTimestampWrites {
            query_set: &t.set,
            beginning_of_pass_write_index: Some(stage * 2),
            end_of_pass_write_index: Some(stage * 2 + 1),
        })
    }

    fn resolve_timing(&mut self, enc: &mut wgpu::CommandEncoder, ran: [bool; 4]) -> Option<usize> {
        let t = self.timing.as_mut()?;
        let i = t.ring.iter().position(|s| *s.state.lock().unwrap() == MapState::Idle)?;
        (t.ring[i].ran, t.ring[i].frame) = (ran, self.frame_no);
        enc.resolve_query_set(&t.set, 0..8, &t.resolve, 0);
        enc.copy_buffer_to_buffer(&t.resolve, 0, &t.ring[i].buf, 0, 64);
        Some(i)
    }

    fn generate(&mut self, enc: &mut wgpu::CommandEncoder, body: &Body, requests: &[Request]) -> Option<usize> {
        self.stats.generated = requests.len() as u32;
        if !self.variants.gpu_generation {
            for r in requests {
                let (lo, hi) = terrain::generate_patch(&body.shape, body.seed, &r.frame, &mut self.cpu_patch);
                let offset = r.slot as u64 * (PATCH_VERTS * size_of::<Vertex>()) as u64;
                self.queue.write_buffer(&self.pool, offset, bytemuck::cast_slice(&self.cpu_patch));
                self.completed.push((r.slot, lo, hi));
            }
            return None;
        }
        assert!(requests.len() <= MAX_BATCH);
        let i = self.readbacks.iter().position(|r| r.slots.is_empty()).expect("check can_generate first");
        let n = requests.len();
        let mut oct = Vec::<OctaveBase>::with_capacity(n * OCTAVES);
        let mut inputs = Vec::<GpuGenPatch>::with_capacity(n);
        for r in requests {
            oct.extend(terrain::octave_bases(r.frame.dir * body.radius(), body.seed, body.shape.scale));
            inputs.push(GpuGenPatch::new(r));
        }
        self.queue.write_buffer(&self.gen.octaves, 0, bytemuck::cast_slice(&oct));
        self.queue.write_buffer(&self.gen.inputs, 0, bytemuck::cast_slice(&inputs));
        self.queue.write_buffer(&self.gen.bounds, 0, bytemuck::cast_slice(&[[i32::MAX, i32::MIN]; MAX_BATCH]));
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("generate"), timestamp_writes: self.stamp(0) });
            pass.set_bind_group(0, &self.gen.group, &[]);
            pass.set_pipeline(&self.gen.heights);
            pass.dispatch_workgroups(5, 5, n as u32);
            pass.set_pipeline(&self.gen.finish);
            pass.dispatch_workgroups(5, 5, n as u32);
        }
        let r = &mut self.readbacks[i];
        enc.copy_buffer_to_buffer(&self.gen.bounds, 0, &r.buf, 0, r.buf.size());
        r.slots.extend(requests.iter().map(|q| q.slot));
        r.frame = self.frame_no;
        *r.state.lock().unwrap() = MapState::Waiting;
        Some(i)
    }

    fn write_uniforms(&mut self, frame: &Frame, body: Option<&Body>, eyes: &[Eye]) {
        let mut g = Globals::zeroed();
        g.time = [(frame.time % 1e5) as f32, frame.style.exposure, (self.format.remove_srgb_suffix() == self.format) as u32 as f32, self.variants.haze_per_pixel as u32 as f32];
        g.opts = [MORPH_START, 0.0, self.variants.debug_levels as u32 as f32, 0.0009];
        let s = frame.style;
        g.style = [s.sun_tint.extend(s.saturation).to_array(), [s.strata, s.tree_size, frame.scatter.first().map_or(TREE_RANGE, |d| d.morph_end), 0.0], s.dusk.extend(0.0).to_array(), s.glow.extend(0.0).to_array()];
        g.sun_pos = (-frame.head).as_vec3().extend(0.0).to_array();
        let sun = (-frame.head).normalize();
        let sun_cos = (1.0 - (frame.system.sun_radius / frame.head.length()).powi(2)).sqrt() as f32;
        g.sun = sun.as_vec3().extend(sun_cos).to_array();
        g.up = [0.0, 1.0, 0.0, 0.0];
        if let Some(b) = body {
            let (a, r) = (&b.atmosphere, b.radius());
            let rel = b.position - frame.head;
            let dist = rel.length();
            let up = -rel / dist;
            // Under the sea-level sphere the sky maths has no horizon; stay just above it.
            let alt = (dist - r).max(2.0);
            let sun_b = (-b.position).normalize();
            let flat = sun_b - up * sun_b.dot(up);
            let flat = if flat.length() > 1e-6 { flat.normalize() } else { up.any_orthonormal_vector() };
            let rr = r + alt;
            let top = r + a.thickness as f64;
            g.sun = sun_b.as_vec3().extend(sun_cos).to_array();
            g.planet = rel.as_vec3().extend(r as f32).to_array();
            g.up = up.as_vec3().extend(alt as f32).to_array();
            g.sun_h = flat.as_vec3().extend(a.clouds).to_array();
            let pi = std::f64::consts::PI;
            g.horizon = [
                (pi - (r / rr).asin()) as f32,
                if rr > top { (pi - (top / rr).asin()) as f32 } else { 0.0 },
                frame.arrived,
                1.0,
            ];
            g.rayleigh = (a.rayleigh * s.haze).extend(a.rayleigh_height).to_array();
            g.mie = [a.mie * s.haze, a.mie_height, a.thickness, self.cloud_altitude];
            let tint = a.rayleigh / a.rayleigh.max_element();
            g.ambient = (tint.lerp(s.skylight, 0.5) * s.ambient).extend(0.0).to_array();
            // Eyes adapt when the light fades.
            let dusk = (1.0 - (sun_b.dot(up) as f32 + 0.02) / 0.22).clamp(0.0, 1.0) * (1.0 - alt as f32 / a.thickness).clamp(0.0, 1.0);
            g.time[1] *= 1.0 + 0.8 * dusk;
            if let Some(sea) = b.sea {
                let x = sun_b.any_orthonormal_vector();
                g.sea = [sea as f32, 420.0, 1.0, 1.0];
                // Lets the ground skip pixels that mist hides completely.
                g.style[1][3] = f32::from(!self.variants.under && !self.variants.haze_per_pixel && !self.variants.debug_levels);
                
                g.sun_y = sun_b.cross(x).as_vec3().extend(self.landmarks.shade_range).to_array();
                g.shade = self.landmarks.shade;
                let (piles, end) = self.landmarks.piles(frame.head - b.position, b.radius() + sea);
                g.piles = piles;
                g.sun_x = x.as_vec3().extend(end).to_array();
            }
            let p = &b.palette;
            g.pal = [p.lush, p.dry, p.rock, p.strata, p.sand, p.snow, p.shallow, p.deep].map(|c| c.extend(0.0).to_array());
        }
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        for (i, e) in eyes.iter().enumerate() {
            let v = GpuView { view_proj: e.view.view_proj.to_cols_array(), eye: e.view.offset.extend(0.0).to_array() };
            self.queue.write_buffer(&self.views, i as u64 * VIEW_STRIDE, bytemuck::bytes_of(&v));
        }
        self.scratch_draws.clear();
        self.scratch_draws.extend(frame.draws.iter().take(MAX_DRAWS).map(GpuPatch::new));
        self.stats.patches = self.scratch_draws.len() as u32;
        if !self.scratch_draws.is_empty() {
            self.queue.write_buffer(&self.draws, 0, bytemuck::cast_slice(&self.scratch_draws));
            self.part_draws.clear();
            let mut list: Vec<u32> = Vec::with_capacity(self.scratch_draws.len() * 4);
            for kind in 0..8 {
                let (want, q) = (if kind < 4 { Quarter::Full } else { Quarter::Coarse }, kind % 4);
                let first = list.len() as u32;
                list.extend(frame.draws.iter().take(MAX_DRAWS).enumerate().filter(|(_, d)| d.quarters[q] == want).map(|(i, _)| i as u32));
                if list.len() as u32 > first {
                    self.part_draws.push((kind, first, list.len() as u32));
                }
            }
            self.queue.write_buffer(&self.parts, 0, bytemuck::cast_slice(&list));
        }
    }

    fn write_scatter(&mut self, frame: &Frame, eyes: &[Eye]) {
        self.read_tree_count();
        self.scatter_count = if self.variants.trees { (frame.scatter.len() + frame.groves.len() + frame.near.len()).min(MAX_SCATTER) as u32 } else { 0 };
        if self.scatter_count > 0 {
            let from = frame.scatter.first().map_or(TREE_RANGE, |d| d.morph_end);
            let all = frame.scatter.iter().map(|d| GpuPatch::for_trees(d, 0.0)).chain(frame.groves.iter().map(|d| GpuPatch::for_trees(d, from))).chain(frame.near.iter().map(|d| GpuPatch::for_trees(d, -1.0)));
            let v: Vec<GpuPatch> = all.take(MAX_SCATTER).collect();
            self.queue.write_buffer(&self.scatter, 0, bytemuck::cast_slice(&v));
            self.queue.write_buffer(&self.tree_args, 0, bytemuck::cast_slice(&[TREE_VERTS, 0u32, 0, 0, 6, 0, 0, 0]));
            let mut seen = [0u32; 36];
            for (e, eye) in eyes.iter().enumerate() {
                for (k, p) in eye.view.planes().iter().enumerate() {
                    seen[(e * 4 + k) * 4..][..4].copy_from_slice(&p.to_array().map(f32::to_bits));
                }
            }
            seen[32] = eyes.len() as u32;
            seen[33] = self.scatter_count * TREES_PER_PATCH;
            self.queue.write_buffer(&self.tree_seen, 0, bytemuck::cast_slice(&seen));
        }
    }

    fn read_tree_count(&mut self) {
        for (buf, state) in &self.tree_counts {
            let mut st = state.lock().unwrap();
            if *st == MapState::Done {
                self.tree_count = bytemuck::cast_slice::<u8, u32>(&buf.slice(..).get_mapped_range().expect("mapped"))[1];
                buf.unmap();
                *st = MapState::Idle;
            }
        }
    }

    /// Every body except the active one, farthest first. Ringed bodies come last. Returns (bodies, ringed).
    fn write_bodies(&mut self, frame: &Frame) -> (u32, u32) {
        let mut list: Vec<usize> = (0..frame.system.bodies.len()).filter(|i| Some(*i) != frame.active).take(MAX_BODIES).collect();
        let key = |i: &usize| {
            let b = &frame.system.bodies[*i];
            (b.rings.is_some(), -(b.position - frame.head).length())
        };
        list.sort_by(|a, b| key(a).partial_cmp(&key(b)).unwrap());
        let mut out = [GpuBody::zeroed(); MAX_BODIES];
        for ((o, grid), &i) in out.iter_mut().zip(&mut self.body_grids).zip(&list) {
            *o = GpuBody::new(&frame.system.bodies[i], i as u32, frame.head);
            // A dot needs no more than a few facets.
            *grid = ((o.radius / glam::Vec3::from(o.center).length()).sqrt() * 50.0).clamp(3.0, 32.0) as u32;
            o.grid = *grid;
        }
        if let (Some(i), true) = (frame.active, self.arriving) {
            list.truncate(MAX_BODIES - 1);
            self.body_grids[list.len()] = 24;
            out[list.len()] = GpuBody { grid: 24, cover: 1.0 - frame.arrived, ..GpuBody::new(&frame.system.bodies[i], i as u32, frame.head) };
        }
        self.queue.write_buffer(&self.bodies, 0, bytemuck::cast_slice(&out));
        let ringed = list.iter().filter(|i| frame.system.bodies[**i].rings.is_some()).count();
        (list.len() as u32, ringed as u32)
    }

    fn draw_eye(&mut self, enc: &mut wgpu::CommandEncoder, i: usize, eye: &Eye, body: Option<&Body>, (bodies, ringed): (u32, u32)) {
        let t = self.targets.as_ref().unwrap();
        let (view, resolve) = if self.samples > 1 { (&t.color, Some(eye.target)) } else { (eye.target, None) };
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(STAGES[2 + i]),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: resolve,
                // The sky covers every pixel; multisample data never leaves tile memory.
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: if self.samples > 1 { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store } },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &t.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: self.timing.as_ref().map(|t| wgpu::RenderPassTimestampWrites {
                query_set: &t.set,
                beginning_of_pass_write_index: Some(4 + i as u32 * 2),
                end_of_pass_write_index: Some(5 + i as u32 * 2),
            }),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let s = &mut self.stats;
        pass.set_bind_group(0, &self.frame_bg, &[]);
        pass.set_bind_group(1, &self.view_bg, &[(i as u64 * VIEW_STRIDE) as u32]);
        if body.is_some() && !self.scratch_draws.is_empty() {
            pass.set_pipeline(&self.p.terrain);
            pass.set_bind_group(2, &self.terrain_bg, &[]);
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
            pass.set_vertex_buffer(0, self.parts.slice(..));
            for &(kind, first, end) in &self.part_draws {
                let (start, bare, all) = self.index_ranges[kind];
                let n = if self.variants.skirts { all } else { bare };
                pass.draw_indexed(start..start + n, 0, first..end);
                s.triangles += n / 3 * (end - first);
                s.draw_calls += 1;
            }
        }
        if body.is_some() && self.scatter_count > 0 {
            pass.set_pipeline(&self.p.tree_shade);
            pass.set_bind_group(2, &self.tree_bg, &[]);
            pass.draw_indirect(&self.tree_args, 16);
            pass.set_pipeline(&self.p.tree);
            pass.draw_indirect(&self.tree_args, 0);
            // The count comes back a few frames late.
            s.triangles += self.tree_count * (TREE_VERTS + 6) / 3;
            s.draw_calls += 1;
        }
        let sea = body.is_some_and(|b| b.sea.is_some());
        if sea && self.variants.rocks {
            let l = &self.landmarks;
            pass.set_bind_group(2, &l.bind, &[]);
            pass.set_index_buffer(l.indices.slice(..), wgpu::IndexFormat::Uint16);
            pass.set_pipeline(&self.p.rock);
            for &(v, first, count) in &l.draws {
                let (start, n) = l.versions[v];
                pass.draw_indexed(start..start + n, 0, first..first + count);
                s.triangles += n / 3 * count;
                s.draw_calls += 1;
            }
            pass.set_pipeline(&self.p.plant);
            for &((start, n), i) in &l.plant_draws {
                pass.draw(start..start + n, i..i + 1);
                s.triangles += n / 3;
                s.draw_calls += 1;
            }
        }
        pass.set_pipeline(&self.p.body);
        for b in 0..bodies {
            let n = self.body_grids[b as usize];
            pass.draw(0..6 * n * n * 6, b..b + 1);
            s.triangles += 6 * n * n * 2;
            s.draw_calls += 1;
        }
        pass.set_pipeline(&self.p.sky);
        pass.draw(0..36, 0..1);
        pass.set_pipeline(&self.p.star);
        pass.draw(0..6, 0..STARS);
        s.triangles += STARS * 2;
        s.draw_calls += 2;
        if ringed > 0 {
            pass.set_pipeline(&self.p.ring);
            pass.draw(0..128 * 6, bodies - ringed..bodies);
            s.draw_calls += 1;
        }
        if body.is_some_and(|b| b.atmosphere.clouds > 0.0 && b.kind == Kind::Terrain) {
            pass.set_pipeline(&self.p.cloud);
            pass.draw(0..6 * 48 * 48 * 6, 0..1);
            s.triangles += 6 * 48 * 48 * 2;
            s.draw_calls += 1;
        }
        if sea && self.variants.sea {
            pass.set_pipeline(&self.p.sea);
            pass.set_index_buffer(self.sea_indices.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..self.sea_count, 0, 0..1);
            s.triangles += self.sea_count / 3;
            s.draw_calls += 1;
        }
        if self.card_count > 0 {
            pass.set_pipeline(&self.p.card);
            pass.set_bind_group(2, &self.card_bg, &[]);
            pass.draw(0..6, 0..self.card_count);
            s.triangles += self.card_count * 2;
            s.draw_calls += 1;
        }
        if sea && self.variants.rocks {
            let l = &self.landmarks;
            pass.set_pipeline(&self.p.falls);
            pass.set_bind_group(2, &l.bind, &[]);
            for &((start, n), i) in &l.falls_draws {
                pass.draw(start..start + n, i..i + 1);
                s.triangles += n / 3;
                s.draw_calls += 1;
            }
        }
        if self.arriving {
            pass.set_pipeline(&self.p.body_over);
            pass.draw(0..6 * 24 * 24 * 6, bodies..bodies + 1);
            s.triangles += 6 * 24 * 24 * 2;
            s.draw_calls += 1;
        }
    }

    fn ensure_targets(&mut self, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let make = |format, usage| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("target"),
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: self.samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        self.targets = Some(Targets { size, color: make(self.format, usage), depth: make(DEPTH, usage) });
    }

    /// The patch pool, for tests that compare it with the CPU reference.
    pub fn pool(&self) -> &wgpu::Buffer {
        &self.pool
    }
}

fn map(buf: &wgpu::Buffer, state: &Arc<Mutex<MapState>>) {
    *state.lock().unwrap() = MapState::Waiting;
    let s = state.clone();
    buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        *s.lock().unwrap() = if r.is_ok() { MapState::Done } else { MapState::Waiting };
    });
}

/// A disc of 160 spokes and 88 rings, nearest ring first.
fn sea_indices() -> Vec<u16> {
    let (spokes, rings) = (160u16, 88u16);
    let side = spokes + 1;
    (0..rings)
        .flat_map(|j| (0..spokes).flat_map(move |i| {
            let a = j * side + i;
            [a, a + 1, a + side, a + 1, a + side + 1, a + side]
        }))
        .collect()
}

/// Shared index buffer. Every quarter of the grid has its own range, grid first and then skirts, once with all
/// vertices and once with every second one.
fn grid_indices() -> (Vec<u16>, [(u32, u32, u32); 8]) {
    let (n, half, side) = (GRID as u16, GRID as u16 / 2, SIDE as u16);
    let base = side * side;
    let mut v: Vec<u16> = Vec::new();
    let ranges = std::array::from_fn(|kind| {
        let step = if kind < 4 { 1 } else { 2 };
        let (x0, y0) = ((kind as u16 % 2) * half, (kind as u16 % 4 / 2) * half);
        let start = v.len();
        // Narrow columns keep recently used vertices in the GPU's cache.
        for strip in (x0..x0 + half).step_by(8) {
            for j in (y0..y0 + half).step_by(step) {
                for i in (strip..strip + 8).step_by(step) {
                    let a = j * side + i;
                    let (b, c) = (a + step as u16, a + side * step as u16);
                    let d = c + step as u16;
                    v.extend([a, b, d, a, d, c]);
                }
            }
        }
        let bare = v.len() - start;
        // The two outer edges: along x at the top or bottom, along y on the left or right.
        let (low, left) = (y0 == 0, x0 == 0);
        for (k, from, flip) in [(if low { 0 } else { 1 }, x0, !low), (if left { 2 } else { 3 }, y0, left)] {
            let at = |e: u16| match k {
                0 => e,
                1 => n * side + e,
                2 => e * side,
                _ => e * side + n,
            };
            for e in (from..from + half).step_by(step) {
                let f = e + step as u16;
                let (a, b, sa, sb) = (at(e), at(f), base + k * side + e, base + k * side + f);
                if flip {
                    v.extend([a, b, sb, a, sb, sa]);
                } else {
                    v.extend([a, sb, b, a, sa, sb]);
                }
            }
        }
        (start as u32, bare as u32, (v.len() - start) as u32)
    });
    (v, ranges)
}
