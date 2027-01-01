//! Giant rocks on the GPU: shared models, the ones in view, and their cached shadow maps.
use crate::gpu;
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec4};
use pvu_world::landmark::{self, Landmark, GRID, SIDE};
use pvu_world::system::Body;
use wgpu::BufferUsages as U;

pub const MAX_ROCKS: usize = 256;
/// Points skipped by each version, and up to how many times its own height a rock uses it.
const LODS: [(usize, f64); 4] = [(1, 2.2), (2, 5.0), (4, 12.0), (8, f64::MAX)];
/// Plants and waterfalls disappear beyond this many heights.
const PARTS_RANGE: f64 = 9.0;
/// Half the width of the area each shadow map covers, metres.
const NEAR_SHADE: f64 = 14_000.0;
const WIDE_SHADE: f64 = 110_000.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct Rock {
    foot: [f32; 3],
    height: f32,
    x: [f32; 3],
    model: u32,
    up: [f32; 3],
    morph: f32,
    stride: u32,
    sway: f32,
    _pad: [f32; 2],
}

pub struct Landmarks {
    rocks: wgpu::Buffer,
    shadow_rocks: wgpu::Buffer,
    pub bind: wgpu::BindGroup,
    pub shadow_bind: wgpu::BindGroup,
    pub indices: wgpu::Buffer,
    /// First index and count of each version.
    pub versions: [(u32, u32); 4],
    plants: Vec<(u32, u32)>,
    falls: Vec<(u32, u32)>,
    reach: Vec<f64>,
    places: Vec<Landmark>,
    near: Vec<(usize, f64, Rock)>,
    list: Vec<Rock>,
    /// Draws of this frame: version, first rock, count.
    pub draws: Vec<(usize, u32, u32)>,
    /// Vertex range and rock index.
    pub plant_draws: Vec<((u32, u32), u32)>,
    pub falls_draws: Vec<((u32, u32), u32)>,
    shade_key: [Option<[i64; 3]>; 2],
    pub shade: [[f32; 4]; 2],
    /// Shadows end this far from the head, measured across the sunlight.
    pub shade_range: f32,
    /// Shadow maps to redraw this frame: map and range of rocks.
    pub shade_draws: Vec<(usize, u32, u32)>,
}

