//! Star system generation: every body has a real position, size and seed.
use crate::terrain::Shape;
use glam::{DVec3, Vec3};
use std::f64::consts::TAU;

pub fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E3779B97F4A7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z >> 31)
}

/// Small seeded random stream.
#[derive(Clone)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(mix(seed))
    }
    pub fn u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        mix(self.0)
    }
    pub fn f(&mut self) -> f64 {
        (self.u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
}

/// Evenly spread directions.
pub fn fibonacci(i: u32, n: u32) -> DVec3 {
    let y = 1.0 - 2.0 * (i as f64 + 0.5) / n as f64;
    let a = i as f64 * 2.399963229728653;
    let r = (1.0 - y * y).sqrt();
    DVec3::new(r * a.cos(), y, r * a.sin())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Terrain,
    GasGiant,
}

/// Scattering coefficients per metre at sea level, and scale heights in metres.
#[derive(Clone, Copy, Debug)]
pub struct Atmosphere {
    pub rayleigh: Vec3,
    pub rayleigh_height: f32,
    pub mie: f32,
    pub mie_height: f32,
    pub thickness: f32,
    pub clouds: f32,
}

/// Linear colours of a planet's surface.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub lush: Vec3,
    pub dry: Vec3,
    pub rock: Vec3,
    pub strata: Vec3,
    pub sand: Vec3,
    pub snow: Vec3,
    pub shallow: Vec3,
    pub deep: Vec3,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub name: String,
    pub kind: Kind,
    pub seed: u64,
    pub position: DVec3,
    pub shape: Shape,
    pub atmosphere: Atmosphere,
    pub palette: Palette,
    /// Height of the top of the cloud sea, metres, on planets that have one.
    pub sea: Option<f64>,
    /// Inner and outer ring radius in metres, and the plane normal.
    pub rings: Option<(f64, f64, DVec3)>,
}

impl Body {
    pub fn radius(&self) -> f64 {
        self.shape.radius as f64
    }
    pub fn ground(&self, dir: DVec3) -> f64 {
        match self.kind {
            Kind::GasGiant => 0.0,
            Kind::Terrain => crate::terrain::height_at(&self.shape, self.seed, dir).height.max(0.0) as f64,
        }
    }
}

/// The sun sits at the origin.
#[derive(Clone, Debug)]
pub struct System {
    pub seed: u64,
    pub sun_radius: f64,
    pub bodies: Vec<Body>,
    /// The body where flights start.
    pub home: usize,
    pub rocks: crate::landmark::Rocks,
}

impl System {
    pub fn new(seed: u64) -> Self {
        let mut r = Rng::new(seed);
        let mut bodies = Vec::new();

        // A ringed giant with the home world as its moon: it looms in the home sky.
        let giant_pos = orbit(&mut r, 1.2e10, 0.03);
        let axis = DVec3::new(0.32, 0.93, 0.18).normalize();
        let giant_radius = 1.5e6;
        bodies.push(giant(&mut r, "Aegir", giant_pos, giant_radius, Some((giant_radius * 1.35, giant_radius * 2.3, axis))));

        let toward_sun = -giant_pos.normalize();
        let side = toward_sun.cross(DVec3::Y).normalize();
        let home_pos = giant_pos + (side * 0.82 + toward_sun * 0.30 + DVec3::Y * 0.50).normalize() * 8.5e6;
        let home = bodies.len();
        bodies.push(rocky(&mut r, "Home", home_pos, 200_000.0, Look::Pillars));

        // At a right angle to the sun, so the flight between the two leaves and lands at sunset.
        let moon_pos = home_pos + (DVec3::Y * 0.6 - side * 0.8) * 3.5e6;
        bodies.push(rocky(&mut r, "Ember", moon_pos, 90_000.0, Look::Desert));

        for (name, dist, radius, look) in [
            ("Cinder", 4.0e9, 120_000.0, Look::Desert),
            ("Verdance", 7.5e9, 180_000.0, Look::Lush),
            ("Frost", 2.1e10, 150_000.0, Look::Ice),
        ] {
            let p = orbit(&mut r, dist, 0.05);
            bodies.push(rocky(&mut r, name, p, radius, look));
        }
        let p = orbit(&mut r, 3.4e10, 0.05);
        bodies.push(giant(&mut r, "Boreas", p, 1.1e6, None));
        let rocks = crate::landmark::Rocks::new(seed, &bodies[home]);
        Self { seed, sun_radius: 1.1e8, bodies, home, rocks }
    }

