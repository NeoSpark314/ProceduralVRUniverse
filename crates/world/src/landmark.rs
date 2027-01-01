//! Giant landmark rocks with overhangs: a few generated models, placed in clusters over a planet.
//! A model is one 64 x 64 sheet wrapped around key rings, so coarser versions are every 2nd, 4th
//! or 8th point of the same sheet and the corners of the rock survive in all of them.
use crate::system::{fibonacci, Body, Rng};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec2, Vec3};

pub const GRID: usize = 64;
pub const SIDE: usize = GRID + 1;
pub const MODEL_VERTS: usize = SIDE * SIDE;
pub const MODELS: usize = 16;
/// Corners around the rock, and rings from foot to top centre. Both times 8 steps make 64.
const CORNERS: usize = 8;
const RINGS: usize = 9;
/// Steps along a face: dense near the corners, so edges stay crisp. Every 2nd, 4th and 8th one fits too.
const STEPS: [f32; 9] = [0.0, 0.035, 0.15, 0.32, 0.5, 0.68, 0.85, 0.965, 1.0];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default)]
pub struct ModelVertex {
    /// Height 1, foot at y = 0. Overhangs lean towards +x.
    pub pos: [f32; 3],
    /// Octahedral.
    pub normal: u32,
    /// Share of the sky that reaches this point.
    pub open: f32,
    pub _pad: [f32; 3],
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u32)]
pub enum Part {
    Plate = 0,
    Stalk = 1,
    Falls = 2,
    Pool = 3,
    PoolRim = 4,
}

/// Plants and waterfalls: plain triangles.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default)]
pub struct PartVertex {
    pub pos: [f32; 3],
    pub normal: u32,
    /// Across and along.
    pub uv: [f32; 2],
    pub part: u32,
    /// Share of the sky that reaches this point.
    pub open: f32,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub verts: Vec<ModelVertex>,
    pub plants: Vec<PartVertex>,
    pub falls: Vec<PartVertex>,
    /// Farthest point from the vertical axis.
    pub reach: f32,
    rings: [[Vec3; CORNERS]; RINGS],
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    /// A leader that carries an overhanging slab.
    Anvil,
    /// A slim tower with a stepped shoulder.
    Tower,
    /// A broad stump with terraces.
    Stump,
    /// A rock with a great hall inside, open towards +x. Its rings run along the x axis: over the
    /// outside from the back to the front, through the mouth and along the walls of the hall.
    Cave,
}
fn shape_of(model: usize) -> Shape {
    [Shape::Anvil, Shape::Tower, Shape::Stump, Shape::Cave][model % 4]
}

/// One ring: height, size, extra reach on the overhanging side, shift, and how far the overhanging side is raised.
struct Ring(f32, f32, f32, f32, f32);

/// Height of the cave floor in its model, and how far inside the mouth is.
pub const CAVE_FLOOR: f32 = 0.55;
const CAVE_DEPTH: f32 = 0.28;

fn cave_rings(r: &mut Rng) -> [[Vec3; CORNERS]; RINGS] {
    let mut f = |a: f64, b: f64| r.range(a, b) as f32;
    let fl = CAVE_FLOOR;
    let outer = [(0.0, 0.52), (0.52, 0.41), (0.86, 0.33), (1.05, 0.13), (0.99, -0.14), (0.84, -0.31), (0.55, -0.40), (0.0, -0.50)];
    let mouth = [(fl, 0.14), (fl + 0.07, 0.195), (fl + 0.16, 0.16), (fl + 0.235, 0.06), (fl + 0.225, -0.07), (fl + 0.15, -0.165), (fl + 0.06, -0.19), (fl, -0.13)];
    // Distance along the axis, size, and whether the outline is that of the hall.
    let rows = [(-1.0, 0.0, false), (-0.96, 0.96, false), (0.0, 1.06, false), (0.84, 1.0, false), (1.0, 0.90, false), (1.03, 1.0, true), (0.55, 1.30, true), (-0.35, 1.20, true), (-0.62, 0.0, true)];
    rows.map(|(x, size, hall)| {
        std::array::from_fn(|k| {
            let (y, z) = if hall { mouth[k] } else { outer[k] };
            let (my, rough) = if hall { (fl, 0.013) } else { (0.45, 0.020) };
            let floor = hall && (k == 0 || k == 7);
            let wobble = if size == 0.0 { [0.0; 3] } else { [f(-rough, rough), if floor { 0.0 } else { f(-rough, rough) }, f(-rough, rough)] };
            let mid = if hall { 0.06 } else { 0.0 };
            Vec3::new(x * CAVE_DEPTH + wobble[0], my + (y - my) * size + if size == 0.0 { mid } else { 0.0 } + wobble[1], z * size + wobble[2])
        })
    })
}