impl Landmarks {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, layout: &wgpu::BindGroupLayout, seed: u64) -> Self {
        let models = landmark::models(seed);
        let points: Vec<_> = models.iter().flat_map(|m| m.verts.iter().copied()).collect();
        let (mut parts, mut plants, mut falls) = (Vec::new(), Vec::new(), Vec::new());
        for m in &models {
            for (list, out) in [(&m.plants, &mut plants), (&m.falls, &mut falls)] {
                out.push((parts.len() as u32, list.len() as u32));
                parts.extend_from_slice(list);
            }
        }
        let fill = |label, data: &[u8], usage| {
            let b = gpu::buffer(device, label, data.len() as u64, usage | U::COPY_DST);
            queue.write_buffer(&b, 0, data);
            b
        };
        let point_buf = fill("landmark models", bytemuck::cast_slice(&points), U::STORAGE);
        let part_buf = fill("landmark parts", bytemuck::cast_slice(&parts), U::STORAGE);
        let mut index = Vec::<u16>::new();
        let versions = LODS.map(|(s, _)| {
            let first = index.len() as u32;
            for j in (0..GRID).step_by(s) {
                for i in (0..GRID).step_by(s) {
                    let v = |i: usize, j: usize| (j * SIDE + i) as u16;
                    index.extend([v(i, j), v(i, j + s), v(i + s, j + s), v(i, j), v(i + s, j + s), v(i + s, j)]);
                }
            }
            (first, index.len() as u32 - first)
        });
        let indices = fill("landmark indices", bytemuck::cast_slice(&index), U::INDEX);
        let size = (MAX_ROCKS * size_of::<Rock>()) as u64;
        let rocks = gpu::buffer(device, "landmarks", size, U::STORAGE | U::COPY_DST);
        let shadow_rocks = gpu::buffer(device, "landmark casters", size * 2, U::STORAGE | U::COPY_DST);
        let group = |r: &wgpu::Buffer| gpu::group(device, "landmarks", layout, &[r.as_entire_binding(), point_buf.as_entire_binding(), part_buf.as_entire_binding()]);
        Self {
            bind: group(&rocks),
            shadow_bind: group(&shadow_rocks),
            rocks,
            shadow_rocks,
            indices,
            versions,
            plants,
            falls,
            reach: models.iter().map(|m| (m.reach as f64).hypot(0.55)).collect(),
            places: Vec::new(),
            near: Vec::with_capacity(MAX_ROCKS),
            list: Vec::with_capacity(MAX_ROCKS),
            draws: Vec::new(),
            plant_draws: Vec::new(),
            falls_draws: Vec::new(),
            shade_key: [None; 2],
            shade: [[0.0; 4]; 2],
            shade_range: 0.0,
            shade_draws: Vec::new(),
        }
    }

    pub fn set_planet(&mut self, b: &Body) {
        self.places = landmark::place(b);
        self.shade_key = [None; 2];
    }

    /// The groups nearest to the head, with the size of the cloud bank around each.
    pub fn piles(&self, head: DVec3, sea_level: f64) -> ([[f32; 4]; 8], f32) {
        let mut near: Vec<_> = self.places.iter().filter(|l| l.leader).map(|l| (l.dir * sea_level - head, l.height * 0.62)).collect();
        near.sort_unstable_by(|a, b| a.0.length_squared().total_cmp(&b.0.length_squared()));
        // Only eight fit. The distance of the ninth tells the shader where they have to be flat.
        let end = near.get(8).map_or(1e9, |n| n.0.length()) as f32;
        (std::array::from_fn(|i| near.get(i).map_or([0.0; 4], |(p, h)| p.as_vec3().extend(*h as f32).to_array())), end)
    }

    fn rock(l: &Landmark, radius: f64, from: DVec3) -> Rock {
        Rock {
            foot: (l.dir * (radius + l.foot) - from).as_vec3().to_array(),
            height: l.height as f32,
            x: l.lean.as_vec3().to_array(),
            model: l.model,
            up: l.dir.as_vec3().to_array(),
            morph: 0.0,
            stride: 1,
            sway: 0.0,
            _pad: [0.0; 2],
        }
    }

    /// Picks what this frame shows. `head` is relative to the planet centre; `sun` and the two axes are unit vectors.
    pub fn update(&mut self, queue: &wgpu::Queue, head: DVec3, radius: f64, sun: [DVec3; 3], views: &[[Vec4; 4]]) {
        self.draws.clear();
        self.plant_draws.clear();
        self.falls_draws.clear();
        self.shade_draws.clear();
        self.near.clear();
        self.list.clear();
        if self.places.is_empty() {
            return;
        }
        let horizon = |r: f64| (radius / r.max(radius)).acos();
        let (r, dir) = (head.length(), head.normalize());
        for l in &self.places {
            let foot = l.dir * (radius + l.foot) - head;
            let mid = foot + l.dir * l.height * 0.5;
            let (dist, size) = (mid.length(), l.height * self.reach[l.model as usize]);
            if l.dir.dot(dir) < (horizon(r) + horizon(radius + l.foot + l.height) + 0.01).min(3.1).cos() || l.height / dist < 0.0015 {
                continue;
            }
            let c = mid.as_vec3().extend(1.0);
            if !views.iter().any(|v| v.iter().all(|p| p.dot(c) > -size as f32)) {
                continue;
            }
            let d = (dist - size).max(0.0) / l.height;
            let v = LODS.iter().position(|(_, far)| d < *far).unwrap();
            let morph = if v < 3 { ((d / LODS[v].1 - 0.75) / 0.25).clamp(0.0, 1.0) as f32 } else { 0.0 };
            self.near.push((v, dist, Rock { morph, stride: LODS[v].0 as u32, ..Self::rock(l, radius, head) }));
        }
        self.near.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
        self.near.truncate(MAX_ROCKS);
        self.near.sort_by_key(|a| a.0);
        for (i, (v, dist, rock)) in self.near.iter().enumerate() {
            match self.draws.last_mut() {
                Some(d) if d.0 == *v => d.2 += 1,
                _ => self.draws.push((*v, i as u32, 1)),
            }
            if *dist < rock.height as f64 * PARTS_RANGE {
                let m = rock.model as usize;
                self.plant_draws.push((self.plants[m], i as u32));
                if self.falls[m].1 > 0 {
                    self.falls_draws.push((self.falls[m], i as u32));
                }
            }
            self.list.push(*rock);
        }
        if !self.list.is_empty() {
            queue.write_buffer(&self.rocks, 0, bytemuck::cast_slice(&self.list));
        }
        self.update_shade(queue, head, radius, sun);
    }

    /// The sun and the rocks stand still, so a shadow map lasts until the head has moved well across it.
    fn update_shade(&mut self, queue: &wgpu::Queue, head: DVec3, radius: f64, sun: [DVec3; 3]) {
        let high = head.length() - radius;
        let wide = WIDE_SHADE * if high > 60_000.0 { 2.0 } else { 1.0 };
        let t = ((high - 60_000.0) / 60_000.0).clamp(0.0, 1.0);
        self.shade_range = (WIDE_SHADE * 0.9 * (1.0 + t)) as f32;
        for (map, half) in [NEAR_SHADE, wide].into_iter().enumerate() {
            let step = half / 6.0;
            let at = sun.map(|a| head.dot(a));
            let cell = at.map(|x| (x / step).round() as i64);
            let center: [f64; 3] = cell.map(|c| c as f64 * step);
            self.shade[map] = [(1.0 / half) as f32, (at[1] - center[1]) as f32, (at[2] - center[2]) as f32, (at[0] - center[0]) as f32];
            let key = Some([cell[0] * 4 + (wide > WIDE_SHADE) as i64, cell[1], cell[2]]);
            if self.shade_key[map] == key {
                continue;
            }
            self.shade_key[map] = key;
            let from = sun[0] * center[0] + sun[1] * center[1] + sun[2] * center[2];
            self.list.clear();
            for l in &self.places {
                let p = l.dir * (radius + l.foot + l.height * 0.5) - from;
                let size = l.height * self.reach[l.model as usize];
                // Only rocks on the day side whose shadow falls into the map.
                if p.dot(sun[1]).abs() < half + size && p.dot(sun[2]).abs() < half + size && l.dir.dot(sun[0]) > -0.3 && self.list.len() < MAX_ROCKS {
                    self.list.push(Rock { sway: half as f32, ..Self::rock(l, radius, from) });
                }
            }
            let first = map * MAX_ROCKS;
            if !self.list.is_empty() {
                queue.write_buffer(&self.shadow_rocks, (first * size_of::<Rock>()) as u64, bytemuck::cast_slice(&self.list));
            }
            self.shade_draws.push((map, first as u32, self.list.len() as u32));
        }
    }
}
