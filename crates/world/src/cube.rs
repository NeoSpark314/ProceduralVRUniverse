//! Cube-sphere mapping. Positions inside a patch are computed as an offset from the
//! patch centre with formulas that never subtract two large numbers, so 32-bit
//! floats on the GPU stay accurate to well under a millimetre near the camera.
use glam::{DVec3, Vec3};
use std::f64::consts::FRAC_PI_4;

/// Quads along one side of a patch. Vertices: GRID + 1.
pub const GRID: u32 = 32;

/// (normal, u, v) with u x v = normal.
pub const FACES: [(DVec3, DVec3, DVec3); 6] = [
    (DVec3::X, DVec3::Y, DVec3::Z),
    (DVec3::NEG_X, DVec3::Z, DVec3::Y),
    (DVec3::Y, DVec3::Z, DVec3::X),
    (DVec3::NEG_Y, DVec3::X, DVec3::Z),
    (DVec3::Z, DVec3::X, DVec3::Y),
    (DVec3::NEG_Z, DVec3::Y, DVec3::X),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PatchId {
    pub face: u8,
    pub level: u8,
    pub x: u32,
    pub y: u32,
}

impl PatchId {
    pub fn root(face: u8) -> Self {
        Self { face, level: 0, x: 0, y: 0 }
    }
    pub fn child(self, i: u32) -> Self {
        Self { face: self.face, level: self.level + 1, x: self.x * 2 + (i & 1), y: self.y * 2 + (i >> 1) }
    }
}

/// Geometry of one patch, independent of planet radius.
#[derive(Clone, Copy, Debug)]
pub struct PatchFrame {
    /// Unnormalised cube point of the centre.
    pub c0: DVec3,
    pub dir: DVec3,
    pub u: DVec3,
    pub v: DVec3,
    /// Face angles of the centre, in -pi/4..pi/4.
    pub au: f64,
    pub av: f64,
    /// Half the patch's angular size.
    pub half: f64,
}

impl PatchFrame {
    pub fn new(id: PatchId) -> Self {
        let (n, u, v) = FACES[id.face as usize];
        let half = FRAC_PI_4 / (1u64 << id.level) as f64;
        let au = -FRAC_PI_4 + half * (2 * id.x + 1) as f64;
        let av = -FRAC_PI_4 + half * (2 * id.y + 1) as f64;
        let c0 = n + u * au.tan() + v * av.tan();
        Self { c0, dir: c0.normalize(), u, v, au, av, half }
    }

    /// Direction at patch coordinates in 0..1.
    pub fn dir_at(&self, s: f64, t: f64) -> DVec3 {
        let a = self.au + (s * 2.0 - 1.0) * self.half;
        let b = self.av + (t * 2.0 - 1.0) * self.half;
        (self.u.cross(self.v) + self.u * a.tan() + self.v * b.tan()).normalize()
    }

    /// `dir(s,t) - dir(centre)` in f32, mirroring the shader.
    pub fn dir_offset_f32(&self, s: f32, t: f32) -> Vec3 {
        let (half, au, av) = (self.half as f32, self.au as f32, self.av as f32);
        let bu = (s * 2.0 - 1.0) * half;
        let bv = (t * 2.0 - 1.0) * half;
        let du = psin(bu) / (pcos(au) * pcos(au + bu));
        let dv = psin(bv) / (pcos(av) * pcos(av + bv));
        let c0 = self.c0.as_vec3();
        let d = self.u.as_vec3() * du + self.v.as_vec3() * dv;
        let l0 = c0.length();
        let l = (c0 + d).length();
        let dl = (2.0 * c0.dot(d) + d.dot(d)) / (l + l0);
        (d - c0 * (dl / l0)) / l
    }

    /// Closest direction on the patch to `dir` (approximate). `None` when `dir` is on the far side of the cube.
    pub fn closest_dir(&self, dir: DVec3) -> Option<DVec3> {
        let n = self.u.cross(self.v);
        let d = dir.dot(n);
        if d < 0.15 {
            return None;
        }
        let (a, b) = ((dir.dot(self.u) / d).atan(), (dir.dot(self.v) / d).atan());
        let limit = |x: f64, mid: f64| x.clamp(mid - self.half, mid + self.half);
        if limit(a, self.au) == a && limit(b, self.av) == b {
            return Some(dir);
        }
        // Outside: every edge is part of a great circle, so look along the nearer edge of each pair.
        let along = |fixed: DVec3, free: DVec3, mid: f64| {
            let m = (n + fixed).normalize();
            let t = limit((dir.dot(free) / (dir.dot(m) * m.dot(n))).atan(), mid);
            (n + fixed + free * t.tan()).normalize()
        };
        let p = along(self.u * limit(a, self.au).tan(), self.v, self.av);
        let q = along(self.v * limit(b, self.av).tan(), self.u, self.au);
        Some(if p.dot(dir) > q.dot(dir) { p } else { q })
    }
}

// GPU sin/cos are only specified to about 2^-11, far too coarse here. Both sides use these.
pub fn psin(x: f32) -> f32 {
    let y = x * x;
    x * (1.0 + y * (-1.0 / 6.0 + y * (1.0 / 120.0 + y * (-1.0 / 5040.0 + y * (1.0 / 362880.0)))))
}
pub fn pcos(x: f32) -> f32 {
    let y = x * x;
    1.0 + y * (-0.5 + y * (1.0 / 24.0 + y * (-1.0 / 720.0 + y * (1.0 / 40320.0))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_are_right_handed() {
        for (n, u, v) in FACES {
            assert_eq!(u.cross(v), n);
        }
    }

    #[test]
    fn f32_offset_is_accurate() {
        // At 200 km radius and level 15 the error must stay far below the 0.3 m vertex spacing.
        let r = 200_000.0;
        for (level, tol) in [(0u8, 0.1), (5, 0.005), (15, 0.0005)] {
            let id = PatchId { face: 2, level, x: (1u32 << level) / 3, y: (1u32 << level) / 5 };
            let f = PatchFrame::new(id);
            for (s, t) in [(0.0, 0.0), (1.0, 0.25), (0.5, 1.0)] {
                let exact = (f.dir_at(s, t) - f.dir) * r;
                let got = f.dir_offset_f32(s as f32, t as f32).as_dvec3() * r;
                let e = (exact - got).length();
                assert!(e < tol, "level {level}: {e}");
            }
        }
    }

    #[test]
    fn children_cover_parent() {
        let p = PatchId { face: 1, level: 3, x: 5, y: 2 };
        let f = PatchFrame::new(p);
        let c = PatchFrame::new(p.child(3));
        assert!((f.dir_at(1.0, 1.0) - c.dir_at(1.0, 1.0)).length() < 1e-12);
        assert!((f.dir_at(0.5, 0.5) - c.dir_at(0.0, 0.0)).length() < 1e-12);
    }
}