fn key_rings(shape: Shape, r: &mut Rng) -> [[Vec3; CORNERS]; RINGS] {
    if shape == Shape::Cave {
        return cave_rings(r);
    }
    let mut f = |a: f64, b: f64| r.range(a, b) as f32;
    let (half, flat, rows) = match shape {
        Shape::Anvil => {
            let (out, lean, neck) = (f(0.75, 1.15), f(0.05, 0.22), f(0.70, 0.84));
            let rows = [
                Ring(0.0, 1.30, 0.0, 0.0, 0.0),
                Ring(0.30, 1.08, 0.0, lean * 0.2, 0.0),
                Ring(0.58, 0.92, 0.05, lean * 0.5, 0.0),
                Ring(0.74, 0.90 * neck / 0.77, 0.18, lean * 0.7, 0.0),
                Ring(0.85, 0.95, 0.45, lean * 0.85, 0.01),
                Ring(0.905, 1.06, out, lean, 0.022),
                Ring(0.975, 1.10, out + 0.06, lean, 0.030),
                Ring(0.985, 1.04, out, lean, 0.030),
                Ring(0.982, 0.0, 0.0, lean + out * 0.3, 0.0),
            ];
            (f(0.125, 0.15), f(0.62, 0.8), rows)
        }
        Shape::Tower => {
            let (s, lean, cut) = (f(0.52, 0.66), f(-0.15, 0.3), f(0.52, 0.70));
            let rows = [
                Ring(0.0, 1.35, 0.0, 0.0, 0.0),
                Ring(0.25, 1.12, 0.0, lean * 0.2, 0.0),
                Ring(cut, 0.90, 0.0, lean * 0.55, 0.0),
                Ring(cut + 0.012, 0.78, 0.0, lean * 0.6 - 0.05, 0.0),
                Ring(0.86, s + 0.06, 0.0, lean * 0.85, 0.0),
                Ring(0.868, s - 0.02, 0.0, lean * 0.85, 0.0),
                Ring(0.99, s - 0.06, 0.0, lean, 0.006),
                Ring(1.0, s - 0.12, 0.0, lean, 0.006),
                Ring(1.0, 0.0, 0.0, lean, 0.0),
            ];
            (f(0.11, 0.145), f(0.7, 0.95), rows)
        }
        Shape::Stump => {
            let (a, b) = (f(0.45, 0.58), f(0.74, 0.84));
            let rows = [
                Ring(0.0, 1.28, 0.0, 0.0, 0.0),
                Ring(a, 1.05, 0.0, 0.0, 0.0),
                Ring(a + 0.02, 0.88, 0.0, -0.06, 0.0),
                Ring(b, 0.80, 0.0, -0.08, 0.0),
                Ring(b + 0.02, 0.64, 0.05, -0.12, 0.0),
                Ring(0.95, 0.60, 0.05, -0.14, 0.01),
                Ring(0.985, 0.57, 0.05, -0.14, 0.015),
                Ring(1.0, 0.50, 0.05, -0.14, 0.015),
                Ring(1.0, 0.0, 0.0, -0.14, 0.0),
            ];
            (f(0.22, 0.28), f(0.75, 1.0), rows)
        }
        Shape::Cave => unreachable!(),
    };
    // An uneven outline: two or three long faces and some short ones.
    let mut angle = 0.0;
    let gaps: [f32; CORNERS] = std::array::from_fn(|i| if i % 3 == 0 { f(1.3, 1.9) } else { f(0.45, 1.0) });
    let sum: f32 = gaps.iter().sum();
    let outline: [Vec2; CORNERS] = std::array::from_fn(|i| {
        let a = angle / sum * std::f32::consts::TAU;
        angle += gaps[i];
        Vec2::new(a.cos(), a.sin() * flat) * f(0.88, 1.10)
    });
    let chips: [f32; CORNERS] = std::array::from_fn(|_| if f(0.0, 1.0) < 0.35 { f(0.015, 0.045) } else { 0.0 });
    let widest = outline.iter().map(|c| c.x).fold(0.0, f32::max);
    rows.map(|Ring(y, size, out, shift, raise)| {
        // Every ring wanders a little, so no face is perfectly straight from foot to top.
        let (dx, dz) = (f(-0.05, 0.05), f(-0.05, 0.05));
        std::array::from_fn(|k| {
            let c = outline[k];
            let side = (c.x / widest).max(0.0);
            let x = c.x * size + side * out + shift + dx * size.min(1.0);
            // Some corners of the top have broken off.
            let y = y - if (0.95..1.0).contains(&y) { chips[k] } else { 0.0 };
            Vec3::new(x * half, y + raise * side + if y > 0.0 && y < 0.9 { f(-0.012, 0.012) } else { 0.0 }, (c.y * size + dz * size.min(1.0)) * half)
        })
    })
}

