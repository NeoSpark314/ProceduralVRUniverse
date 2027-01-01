//! Terrain reference implementation. `terrain.wgsl` mirrors it line by line; the lab's
//! parity test keeps the two in agreement. Change both together and raise GENERATOR_VERSION.
use crate::cube::{PatchFrame, GRID};
use crate::noise::{hash, OctaveBase};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, IVec3, Vec3};

pub const DETAIL_OCTAVES: usize = 14;
pub const OCTAVES: usize = 9 + DETAIL_OCTAVES + 1;
/// The last lattice places the lone peaks.
const PEAKS: usize = OCTAVES - 1;

/// Shape parameters, shared with the GPU as a uniform.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct Shape {
    pub radius: f32,
    /// Shifts land against ocean.
    pub land_bias: f32,
    pub mountain_height: f32,
    pub hill_height: f32,
    pub mesa_step: f32,
    pub mesa_amount: f32,
    pub canyon_depth: f32,
    pub warp: f32,
    /// 0: terrain planet, 1: gas giant (bands, no terrain).
    pub kind: u32,
    /// Wavelength of the largest continent octave, as a multiple of a 200 km planet's.
    pub scale: f32,
    /// Height of the tallest lone peaks.
    pub peak_height: f32,
    /// Share of possible places that carry a lone peak, 0..1.
    pub peak_density: f32,
    /// Height of free-standing table mountains.
    pub butte_height: f32,
    /// How much colder the poles are; about 1 gives ice caps.
    pub cold: f32,
    pub _pad: [f32; 2],
}

/// Wavelength in metres of every octave, on a planet with `scale` 1.
pub fn wavelength(k: usize) -> f64 {
    match k {
        0..=3 => 190_000.0 / (1u32 << k) as f64,
        4 => 85_000.0,
        5 => 62_000.0,
        6 => 52_000.0,
        7 => 21_000.0,
        8 => 70_000.0,
        PEAKS => 28_000.0,
        _ => 16_000.0 / (1u32 << (k - 9)) as f64,
    }
}