    /// The body whose surface is nearest, measured in its own radii.
    pub fn nearest(&self, p: DVec3) -> usize {
        let d = |b: &Body| (p - b.position).length() / b.radius();
        (0..self.bodies.len()).min_by(|&a, &b| d(&self.bodies[a]).total_cmp(&d(&self.bodies[b]))).unwrap()
    }
}

fn orbit(r: &mut Rng, dist: f64, tilt: f64) -> DVec3 {
    let a = r.f() * TAU;
    DVec3::new(a.cos(), r.range(-tilt, tilt), a.sin()).normalize() * dist
}

#[derive(Clone, Copy)]
enum Look {
    /// Giant leaning rocks in a sea of cloud.
    Pillars,
    Lush,
    Desert,
    Ice,
}

fn rocky(r: &mut Rng, name: &str, position: DVec3, radius: f64, look: Look) -> Body {
    let scale = (radius / 200_000.0) as f32;
    let c = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    let (palette, land_bias, mesa, clouds, rayleigh, mie) = match look {
        Look::Pillars => (
            Palette {
                lush: c(0.085, 0.210, 0.105),
                dry: c(0.240, 0.270, 0.125),
                rock: c(0.700, 0.320, 0.245),
                strata: c(0.440, 0.150, 0.135),
                sand: c(0.640, 0.470, 0.330),
                snow: c(0.900, 0.860, 0.780),
                shallow: c(0.060, 0.260, 0.210),
                deep: c(0.014, 0.105, 0.110),
            },
            0.05,
            1.0,
            0.12,
            c(10.0e-6, 15.5e-6, 16.8e-6) * 1.75,
            14.0e-6,
        ),
        Look::Lush => (
            Palette {
                lush: c(0.243, 0.426, 0.045),
                dry: c(0.680, 0.511, 0.078),
                rock: c(0.701, 0.354, 0.177),
                strata: c(0.205, 0.076, 0.122),
                sand: c(0.797, 0.632, 0.330),
                snow: c(0.908, 0.924, 1.0),
                shallow: c(0.046, 0.476, 0.442),
                deep: c(0.002, 0.101, 0.190),
            },
            0.05,
            1.0,
            0.40,
            c(5.4e-6, 11.6e-6, 33.0e-6) * 1.6,
            20.0e-6,
        ),
        Look::Desert => (
            Palette {
                lush: c(0.30, 0.17, 0.09),
                dry: c(0.58, 0.28, 0.12),
                rock: c(0.24, 0.11, 0.08),
                strata: c(0.66, 0.30, 0.14),
                sand: c(0.72, 0.46, 0.24),
                snow: c(0.80, 0.70, 0.62),
                shallow: c(0.16, 0.30, 0.22),
                deep: c(0.03, 0.09, 0.08),
            },
            0.28,
            1.0,
            0.1,
            c(20.0e-6, 15.0e-6, 9.0e-6) * 1.3,
            16.0e-6,
        ),
        Look::Ice => (
            Palette {
                lush: c(0.32, 0.44, 0.50),
                dry: c(0.55, 0.62, 0.68),
                rock: c(0.12, 0.15, 0.20),
                strata: c(0.22, 0.34, 0.46),
                sand: c(0.60, 0.70, 0.76),
                snow: c(0.88, 0.93, 1.0),
                shallow: c(0.10, 0.42, 0.50),
                deep: c(0.01, 0.07, 0.16),
            },
            0.1,
            0.5,
            0.4,
            c(7.0e-6, 15.0e-6, 24.0e-6) * 1.6,
            6.0e-6,
        ),
    };
    Body {
        name: name.into(),
        kind: Kind::Terrain,
        seed: r.u64(),
        position,
        shape: Shape {
            radius: radius as f32,
            land_bias,
            mountain_height: if matches!(look, Look::Pillars) { 4300.0 } else { 2600.0 },
            hill_height: if matches!(look, Look::Pillars) { 900.0 } else { 520.0 },
            mesa_step: 420.0,
            mesa_amount: mesa,
            canyon_depth: 900.0,
            warp: 2600.0,
            kind: 0,
            scale,
            peak_height: 9000.0,
            peak_density: if matches!(look, Look::Pillars) { 0.0 } else { 1.0 },
            butte_height: 620.0,
            cold: if matches!(look, Look::Pillars) { 0.5 } else { 1.05 },
            _pad: [0.0; 2],
        },
        atmosphere: Atmosphere {
            rayleigh,
            rayleigh_height: 5500.0,
            mie,
            mie_height: 1500.0,
            thickness: 42_000.0,
            clouds,
        },
        palette,
        sea: matches!(look, Look::Pillars).then_some(1_900.0),
        rings: None,
    }
}