impl Model {
    fn at(rings: &[[Vec3; CORNERS]; RINGS], i: usize, j: usize) -> Vec3 {
        let (k, s) = (i / 8 % CORNERS, STEPS[i % 8]);
        let ring = |r: usize| rings[r][k].lerp(rings[r][(k + 1) % CORNERS], s);
        if j == GRID { ring(RINGS - 1) } else { ring(j / 8).lerp(ring(j / 8 + 1), STEPS[j % 8]) }
    }

    pub fn new(seed: u64, index: usize) -> Self {
        let mut r = Rng::new(seed ^ (index as u64 * 0x51ED));
        let shape = shape_of(index);
        let rings = key_rings(shape, &mut r);
        let mut pos = vec![Vec3::ZERO; MODEL_VERTS];
        // Deep vertical cracks: on a few faces, a strip of the sheet moves inwards.
        let cracks: Vec<(usize, usize, usize, f32)> = (0..3)
            .map(|_| ((r.u64() as usize % CORNERS) * 8 + 2 + r.u64() as usize % 4, r.u64() as usize % 30, 14 + r.u64() as usize % 26, r.range(0.018, 0.034) as f32))
            .collect();
        for j in 0..SIDE {
            for i in 0..SIDE {
                let mut p = Self::at(&rings, i, j);
                if shape == Shape::Cave {
                    // Broken walls: blocks of the sheet move in and out, the floor of the hall stays level.
                    let col = i % GRID / 4;
                    if (10..30).contains(&j) || ((38..60).contains(&j) && (1..14).contains(&col)) {
                        let h = crate::noise::hash([col as i32, (j / 4) as i32, index as i32].into());
                        p += Vec3::new((h & 255) as f32 - 128.0, ((h >> 8) & 255) as f32 - 128.0, ((h >> 16) & 255) as f32 - 128.0) * (if j > 36 { 0.030 } else { 0.022 } / 255.0);
                    }
                } else if j > 0 && j < 50 {
                    // Layers stand out or back by a few percent of the width.
                    let step = crate::noise::hash([(j / 2) as i32, (i % GRID / 16) as i32, index as i32 + 77].into()) as f32 / u32::MAX as f32;
                    p *= Vec3::new(1.0 + (step - 0.5) * 0.10, 1.0, 1.0 + (step - 0.5) * 0.10);
                    let axis = (0..CORNERS).map(|k| rings[(j / 8).min(RINGS - 2)][k]).sum::<Vec3>() / CORNERS as f32;
                    for &(col, from, rows, depth) in &cracks {
                        if i % GRID == col && (from..from + rows).contains(&j) {
                            let inward = ((axis - p) * Vec3::new(1.0, 0.0, 1.0)).normalize_or_zero();
                            p += inward * depth;
                        }
                    }
                }
                pos[j * SIDE + i] = p;
            }
        }
        // Normals from the faces around each point, weighted by area.
        let mut normal = vec![Vec3::ZERO; MODEL_VERTS];
        for j in 0..GRID {
            for i in 0..GRID {
                let q = [j * SIDE + i, j * SIDE + i + 1, (j + 1) * SIDE + i, (j + 1) * SIDE + i + 1];
                let n = (pos[q[2]] - pos[q[1]]).cross(pos[q[3]] - pos[q[0]]);
                q.iter().for_each(|&k| normal[k] += n);
            }
        }
        for j in 0..SIDE {
            let n = normal[j * SIDE] + normal[j * SIDE + GRID];
            (normal[j * SIDE], normal[j * SIDE + GRID]) = (n, n);
        }
        let verts: Vec<ModelVertex> = (0..MODEL_VERTS)
            .map(|k| {
                let n = if k >= GRID * SIDE && shape != Shape::Cave { Vec3::Y } else { normal[k].normalize_or(Vec3::Y) };
                let j = k / SIDE;
                // Darker under the slab and in cracks.
                let under = if shape == Shape::Anvil && (26..41).contains(&j) { 0.45 * (1.0 - ((j as f32 - 38.0) / 12.0).abs()).max(0.0) * (0.5 + 0.5 * n.x).max(0.3) } else { 0.0 };
                let mut open = (0.5 + 0.5 * n.y).max(0.0) * 0.5 + 0.5 - under;
                if shape == Shape::Cave && j >= 38 {
                    // Only the mouth lights the hall; walls that face it get more.
                    let depth = (1.0 - pos[k].x / CAVE_DEPTH).max(0.0);
                    open = (0.62 * (-depth * 2.4).exp() + 0.05) * (0.75 + 0.5 * n.x + 0.3 * n.y).max(0.3);
                }
                ModelVertex { pos: pos[k].to_array(), normal: crate::terrain::oct_encode(n), open: open.clamp(0.03, 1.0), _pad: [0.0; 3] }
            })
            .collect();
        let reach = pos.iter().map(|p| Vec2::new(p.x, p.z).length()).fold(0.0, f32::max);
        let mut plants = Vec::new();
        for cluster in 0..[3, 2, 3, 0][index % 4] {
            // On a side wall, or on the rim of the top.
            let (i, rim) = (r.u64() as usize % GRID, cluster == 0);
            let j = if rim { 52 } else { 14 + r.u64() as usize % 26 };
            let p = pos[j * SIDE + i];
            let out = if rim { Vec3::Y } else { (crate::terrain::oct_decode(verts[j * SIDE + i].normal) * Vec3::new(1.0, 0.0, 1.0)).normalize_or(Vec3::X) };
            let size = r.range(0.020, 0.032) as f32;
            for k in 0..3 + r.u64() as usize % 5 {
                let s = size * [1.0, 0.55, 0.75, 0.40, 0.62, 0.35, 0.48][k] * r.range(0.85, 1.15) as f32;
                // Neighbours sit on the same wall, a little aside and above or below; on the rim they stand side by side.
                let (ni, nj) = ((i + [0, 1, GRID - 1, 2, GRID - 2, 1, 0][k]) % GRID, if rim { j } else { j.saturating_sub([0, 1, 2, 3, 1, 4, 5][k]).max(6) });
                let p = if k == 0 { p } else { pos[nj * SIDE + ni] };
                let base = p + if rim { Vec3::ZERO } else { -out * s * 0.2 };
                let hub = if rim { base + Vec3::Y * s * 0.9 } else { base + out * s * 0.75 + Vec3::Y * s * 0.25 };
                plate(&mut plants, base, hub, s);
            }
        }
        let mut falls = Vec::new();
        if shape == Shape::Anvil {
            // From the lip of the slab, straight down.
            let lip = (0..GRID).map(|i| pos[48 * SIDE + i]).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
            ribbon(&mut falls, lip + Vec3::new(0.004, 0.004, 0.0), 0.030, 0.05);
        } else if shape == Shape::Stump {
            let lip = (0..GRID).map(|i| pos[8 * SIDE + i]).max_by(|a, b| a.z.total_cmp(&b.z)).unwrap();
            ribbon(&mut falls, lip + Vec3::new(0.0, 0.004, 0.006), 0.028, 0.10);
        }
        if shape == Shape::Cave {
            // Terraced pools along one wall; each spills towards the mouth.
            let fl = CAVE_FLOOR;
            for (x, z, size, lift) in [(-0.07, 0.085, 0.060, 0.032), (0.00, 0.115, 0.052, 0.024), (0.045, 0.070, 0.050, 0.016), (0.105, 0.095, 0.055, 0.009), (0.165, 0.060, 0.048, 0.004)] {
                pool(&mut plants, Vec3::new(x, fl, z), size, lift, r.range(0.0, 6.0) as f32);
            }
            ribbon(&mut falls, Vec3::new(CAVE_DEPTH * 1.03 + 0.004, fl + 0.003, 0.045), 0.012, 0.06);
        }
        Self { verts, plants, falls, reach, rings }
    }