/// Lattice bases for a patch centred at `center` (metres from the planet centre).
pub fn octave_bases(center: DVec3, seed: u64, scale: f32) -> [OctaveBase; OCTAVES] {
    std::array::from_fn(|k| {
        let h = crate::system::mix(seed ^ (k as u64).wrapping_mul(0x9E3779B97F4A7C15));
        let off = DVec3::new((h & 1023) as f64, ((h >> 10) & 1023) as f64, ((h >> 20) & 1023) as f64) + 0.5 * ((h >> 32) & 255) as f64 / 255.0;
        // The smallest octaves stay at human scale on every planet.
        let w = if k < 9 { wavelength(k) * scale as f64 } else { wavelength(k) };
        OctaveBase::new(center, w, off)
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    /// Metres above sea level, negative under water.
    pub height: f32,
    pub temperature: f32,
    pub moisture: f32,
    pub mesa: f32,
    /// Signed distance across the nearest river to its middle, metres.
    pub river: f32,
    /// Half its width, metres; 0 where it is dry.
    pub river_half: f32,
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Odd wave built from parabolas: -1..1, period 1. Exact on every GPU, unlike `sin`.
fn wave(x: f32) -> f32 {
    let t = (x - x.floor()) * 2.0 - 1.0;
    4.0 * t * (1.0 - t.abs())
}
fn wave_slope(x: f32) -> f32 {
    let t = (x - x.floor()) * 2.0 - 1.0;
    8.0 * (1.0 - 2.0 * t.abs())
}

/// Lone giants: at most one per lattice cell, projected onto the sphere. Returns 0..1.
/// `rough` bends their outline.
fn lone_peaks(b: &OctaveBase, density: f32, p: Vec3, up: Vec3, rough: f32) -> f32 {
    let q = Vec3::from(b.frac) + p * b.freq;
    let first = (q - 0.5).floor();
    let mut best = 0.0f32;
    // Footprints stay within half a cell, so the eight nearest cells are enough.
    for i in 0..8 {
        let c = first + Vec3::new((i & 1) as f32, ((i >> 1) & 1) as f32, (i >> 2) as f32);
        let h = hash(IVec3::from(b.cell) + c.as_ivec3());
        let mut k = h.wrapping_mul(0x9E3779B1);
        k ^= k >> 15;
        if (k & 255) as f32 >= density * 256.0 {
            continue;
        }
        let at = Vec3::new((h & 1023) as f32, ((h >> 10) & 1023) as f32, ((h >> 20) & 1023) as f32) / 1023.0;
        let d = c + at - q;
        let rise = d.dot(up);
        let flat = d - up * rise;
        // A rounded four-sided pyramid: its edges become the ridges.
        let e = up.cross(at - Vec3::new(0.47, 0.52, 0.44)).normalize();
        let size = 0.20 + 0.08 * ((k >> 8) & 255) as f32 / 255.0;
        let pyramid = flat.dot(e).abs() + flat.dot(up.cross(e)).abs();
        // A lower shoulder beside the summit breaks the symmetry.
        let side = flat + (e + up.cross(e) * 0.45) * (size * 0.34);
        let u = ((k >> 8) & 255) as f32 / 255.0;
        // Ridges are sharp near the top and round off towards the foot.
        let (len, t) = (flat.length(), (flat.length() / size).min(1.0));
        let sharp = (len + pyramid) * 0.42;
        let m = sharp + (len * 0.95 - sharp) * (t * t) + rough;
        let y = (1.0 - m / size).clamp(0.0, 1.0);
        let z = (0.66 - (side.length() * 0.95 + rough) / size).clamp(0.0, 1.0);
        let y = y.max(z);
        let shape = y * (0.36 + 0.64 * y) * smooth(0.0, 0.25, y);
        best = best.max(shape * (0.72 + 0.28 * u) * smooth(0.30, 0.12, rise.abs()));
    }
    best
}

/// `o`: offset from the patch centre on the sphere, metres. `up`: direction from the planet centre.
pub fn terrain(s: &Shape, oct: &[OctaveBase; OCTAVES], o: Vec3, up: Vec3) -> Sample {
    let w = oct[7].sample(o);
    let p = o + w.truncate_w() * s.warp;

    let mut cont = s.land_bias;
    let mut a = 1.0;
    for base in &oct[0..4] {
        cont += a * base.sample(p).x;
        a *= 0.5;
    }
    let land = smooth(-0.01, 0.07, cont);
    let mountain = smooth(-0.12, 0.30, oct[4].sample(p).x + cont * 0.35);
    let mesa = smooth(-0.08, 0.08, oct[5].sample(p).x) * s.mesa_amount * (1.0 - 0.8 * mountain);
    // Table mountains stand in groups where the ground is right for them.
    let (bend, twist, curl, kink) = (oct[9].sample(p).x, oct[10].sample(p).x, oct[11].sample(p).x, oct[12].sample(p).x);
    let table = bend + 0.45 * twist + 0.16 * curl + 0.06 * kink;
    let buttes = (smooth(0.13, 0.18, table) * 0.55 + smooth(0.27, 0.31, table) * 0.45) * mesa * smooth(0.0, 0.10, cont);

    let (mut amp, mut ridge, mut hill, mut weight) = (0.5f32, 0.0f32, 0.0f32, 1.0f32);
    let mut d = Vec3::ZERO;
    for base in &oct[9..PEAKS] {
        let n = base.sample(p);
        d += Vec3::new(n.y, n.z, n.w) * (amp * 0.55);
        // Steep places collect less small detail: cheap look of erosion.
        let erode = 1.0 / (1.0 + d.dot(d));
        hill += amp * n.x * erode;
        let r = (1.0 - (n.x * 1.9).abs()).max(0.0);
        let r = r * r;
        ridge += amp * r * weight * (0.35 + 0.65 * erode);
        weight = (r * 1.7).clamp(0.0, 1.0);
        amp *= 0.5;
    }

    let base = if cont > 0.0 { cont * 1500.0 } else { cont * 4200.0 };
    let peak = lone_peaks(&oct[PEAKS], s.peak_density, p, up, hill * 0.30 + (0.3 - ridge) * 0.16) * land;
    let mut h = base + land * (mountain * ridge * s.mountain_height + hill * s.hill_height + 12.0) + peak * s.peak_height * (0.62 + 0.95 * ridge);

    // Terraces of uneven thickness: a wavy height scale, cut into equal steps.
    h += buttes * s.butte_height * land;
    let f = h / s.mesa_step;
    let g = f + 0.10 * wave(f * 0.37) + 0.05 * wave(f * 0.83 + 0.3);
    let slope = 1.0 + 0.037 * wave_slope(f * 0.37) + 0.0415 * wave_slope(f * 0.83 + 0.3);
    let i = g.floor();
    let step = (i + smooth(0.26, 0.66, g - i) - g) / slope * s.mesa_step + hill * 60.0;
    let terraced = mesa.max(smooth(0.02, 0.15, peak) * (0.25 + 0.9 * ridge).min(0.8));
    h += step * (terraced * land);

    // Rivers follow the zero line of one smooth octave. Its slope turns the value into metres, so they keep their
    // width; where it is nearly flat they widen to lakes.
    let line = oct[6].sample(p);
    let across = line.truncate_w() - up * line.truncate_w().dot(up);
    let valley = line.x / (across.length().max(0.35) * oct[6].freq) + bend * 900.0 + twist * 350.0;
    // Gorges alternate with wide valleys, where the river winds from side to side.
    let room = 90.0 + 700.0 * smooth(-0.25, 0.15, w.x);
    let river = valley + room * (1.9 * curl + 0.9 * kink);
    let open = (1.0 - mountain) * smooth(0.0, 0.02, cont) * (1.0 - smooth(0.0, 0.1, peak));
    let river_half = (210.0 - 150.0 * smooth(0.0, 0.35, cont)) * (1.0 + 0.5 * twist) * smooth(0.15, 0.55, open);
    // The water falls gently towards the coast.
    let level = cont.max(0.0) * 900.0 + 1.5;
    let bank = (river.abs() - river_half).max(0.0);
    let wall = (valley.abs() - room - river_half).max(0.0);
    h -= (1.0 - smooth(40.0, 1000.0, wall)) * open * (h - level - 5.0 - bank * 0.04).clamp(0.0, s.canyon_depth);
    h += (level - h) * (1.0 - smooth(0.0, 50.0 + room * 0.25, bank)) * smooth(0.0, 25.0, river_half);

    let cool = h.max(0.0) / 9500.0;
    let wob = oct[8].sample(p);
    Sample {
        height: h,
        temperature: (1.12 - up.y * up.y * s.cold - cool + wob.y * 0.06).clamp(0.0, 1.0),
        // Green strips run along the water.
        moisture: (0.5 + wob.x * 0.9 + 0.15 * (1.0 - land) + 0.22 * (1.0 - smooth(0.0, 2200.0, bank)) * smooth(0.0, 25.0, river_half)).clamp(0.0, 1.0),
        mesa: terraced,
        river,
        river_half,
    }
}

trait TruncW {
    fn truncate_w(self) -> Vec3;
}
impl TruncW for glam::Vec4 {
    fn truncate_w(self) -> Vec3 {
        Vec3::new(self.y, self.z, self.w)
    }
}

/// One terrain vertex as stored in the GPU pool (20 bytes).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default, PartialEq)]
pub struct Vertex {
    pub height: f32,
    /// Octahedral normal at this patch's spacing.
    pub normal: u32,
    /// Octahedral normal at the parent's spacing, used when fully morphed.
    pub normal_coarse: u32,
    /// unorm4x8: temperature, moisture, mesa, occlusion.
    pub material: u32,
    /// snorm2x16: distance to the middle of the river / 16 km, half its width / 400 m.
    pub river: u32,
}

pub const SIDE: usize = GRID as usize + 1;
pub const PATCH_VERTS: usize = SIDE * SIDE;
/// Extra samples around the patch, for normals at twice the spacing.
pub const APRON: usize = 2;
const WIDE: usize = SIDE + 2 * APRON;

/// CPU patch generation: the reference the GPU must match.
pub fn generate_patch(s: &Shape, seed: u64, f: &PatchFrame, out: &mut [Vertex]) -> (f32, f32) {
    let r = s.radius;
    let oct = octave_bases(f.dir * r as f64, seed, s.scale);
    let mut pos = [Vec3::ZERO; WIDE * WIDE];
    let mut smp = [Sample::default(); WIDE * WIDE];
    let dir0 = f.dir.as_vec3();
    for j in 0..WIDE {
        for i in 0..WIDE {
            let u = (i as f32 - APRON as f32) / GRID as f32;
            let v = (j as f32 - APRON as f32) / GRID as f32;
            let off = f.dir_offset_f32(u, v);
            let t = terrain(s, &oct, off * r, dir0 + off);
            smp[j * WIDE + i] = t;
            pos[j * WIDE + i] = off * r + (dir0 + off) * t.height.max(0.0);
        }
    }
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for j in 0..SIDE {
        for i in 0..SIDE {
            let c = (j + APRON) * WIDE + i + APRON;
            let n = |k: usize| (pos[c + k] - pos[c - k]).cross(pos[c + k * WIDE] - pos[c - k * WIDE]).normalize();
            let t = smp[c];
            let mean = (smp[c + 2].height + smp[c - 2].height + smp[c + 2 * WIDE].height + smp[c - 2 * WIDE].height) * 0.25;
            let run = (pos[c + 2] - pos[c - 2]).length().max(1e-3);
            let ao = (0.75 + (t.height - mean) / run * 1.6).clamp(0.0, 1.0);
            out[j * SIDE + i] = Vertex {
                height: t.height,
                normal: oct_encode(n(1)),
                normal_coarse: oct_encode(n(2)),
                material: unorm4([t.temperature, t.moisture, t.mesa, ao]),
                river: snorm2(t.river / 16_000.0, t.river_half / 400.0),
            };
            lo = lo.min(t.height.max(0.0));
            hi = hi.max(t.height.max(0.0));
        }
    }
    (lo, hi)
}

/// Ground height at a direction, for collision and the flight model.
pub fn height_at(s: &Shape, seed: u64, dir: DVec3) -> Sample {
    terrain(s, &octave_bases(dir * s.radius as f64, seed, s.scale), Vec3::ZERO, dir.as_vec3())
}

fn unorm4(v: [f32; 4]) -> u32 {
    v.iter().enumerate().fold(0, |a, (i, x)| a | (((x.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << (8 * i)))
}
pub fn oct_encode(n: Vec3) -> u32 {
    let p = n / (n.x.abs() + n.y.abs() + n.z.abs());
    let (mut x, mut y) = (p.x, p.y);
    if p.z < 0.0 {
        (x, y) = ((1.0 - p.y.abs()) * sign(p.x), (1.0 - p.x.abs()) * sign(p.y));
    }
    snorm2(x, y)
}
fn snorm2(x: f32, y: f32) -> u32 {
    let q = |f: f32| (f.clamp(-1.0, 1.0) * 32767.0).round() as i32 as u32 & 0xffff;
    q(x) | (q(y) << 16)
}
pub fn oct_decode(e: u32) -> Vec3 {
    let x = (e & 0xffff) as u16 as i16 as f32 / 32767.0;
    let y = (e >> 16) as u16 as i16 as f32 / 32767.0;
    let z = 1.0 - x.abs() - y.abs();
    let t = (-z).max(0.0);
    Vec3::new(x - t * sign(x), y - t * sign(y), z).normalize()
}
fn sign(x: f32) -> f32 {
    if x >= 0.0 { 1.0 } else { -1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::PatchId;
    use crate::system::System;

    #[test]
    fn octahedral_round_trip() {
        for n in [Vec3::X, Vec3::NEG_Z, Vec3::new(0.3, -0.8, -0.5).normalize()] {
            assert!((oct_decode(oct_encode(n)) - n).length() < 1e-3);
        }
    }

    #[test]
    fn parent_and_child_agree_on_shared_vertices() {
        // Smooth detail changes need this: a fully morphed child must equal its parent.
        let sys = System::new(1);
        let b = &sys.bodies[sys.home];
        let p = PatchId { face: 0, level: 9, x: 200, y: 310 };
        let mut a = vec![Vertex::default(); PATCH_VERTS];
        let mut c = a.clone();
        generate_patch(&b.shape, b.seed, &PatchFrame::new(p), &mut a);
        generate_patch(&b.shape, b.seed, &PatchFrame::new(p.child(0)), &mut c);
        for j in 0..=16 {
            for i in 0..=16 {
                let (pa, ch) = (a[j * SIDE + i], c[2 * j * SIDE + 2 * i]);
                assert!((pa.height - ch.height).abs() < 0.05, "{} {}", pa.height, ch.height);
                let d = oct_decode(pa.normal).dot(oct_decode(ch.normal_coarse));
                assert!(d > 0.9999, "{d}");
            }
        }
    }

    #[test]
    fn home_has_land_sea_and_mountains() {
        let sys = System::new(1);
        let b = &sys.bodies[sys.home];
        let (mut land, mut top) = (0, 0.0f32);
        let n = 4000;
        for i in 0..n {
            let h = height_at(&b.shape, b.seed, crate::system::fibonacci(i, n)).height;
            land += (h > 0.0) as u32;
            top = top.max(h);
        }
        let frac = land as f32 / n as f32;
        assert!((0.3..0.8).contains(&frac), "land {frac}");
        assert!(top > 1400.0, "top {top}");
    }
}