fn giant(r: &mut Rng, name: &str, position: DVec3, radius: f64, rings: Option<(f64, f64, DVec3)>) -> Body {
    let warm = r.f() < 0.9;
    let c = |x: f32, y: f32, z: f32| if warm { Vec3::new(x, y, z) } else { Vec3::new(z, y, x) };
    Body {
        name: name.into(),
        kind: Kind::GasGiant,
        seed: r.u64(),
        position,
        shape: Shape {
            radius: radius as f32,
            land_bias: 0.0,
            mountain_height: 0.0,
            hill_height: 0.0,
            mesa_step: 1.0,
            mesa_amount: 0.0,
            canyon_depth: 0.0,
            warp: 0.0,
            kind: 1,
            scale: (radius / 200_000.0) as f32,
            peak_height: 0.0,
            peak_density: 0.0,
            butte_height: 0.0,
            cold: 1.05,
            _pad: [0.0; 2],
        },
        atmosphere: Atmosphere {
            rayleigh: Vec3::new(4e-7, 7e-7, 1.2e-6),
            rayleigh_height: 30_000.0,
            mie: 3e-7,
            mie_height: 20_000.0,
            thickness: 200_000.0,
            clouds: 0.0,
        },
        palette: Palette {
            lush: c(0.80, 0.70, 0.56),
            dry: c(0.86, 0.78, 0.66),
            rock: c(0.42, 0.27, 0.52),
            strata: c(0.78, 0.60, 0.62),
            sand: c(0.90, 0.83, 0.72),
            snow: c(0.88, 0.80, 0.74),
            shallow: c(0.58, 0.44, 0.62),
            deep: c(0.84, 0.74, 0.66),
        },
        sea: None,
        rings,
    }
}

/// `sea_cover` with the finer shapes that only the picture needs.
pub fn sea_cover_fine(b: &Body, dir: DVec3) -> f32 {
    if b.sea.is_none() {
        return 0.0;
    }
    let (mut p, mut a, mut s) = (dir.as_vec3() * 2.6 + 11.7, 1.0, 0.0);
    for i in 0..7 {
        let c = p.floor();
        s += a * crate::noise::noised(c.as_ivec3(), p - c).x * if i < 3 { 1.0 } else { 0.9 };
        p = p * 2.1 + 3.3;
        a *= if i < 3 { 0.5 } else { 0.55 };
    }
    (0.50 + s * 1.7).clamp(0.0, 1.0)
}

/// How firmly the cloud sea covers a place, 0..1; above one half it is closed. The bake of the cloud
/// maps in `bake.wgsl` repeats this.
pub fn sea_cover(b: &Body, dir: DVec3) -> f32 {
    if b.sea.is_none() {
        return 0.0;
    }
    let (mut p, mut a, mut s) = (dir.as_vec3() * 2.6 + 11.7, 1.0, 0.0);
    for _ in 0..3 {
        let c = p.floor();
        s += a * crate::noise::noised(c.as_ivec3(), p - c).x;
        p = p * 2.1 + 3.3;
        a *= 0.5;
    }
    (0.50 + s * 1.7).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_seed_same_system() {
        let (a, b) = (System::new(7), System::new(7));
        for (x, y) in a.bodies.iter().zip(&b.bodies) {
            assert_eq!(x.seed, y.seed);
            assert_eq!(x.position, y.position);
        }
        assert_ne!(System::new(8).bodies[0].seed, a.bodies[0].seed);
    }
    #[test]
    fn bodies_do_not_overlap() {
        let s = System::new(1);
        for (i, a) in s.bodies.iter().enumerate() {
            for b in &s.bodies[i + 1..] {
                assert!((a.position - b.position).length() > a.radius() + b.radius());
            }
        }
    }
}
