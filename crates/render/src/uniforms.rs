//! CPU mirrors of the shader structs.
use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use pvu_stream::{DrawPatch, Request};
use pvu_world::system::{Body, Kind};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Globals {
    pub sun: [f32; 4],
    pub planet: [f32; 4],
    pub up: [f32; 4],
    pub sun_h: [f32; 4],
    pub horizon: [f32; 4],
    pub rayleigh: [f32; 4],
    pub mie: [f32; 4],
    pub time: [f32; 4],
    pub opts: [f32; 4],
    pub ambient: [f32; 4],
    pub sun_pos: [f32; 4],
    pub style: [[f32; 4]; 4],
    pub sea: [f32; 4],
    pub sun_x: [f32; 4],
    pub sun_y: [f32; 4],
    pub shade: [[f32; 4]; 2],
    pub piles: [[f32; 4]; 8],
    pub pal: [[f32; 4]; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuView {
    pub view_proj: [f32; 16],
    pub eye: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuBody {
    pub center: [f32; 3],
    pub radius: f32,
    pub axis: [f32; 3],
    pub ring_in: f32,
    pub rim: [f32; 3],
    pub ring_out: f32,
    pub albedo: u32,
    pub kind: u32,
    /// Quads along one face of the sphere mesh.
    pub grid: u32,
    /// Opacity. Below one only for a planet that fades in.
    pub cover: f32,
}

impl GpuBody {
    pub fn new(b: &Body, index: u32, head: DVec3) -> Self {
        let (ring_in, ring_out, axis) = b.rings.unwrap_or((0.0, 0.0, DVec3::Y));
        let a = b.atmosphere.rayleigh;
        Self {
            center: (b.position - head).as_vec3().to_array(),
            radius: b.radius() as f32,
            axis: axis.as_vec3().to_array(),
            ring_in: ring_in as f32,
            rim: (a / a.max_element() * 0.8).to_array(),
            ring_out: ring_out as f32,
            albedo: index,
            kind: (b.kind == Kind::GasGiant) as u32,
            grid: 3,
            cover: 1.0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuGenPatch {
    pub c0: [f32; 3],
    pub half: f32,
    pub u: [f32; 3],
    pub au: f32,
    pub v: [f32; 3],
    pub av: f32,
    pub dir0: [f32; 3],
    pub slot: u32,
}

impl GpuGenPatch {
    pub fn new(r: &Request) -> Self {
        let f = &r.frame;
        Self {
            c0: f.c0.as_vec3().to_array(),
            half: f.half as f32,
            u: f.u.as_vec3().to_array(),
            au: f.au as f32,
            v: f.v.as_vec3().to_array(),
            av: f.av as f32,
            dir0: f.dir.as_vec3().to_array(),
            slot: r.slot,
        }
    }
}

/// Texture repeats per cube face, as powers of two: about 600 m and 19 m per tile at 200 km radius.
const TILE_BIG: i32 = 9;
const TILE_SMALL: i32 = 14;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuPatch {
    pub center: [f32; 3],
    pub slot: u32,
    pub c0: [f32; 3],
    pub half: f32,
    pub u: [f32; 3],
    pub au: f32,
    pub v: [f32; 3],
    pub av: f32,
    pub morph_end: f32,
    pub fade: f32,
    pub edge: f32,
    pub level: f32,
    pub tile_big: [f32; 4],
    pub tile_small: [f32; 4],
}

impl GpuPatch {
    /// Trees use the second tile slot for the place of their cell in a coarser patch. `from` is zero
    /// for single trees, for groves the distance where single trees end, and negative for grass and stones.
    pub fn for_trees(d: &DrawPatch, from: f32) -> Self {
        let [x, y, size] = d.part;
        Self { tile_small: [x, y, size, from], ..Self::new(d) }
    }
    pub fn new(d: &DrawPatch) -> Self {
        let f = &d.frame;
        // Tile coordinates keep their fraction only, so they stay precise at every level.
        let tile = |k: i32| {
            let s = 2f64.powi(k - d.id.level as i32);
            [(d.id.x as f64 * s).fract() as f32, (d.id.y as f64 * s).fract() as f32, s as f32, 0.0]
        };
        Self {
            center: d.center.to_array(),
            slot: d.slot,
            c0: f.c0.as_vec3().to_array(),
            half: f.half as f32,
            u: f.u.as_vec3().to_array(),
            au: f.au as f32,
            v: f.v.as_vec3().to_array(),
            av: f.av as f32,
            morph_end: d.morph_end,
            fade: d.fade,
            edge: d.morph_end.min(4e5) / 4.5,
            level: d.id.level as f32,
            tile_big: {
                let mut t = tile(TILE_BIG);
                // Random seed for what grows here; any bit pattern that is a normal float.
                let h = (d.id.x.wrapping_mul(73856093) ^ d.id.y.wrapping_mul(19349663)).wrapping_add(d.id.face as u32 * 83492791);
                t[3] = f32::from_bits(h & 0x3fff_ffff | 0x2000_0000);
                t
            },
            tile_small: tile(TILE_SMALL),
        }
    }
}
