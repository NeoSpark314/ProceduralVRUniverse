//! Gradient noise with analytic derivatives on an integer lattice. The CPU hands each
//! patch the lattice cell and fraction of its centre (computed in f64), so noise keeps
//! full precision anywhere on a planet.
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, IVec3, Vec3, Vec4};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default)]
pub struct OctaveBase {
    pub cell: [i32; 3],
    pub freq: f32,
    pub frac: [f32; 3],
    pub _pad: f32,
}

impl OctaveBase {
    pub fn new(center: DVec3, wavelength: f64, offset: DVec3) -> Self {
        let p = center / wavelength + offset;
        let c = p.floor();
        Self { cell: c.as_ivec3().to_array(), freq: (1.0 / wavelength) as f32, frac: (p - c).as_vec3().to_array(), _pad: 0.0 }
    }
    pub fn sample(&self, o: Vec3) -> Vec4 {
        let q = Vec3::from(self.frac) + o * self.freq;
        let c = q.floor();
        noised(IVec3::from(self.cell) + c.as_ivec3(), q - c)
    }
}

pub fn hash(c: IVec3) -> u32 {
    let mut h = (c.x as u32).wrapping_mul(1597334677) ^ (c.y as u32).wrapping_mul(3812015801) ^ (c.z as u32).wrapping_mul(2798796415);
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    h ^ (h >> 15)
}

fn grad(c: IVec3) -> Vec3 {
    let h = hash(c);
    Vec3::new((h & 1023) as f32, ((h >> 10) & 1023) as f32, ((h >> 20) & 1023) as f32) / 511.5 - 1.0
}

/// x: value (about -0.7..0.7), yzw: derivative with respect to lattice coordinates.
pub fn noised(c: IVec3, w: Vec3) -> Vec4 {
    let u = w * w * w * (w * (w * 6.0 - 15.0) + 10.0);
    let du = 30.0 * w * w * (w * (w - 2.0) + 1.0);
    let g = |x, y, z| grad(c + IVec3::new(x, y, z));
    let (ga, gb, gc, gd) = (g(0, 0, 0), g(1, 0, 0), g(0, 1, 0), g(1, 1, 0));
    let (ge, gf, gg, gh) = (g(0, 0, 1), g(1, 0, 1), g(0, 1, 1), g(1, 1, 1));
    let d = |g: Vec3, x: f32, y: f32, z: f32| g.dot(w - Vec3::new(x, y, z));
    let (va, vb, vc, vd) = (d(ga, 0., 0., 0.), d(gb, 1., 0., 0.), d(gc, 0., 1., 0.), d(gd, 1., 1., 0.));
    let (ve, vf, vg, vh) = (d(ge, 0., 0., 1.), d(gf, 1., 0., 1.), d(gg, 0., 1., 1.), d(gh, 1., 1., 1.));
    let k0 = vb - va;
    let k1 = vc - va;
    let k2 = ve - va;
    let k3 = va - vb - vc + vd;
    let k4 = va - vc - ve + vg;
    let k5 = va - vb - ve + vf;
    let k6 = -va + vb + vc - vd + ve - vf - vg + vh;
    let v = va + u.x * k0 + u.y * k1 + u.z * k2 + u.x * u.y * k3 + u.y * u.z * k4 + u.z * u.x * k5 + u.x * u.y * u.z * k6;
    let gr = ga
        + u.x * (gb - ga)
        + u.y * (gc - ga)
        + u.z * (ge - ga)
        + u.x * u.y * (ga - gb - gc + gd)
        + u.y * u.z * (ga - gc - ge + gg)
        + u.z * u.x * (ga - gb - ge + gf)
        + u.x * u.y * u.z * (-ga + gb + gc - gd + ge - gf - gg + gh);
    let de = du
        * (Vec3::new(k0, k1, k2)
            + Vec3::new(u.y, u.z, u.x) * Vec3::new(k3, k4, k5)
            + Vec3::new(u.z, u.x, u.y) * Vec3::new(k5, k3, k4)
            + Vec3::new(u.y * u.z, u.z * u.x, u.x * u.y) * k6);
    (gr + de).extend(0.0).wxyz_from(v)
}

trait Swiz {
    fn wxyz_from(self, v: f32) -> Vec4;
}
impl Swiz for Vec4 {
    fn wxyz_from(self, v: f32) -> Vec4 {
        Vec4::new(v, self.x, self.y, self.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn derivative_matches_finite_difference() {
        let c = IVec3::new(5, -7, 11);
        let p = Vec3::new(0.3, 0.6, 0.45);
        let n = noised(c, p);
        let e = 1e-2;
        for (i, a) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().enumerate() {
            let fd = (noised(c, p + a * e).x - noised(c, p - a * e).x) / (2.0 * e);
            assert!((fd - n[i + 1]).abs() < 2e-3, "{fd} {}", n[i + 1]);
        }
    }
    #[test]
    fn precise_far_from_origin() {
        // The same point described from two patch centres gives the same value.
        let (a, b) = (DVec3::new(1.5e5, 9.0e4, -7.0e4), DVec3::new(1.5e5 + 4.0, 9.0e4, -7.0e4));
        let oa = OctaveBase::new(a, 3.0, DVec3::splat(0.37));
        let ob = OctaveBase::new(b, 3.0, DVec3::splat(0.37));
        let d = oa.sample(Vec3::new(4.0, 0.5, 0.0)).x - ob.sample(Vec3::new(0.0, 0.5, 0.0)).x;
        assert!(d.abs() < 1e-5, "{d}");
    }
}
