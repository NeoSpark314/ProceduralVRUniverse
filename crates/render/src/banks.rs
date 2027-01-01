//! Towering cloud banks at fixed places on the planet, drawn as upright cards in the distance.
use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use pvu_world::system::{fibonacci, Body, Kind, Rng};

pub const MAX_CARDS: usize = 64;
const BASE: f64 = 2700.0;
/// Cards fade out before they come this close.
const NEAR: f64 = 5_000.0;
const FAR: f64 = 120_000.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct Card {
    foot: [f32; 3],
    half_width: f32,
    up: [f32; 3],
    height: f32,
    layer: u32,
    flip: f32,
    fade: f32,
    _pad: f32,
}

struct Site {
    dir: DVec3,
    half_width: f32,
    height: f32,
    layer: u32,
    flip: f32,
}

#[derive(Default)]
pub struct Banks {
    sites: Vec<Site>,
    near: Vec<(f64, Card)>,
    cards: Vec<Card>,
}

impl Banks {
    pub fn new(b: &Body) -> Self {
        let mut sites = Vec::new();
        if b.kind == Kind::Terrain && b.sea.is_none() {
            let mut r = Rng::new(b.seed ^ 0xC10D);
            // One possible bank per 26 x 26 km, each a loose row of cards.
            let n = (4.0 * std::f64::consts::PI * (b.radius() / 26_000.0).powi(2)) as u32;
            for i in 0..n {
                let mid = fibonacci(i, n);
                let present = r.f() < b.atmosphere.clouds as f64 * 1.6;
                let east = mid.any_orthonormal_vector();
                let (a, lean) = (r.f() * std::f64::consts::TAU, r.range(0.5, 1.0));
                let row = east * a.cos() + mid.cross(east) * a.sin();
                let across = mid.cross(row);
                for k in 0..5 {
                    let along = (k as f64 - 2.0) * 7_500.0 + r.range(-2_000.0, 2_000.0);
                    let at = row * along + across * r.range(-4_500.0, 4_500.0);
                    let size = r.range(0.55, 1.0) * lean;
                    let site = Site {
                        dir: (mid * b.radius() + at).normalize(),
                        half_width: (11_500.0 * size) as f32,
                        height: (10_500.0 * size * r.range(0.6, 1.0)) as f32,
                        layer: (r.u64() % 6) as u32,
                        flip: if r.f() < 0.5 { -1.0 } else { 1.0 },
                    };
                    if present {
                        sites.push(site);
                    }
                }
            }
        }
        Self { sites, near: Vec::with_capacity(256), cards: Vec::with_capacity(MAX_CARDS) }
    }

    /// The nearest banks around a head position relative to the planet centre, farthest first.
    pub fn visible(&mut self, head: DVec3, radius: f64) -> &[Card] {
        let smooth = |a: f64, b: f64, x: f64| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        self.near.clear();
        for s in &self.sites {
            let foot = s.dir * (radius + BASE) - head;
            let dist = foot.length();
            if !(NEAR..FAR).contains(&dist) {
                continue;
            }
            // Seen from above, an upright card gives itself away.
            let down = -foot.dot(s.dir) / dist;
            let fade = smooth(NEAR, NEAR * 2.2, dist) * smooth(FAR, FAR * 0.8, dist) * smooth(0.62, 0.40, down);
            if fade > 0.004 {
                let card = Card { foot: foot.as_vec3().to_array(), half_width: s.half_width, up: s.dir.as_vec3().to_array(), height: s.height, layer: s.layer, flip: s.flip, fade: fade as f32, _pad: 0.0 };
                self.near.push((dist, card));
            }
        }
        self.near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        self.near.truncate(MAX_CARDS);
        self.cards.clear();
        self.cards.extend(self.near.iter().rev().map(|c| c.1));
        &self.cards
    }
}
