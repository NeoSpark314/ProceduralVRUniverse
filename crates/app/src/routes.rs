//! Standard flights. Each is a pure function of time, so every run shows the same views.
use crate::look;
use glam::{DQuat, DVec3};
use pvu_world::terrain::height_at;
use pvu_world::system::{fibonacci, Kind, System};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Route {
    /// Fast and low over land.
    Lowland,
    /// From the ground to a view of the whole planet.
    Ascent,
    /// From space down to the ground.
    Descent,
    /// From the home world to its neighbour moon, surface to surface.
    Transfer,
    /// Hovering while looking around: should cost no streaming at all.
    Hover,
}

pub const ALL: [(&str, Route, f64); 5] = [
    ("lowland", Route::Lowland, 30.0),
    ("ascent", Route::Ascent, 30.0),
    ("descent", Route::Descent, 30.0),
    ("transfer", Route::Transfer, 40.0),
    ("hover", Route::Hover, 12.0),
];

pub fn by_name(name: &str) -> Option<(Route, f64)> {
    ALL.iter().find(|r| r.0 == name).map(|r| (r.1, r.2))
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// A viewpoint with low sun, the ringed giant above the horizon and mountains below it.
fn viewpoint(sys: &System) -> (DVec3, DVec3) {
    thread_local!(static CACHE: std::cell::Cell<Option<(u64, DVec3, DVec3)>> = const { std::cell::Cell::new(None) });
    if let Some((s, a, b)) = CACHE.get() {
        if s == sys.seed {
            return (a, b);
        }
    }
    let home = &sys.bodies[sys.home];
    let giant = sys.bodies.iter().find(|b| b.kind == Kind::GasGiant && b.rings.is_some()).unwrap_or(&sys.bodies[0]);
    let sun = (-home.position).normalize();
    let to_giant = (giant.position - home.position).normalize();
    let mut best = (f64::MIN, DVec3::Y, DVec3::X);
    let n = 12_000;
    for i in 0..n {
        let up = fibonacci(i, n);
        let (sun_el, giant_el) = (up.dot(sun).asin(), up.dot(to_giant).asin());
        if !(0.16..0.75).contains(&sun_el) || !(0.05..0.42).contains(&giant_el) {
            continue;
        }
        let here = home.ground(up);
        if !(5.0..900.0).contains(&here) {
            continue;
        }
        let climate = height_at(&home.shape, home.seed, up);
        if climate.temperature < 0.62 || climate.moisture < 0.45 {
            continue;
        }
        let flat = (to_giant - up * up.dot(to_giant)).normalize();
        let at = |km: f64| home.ground((up + flat * (km / 200.0)).normalize());
        let peaks = at(14.0).max(at(20.0)).max(at(27.0));
        let open = -at(4.0).max(at(8.0));
        let water = [2.0, 4.0, 6.0].iter().filter(|k| at(**k) == 0.0).count() as f64 * 700.0;
        let score = (peaks - here).min(4500.0) + open * 1.5 + water - (sun_el - 0.38).abs() * 2500.0 - (giant_el - 0.26).abs() * 4000.0 + (here - at(3.0)).clamp(0.0, 400.0) * 2.5;
        if score > best.0 {
            best = (score, up, flat);
        }
    }
    CACHE.set(Some((sys.seed, best.1, best.2)));
    (best.1, best.2)
}

/// Where a new flight begins.
pub fn start(sys: &System) -> (DVec3, DQuat) {
    Route::Hover.pose(sys, 0.0)
}

/// Point `dist` metres along the great circle from `up` towards `flat`.
fn along(up: DVec3, flat: DVec3, radius: f64, dist: f64) -> (DVec3, DVec3) {
    let a = dist / radius;
    (up * a.cos() + flat * a.sin(), flat * a.cos() - up * a.sin())
}

impl Route {
    pub fn pose(self, sys: &System, t: f64) -> (DVec3, DQuat) {
        let home = &sys.bodies[sys.home];
        let (up0, flat0) = viewpoint(sys);
        let r = home.radius();
        match self {
            Route::Hover => {
                let yaw = (t * 0.5).sin() * 1.2;
                let (dir, fwd) = (up0, flat0);
                let side = fwd.cross(dir);
                let f = fwd * yaw.cos() + side * yaw.sin();
                (home.position + dir * (r + home.ground(dir) + 190.0), look(f + dir * 0.02, dir))
            }
            Route::Lowland => {
                let speed = 420.0;
                let d = t * speed;
                // A smooth cruise height above the highest ground nearby.
                let w = 2600.0;
                let (mut h, mut sum) = (0.0, 0.0);
                let first = (d / w).floor() as i64 - 1;
                for k in first..first + 4 {
                    let x = (k as f64 * w - d) / w;
                    let weight = (1.0 - (x / 2.0).powi(2)).max(0.0).powi(2);
                    let top = (0..4).map(|j| home.ground(along(up0, flat0, r, k as f64 * w + j as f64 * w / 4.0).0)).fold(0.0, f64::max);
                    h += weight * top;
                    sum += weight;
                }
                let (dir, fwd) = along(up0, flat0, r, d);
                let bank = (t * 0.45).sin() * 0.22;
                let q = look(fwd - dir * 0.10, dir) * DQuat::from_rotation_z(bank);
                (home.position + dir * (r + h / sum + 260.0), q)
            }
            Route::Ascent | Route::Descent => {
                let t = if self == Route::Descent { 30.0 - t } else { t };
                let k = ease(t / 30.0);
                let alt = 300.0 * (r * 2.6 / 300.0f64).powf(k);
                let (dir, fwd) = along(up0, flat0, r, 30_000.0 * k + t * 120.0);
                let pitch = -1.25 * ease((t - 9.0) / 18.0) + 0.02;
                (home.position + dir * (r + home.ground(up0) + alt), look(fwd * pitch.cos() + dir * pitch.sin(), dir))
            }
            Route::Transfer => {
                let to = sys.bodies.iter().enumerate().filter(|(i, b)| *i != sys.home && b.kind == Kind::Terrain);
                let (_, b) = to.min_by(|x, y| (x.1.position - home.position).length().total_cmp(&(y.1.position - home.position).length())).unwrap();
                let gap = b.position - home.position;
                // Leave from and arrive at the facing sides.
                let (a_dir, b_dir) = (gap.normalize(), -gap.normalize());
                let a0 = home.position + a_dir * (r + home.ground(a_dir));
                let b0 = b.position + b_dir * (b.radius() + b.ground(b_dir));
                let full = (b0 - a0).length();
                // Height above each surface grows and shrinks exponentially.
                let h = |s: f64| 400.0 * (full * 0.5 / 400.0f64).powf(ease(s));
                let p = if t < 20.0 { a0 + a_dir * h(t / 20.0) } else { b0 + b_dir * h((40.0 - t) / 20.0) };
                let side = a_dir.any_orthonormal_vector();
                // One half turn: horizon, destination ahead, then its horizon right side up.
                let phi = (ease(t / 9.0) + ease((t - 31.0) / 9.0)) * std::f64::consts::FRAC_PI_2;
                (p, look(side * phi.cos() + a_dir * phi.sin(), a_dir * phi.cos() - side * phi.sin()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_stay_above_ground_and_move_smoothly() {
        let sys = System::new(1);
        for (name, route, len) in ALL {
            let mut last: Option<DQuat> = None;
            let n = (len * 30.0) as usize;
            for i in 0..=n {
                let (p, q) = route.pose(&sys, i as f64 / 30.0);
                assert!(p.is_finite() && q.is_finite(), "{name} at {i}");
                let b = &sys.bodies[sys.nearest(p)];
                let rel = p - b.position;
                let h = rel.length() - b.radius() - b.ground(rel.normalize());
                assert!(h > 20.0, "{name} at {:.1} s: {h:.0} m", i as f64 / 30.0);
                if let Some(l) = last {
                    assert!(l.angle_between(q).min(std::f64::consts::TAU - l.angle_between(q)) < 0.15, "{name} jerks at {:.2} s", i as f64 / 30.0);
                }
                last = Some(q);
            }
        }
    }
}