    /// Is a point in model space inside the rock? Used for collision.
    pub fn contains(&self, p: Vec3, margin: f32) -> bool {
        // The cave is its outside minus its hall, and its rings run along x instead of y.
        if (self.rings[0][0] - self.rings[0][1]).length() < 1e-6 {
            let turned = |q: Vec3| Vec3::new(-q.y, q.x, q.z);
            let ring = |r: usize| self.rings[r].map(turned);
            let (out, hall) = ([1, 2, 3, 4].map(ring), [7, 6, 5].map(ring));
            let q = turned(p);
            return within(&out, q, margin) && !(within(&hall, q, -margin) || (q.y > CAVE_DEPTH && within(&hall[2..], q, -margin)));
        }
        within(&self.rings[..RINGS - 1], p, margin)
    }
}

/// Is a point between a stack of rings? A negative margin asks for a distance to the walls.
fn within(rings: &[[Vec3; CORNERS]], p: Vec3, margin: f32) -> bool {
    // The rings are almost level, so the outline at a height is a blend of the two around it.
    let level = |r: usize| rings[r].iter().map(|c| c.y).sum::<f32>() / CORNERS as f32;
    let last = rings.len() - 1;
    if last > 0 && (p.y > level(last) + margin + 0.02 || p.y < level(0) - margin.max(0.0) - 0.02) {
        return false;
    }
    let r = (0..last).rev().find(|&r| level(r) <= p.y).unwrap_or(0);
    let up = (r + 1).min(last);
    let t = ((p.y - level(r)) / (level(up) - level(r)).max(1e-4)).clamp(0.0, 1.0);
    let c: [Vec2; CORNERS] = std::array::from_fn(|k| {
        let q = rings[r][k].lerp(rings[up][k], t);
        Vec2::new(q.x, q.z)
    });
    let mut inside = false;
    let (q, mut near) = (Vec2::new(p.x, p.z), f32::MAX);
    for k in 0..CORNERS {
        let (a, b) = (c[k], c[(k + 1) % CORNERS]);
        if (a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        let e = b - a;
        near = near.min((q - a - e * ((q - a).dot(e) / e.length_squared()).clamp(0.0, 1.0)).length());
    }
    if margin >= 0.0 { inside || near < margin } else { inside && near > -margin }
}

/// A plant like a shelf fungus: a shallow funnel on a tapering stalk.
fn plate(out: &mut Vec<PartVertex>, base: Vec3, hub: Vec3, size: f32) {
    const N: usize = 20;
    let up = (hub - base).normalize().lerp(Vec3::Y, 0.8).normalize();
    let x = up.any_orthonormal_vector();
    let z = up.cross(x);
    let ring = |k: usize, r: f32, lift: f32| {
        let a = k as f32 / N as f32 * std::f32::consts::TAU;
        hub + (x * a.cos() + z * a.sin()) * r * (1.0 + 0.08 * (a * 3.0).sin() + 0.05 * (a * 7.0).sin()) + up * lift
    };
    let mut tri = |p: [Vec3; 3], n: Vec3, v: [f32; 3], part: Part| {
        for k in 0..3 {
            out.push(PartVertex { pos: p[k].to_array(), normal: crate::terrain::oct_encode(n), uv: [0.0, v[k]], part: part as u32, open: 1.0 });
        }
    };
    for k in 0..N {
        let (a, b) = (ring(k, size, size * 0.14), ring(k + 1, size, size * 0.14));
        let n = (up + ((a + b) * 0.5 - hub).normalize() * -0.15).normalize();
        tri([hub, b, a], n, [0.0, 1.0, 1.0], Part::Plate);
        let low = base.lerp(hub, 0.02);
        let side = ((a + b) * 0.5 - hub).normalize();
        tri([low, a, b], (side * 0.5 - up * 0.8).normalize(), [0.0, 1.0, 1.0], Part::Stalk);
    }
}

/// A pool with a raised rim, standing on the floor.
fn pool(out: &mut Vec<PartVertex>, mid: Vec3, size: f32, lift: f32, turn: f32) {
    const N: usize = 20;
    let edge = |k: usize, r: f32, y: f32| {
        let a = k as f32 / N as f32 * std::f32::consts::TAU;
        let wave = 1.0 + 0.13 * (a * 2.0 + turn).sin() + 0.08 * (a * 5.0 + turn * 3.0).sin();
        mid + Vec3::new(a.cos(), 0.0, a.sin()) * size * wave * r + Vec3::Y * y
    };
    let open = 0.10 + 0.5 * ((mid.x / CAVE_DEPTH).max(0.0)).powi(2);
    let mut quad = |p: [Vec3; 4], n: Vec3, v: [f32; 2], part: Part| {
        for (q, v) in [(p[0], v[0]), (p[2], v[1]), (p[1], v[0]), (p[1], v[0]), (p[2], v[1]), (p[3], v[1])] {
            out.push(PartVertex { pos: q.to_array(), normal: crate::terrain::oct_encode(n), uv: [q.x * 9.0, v], part: part as u32, open });
        }
    };
    for k in 0..N {
        let side = (edge(k, 1.0, 0.0) + edge(k + 1, 1.0, 0.0) - mid * 2.0).normalize();
        quad([mid + Vec3::Y * lift, mid + Vec3::Y * lift, edge(k, 0.93, lift), edge(k + 1, 0.93, lift)], Vec3::Y, [0.0, 1.0], Part::Pool);
        quad([edge(k, 0.93, lift), edge(k + 1, 0.93, lift), edge(k, 0.96, lift + 0.0022), edge(k + 1, 0.96, lift + 0.0022)], -side, [0.0, 1.0], Part::PoolRim);
        quad([edge(k, 0.96, lift + 0.0022), edge(k + 1, 0.96, lift + 0.0022), edge(k, 1.0, lift + 0.0018), edge(k + 1, 1.0, lift + 0.0018)], Vec3::Y, [0.0, 1.0], Part::PoolRim);
        quad([edge(k, 1.0, lift + 0.0018), edge(k + 1, 1.0, lift + 0.0018), edge(k, 1.05, -0.003), edge(k + 1, 1.05, -0.003)], side, [1.0, 0.0], Part::PoolRim);
    }
}

/// A falling sheet of water, bent outwards a little at the top. Two crossed strips, so it has width from every side.
fn ribbon(out: &mut Vec<PartVertex>, lip: Vec3, half: f32, spread: f32) {
    const N: usize = 10;
    for cross in 0..2 {
        let wide = if cross == 0 { Vec3::Z } else { Vec3::X };
        let row = |k: usize| {
            let t = k as f32 / N as f32;
            let c = lip + Vec3::new(0.012 * (1.0 - (-t * 9.0).exp()), -lip.y * t, 0.0);
            let w = half * (0.75 + spread * 12.0 * t) * if cross == 0 { 1.0 } else { 0.6 };
            (c - wide * w, c + wide * w, t)
        };
        for k in 0..N {
            let ((a, b, s), (c, d, t)) = (row(k), row(k + 1));
            for (p, u, v) in [(a, 0.0, s), (c, 0.0, t), (b, 1.0, s), (b, 1.0, s), (c, 0.0, t), (d, 1.0, t)] {
                out.push(PartVertex { pos: p.to_array(), normal: crate::terrain::oct_encode(Vec3::Y), uv: [u, v], part: Part::Falls as u32, open: 1.0 });
            }
        }
    }
}

pub fn models(seed: u64) -> Vec<Model> {
    (0..MODELS).map(|i| Model::new(seed, i)).collect()
}

/// One rock standing on a planet.
#[derive(Clone, Copy, Debug)]
pub struct Landmark {
    /// Direction from the planet centre.
    pub dir: DVec3,
    /// Foot, metres above sea level. Lies in the ground.
    pub foot: f64,
    /// Where the overhang points.
    pub lean: DVec3,
    pub height: f64,
    pub model: u32,
    /// Tallest of its cluster.
    pub leader: bool,
}

/// Clusters of two to five, with wide gaps between them.
pub fn place(b: &Body) -> Vec<Landmark> {
    let mut out = Vec::new();
    let Some(sea) = b.sea else { return out };
    let mut r = Rng::new(b.seed ^ 0x9111A5);
    let n = (4.0 * std::f64::consts::PI * (b.radius() / 42_000.0).powi(2)) as u32;
    for i in 0..n {
        let mid = fibonacci(i, n);
        let east = mid.any_orthonormal_vector();
        let north = mid.cross(east);
        let (jx, jy, turn, count) = (r.range(-0.25, 0.25), r.range(-0.25, 0.25), r.f() * std::f64::consts::TAU, 3 + r.u64() % 3);
        let at = (mid + (east * jx + north * jy) * (42_000.0 / b.radius())).normalize();
        let leader = r.range(6_000.0, 8_000.0);
        // More than half of the sites stay empty, so groups stand alone in wide gaps.
        let empty = r.f() < 0.55;
        for k in 0..count {
            let (model, height, mut dist) = if k == 0 {
                (4 * (r.u64() % 4) as u32, leader, 0.0)
            } else {
                let m = [1u32, 2, 1, 2][(k as usize - 1) % 4] + 4 * (r.u64() % 4) as u32;
                let h = if m % 4 == 1 { r.range(0.5, 0.82) } else { r.range(0.36, 0.52) };
                (m, leader * h, r.range(0.24, 0.40) * leader)
            };
            // The last one of a big group is an outpost.
            if k > 2 && k == count - 1 {
                dist = r.range(0.9, 1.25) * leader;
            }
            let a = turn + 1.2 + k as f64 * 1.7 + r.range(-0.3, 0.3);
            let (x, y) = (at.any_orthonormal_vector(), at.cross(at.any_orthonormal_vector()));
            let dir = (at * b.radius() + (x * a.cos() + y * a.sin()) * dist).normalize();
            let l = turn + r.range(-0.9, 0.9);
            let lean = (x * l.cos() + y * l.sin()).reject_from(dir).normalize();
            let ground = b.ground(dir);
            // Rocks whose ground rises out of the clouds would look too short.
            if ground < sea && !empty {
                out.push(Landmark { dir, foot: ground.min(sea - 900.0) - 250.0, lean, height, model, leader: k == 0 });
            }
        }
        // Every second cluster has a rock with a cave whose mouth looks at the leader.
        let chance = r.f();
        let (a, far, model, lift) = (r.f() * std::f64::consts::TAU, r.range(1.75, 2.3) * leader, 3 + 4 * (r.u64() % 4) as u32, r.range(420.0, 700.0));
        let dir = (at * b.radius() + (east * a.cos() + north * a.sin()) * far).normalize();
        let ground = b.ground(dir);
        if chance < 0.5 && ground < sea && out.last().is_some_and(|l: &Landmark| l.dir.dot(at) > 0.99) {
            let foot = ground.min(sea - 900.0) - 250.0;
            out.push(Landmark { dir, foot, lean: (at - dir).reject_from(dir).normalize(), height: (sea + lift - foot) / CAVE_FLOOR as f64, model, leader: false });
        }
    }
    out
}

/// All rocks of the home world, for collision and for finding views.
#[derive(Clone, Debug)]
pub struct Rocks {
    models: Vec<Model>,
    pub places: Vec<Landmark>,
}

impl Rocks {
    pub fn new(seed: u64, home: &Body) -> Self {
        Self { models: models(seed), places: place(home) }
    }
    /// Is a point, relative to the centre of the home world, inside a rock or closer than about `margin` metres?
    pub fn solid(&self, radius: f64, p: DVec3, margin: f64) -> bool {
        let (r, dir) = (p.length(), p.normalize());
        if r > radius + 20_000.0 {
            return false;
        }
        self.places.iter().filter(|l| l.dir.dot(dir) > 0.999).any(|l| {
            let d = p - l.dir * (radius + l.foot);
            let q = DVec3::new(d.dot(l.lean), d.dot(l.dir), d.dot(l.lean.cross(l.dir))) / l.height;
            q.y < 1.1 && self.models[l.model as usize].contains(q.as_vec3(), (margin / l.height) as f32)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_closed_and_face_outwards() {
        for m in models(1) {
            let p = |i: usize, j: usize| Vec3::from(m.verts[j * SIDE + i].pos);
            for j in 0..SIDE {
                assert!((p(0, j) - p(GRID, j)).length() < 1e-6);
            }
            // Signed volume is positive when all faces look outwards.
            let mut v = 0.0;
            for j in 0..GRID {
                for i in 0..GRID {
                    let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i, j + 1), p(i + 1, j + 1));
                    v += a.dot(c.cross(d)) + a.dot(d.cross(b));
                }
            }
            // A wall point's normal looks away from the axis.
            let side = &m.verts[16 * SIDE + 4];
            let n = crate::terrain::oct_decode(side.normal);
            assert!(n.x * side.pos[0] + n.z * side.pos[2] > 0.0);
            assert!(v > 0.0, "volume {v}");
            assert!(m.reach < 0.62, "reach {}", m.reach);
        }
    }

    #[test]
    fn inside_test_matches_the_shape() {
        for m in models(1) {
            assert!(m.contains(Vec3::new(0.0, 0.3, 0.0), 0.0));
            assert!(!m.contains(Vec3::new(0.6, 0.3, 0.0), 0.0));
            assert!(!m.contains(Vec3::new(0.0, 1.2, 0.0), 0.0));
        }
    }

    #[test]
    fn clusters_exist_and_repeat() {
        let sys = crate::system::System::new(39);
        let b = &sys.bodies[sys.home];
        let (x, y) = (place(b), place(b));
        assert!(x.len() > 100, "{}", x.len());
        assert!(x.iter().zip(&y).all(|(p, q)| p.dir == q.dir));
        assert!(x.iter().filter(|l| l.leader).count() > 60);
    }
}
