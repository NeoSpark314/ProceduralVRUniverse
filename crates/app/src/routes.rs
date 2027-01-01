//! Standard flights. Each is a pure function of time, so every run shows the same views.
use crate::look;
use glam::{DQuat, DVec3};
use pvu_world::terrain::height_at;
use pvu_world::system::{fibonacci, sea_cover, Kind, System};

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
    /// Hovering at a place where the sun has just set.
    Dusk,
    /// Fast over the cloud sea, past giant rocks.
    Pillars,
    /// High above the cloud sea, looking down.
    Above,
    /// From orbit, with the rocks still standing out.
    Orbit,
    /// Inside a cave, looking out at a giant rock.
    Cave,
    /// Low along a river.
    River,
    /// Just above the ground, between the trees.
    Meadow,
}

pub const ALL: [(&str, Route, f64); 12] = [
    ("lowland", Route::Lowland, 30.0),
    ("ascent", Route::Ascent, 30.0),
    ("descent", Route::Descent, 30.0),
    ("transfer", Route::Transfer, 40.0),
    ("hover", Route::Hover, 12.0),
    ("dusk", Route::Dusk, 12.0),
    ("pillars", Route::Pillars, 30.0),
    ("above", Route::Above, 12.0),
    ("orbit", Route::Orbit, 12.0),
    ("cave", Route::Cave, 12.0),
    ("river", Route::River, 30.0),
    ("meadow", Route::Meadow, 20.0),
];

pub fn by_name(name: &str) -> Option<(Route, f64)> {
    ALL.iter().find(|r| r.0 == name).map(|r| (r.1, r.2))
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// A place to look from: direction from the planet centre, level view direction, and metres above sea level.
#[derive(Clone, Copy)]
struct View {
    up: DVec3,
    flat: DVec3,
    height: f64,
    /// Height and distance of the giant rock in view.
    rock: f64,
}

/// Looks for the best view of a cluster of giant rocks: sun low and from the side, overhang in profile,
/// companions beside the leader. For `dusk` the sun is just at the horizon.
fn viewpoint(sys: &System, dusk: bool) -> View {
    type Found = Option<(u64, View)>;
    thread_local!(static CACHE: [std::cell::Cell<Found>; 2] = const { [std::cell::Cell::new(None), std::cell::Cell::new(None)] });
    if let Some((s, v)) = CACHE.with(|c| c[dusk as usize].get()) {
        if s == sys.seed {
            return v;
        }
    }
    let home = &sys.bodies[sys.home];
    let (r, sun) = (home.radius(), (-home.position).normalize());
    let rocks = &sys.rocks.places;
    let sea = home.sea.unwrap_or(0.0);
    let (sun_want, sun_range) = if dusk { (0.03, -0.02..0.12) } else { (0.34, 0.2..0.55) };
    let mut best = (f64::MIN, View { up: DVec3::Y, flat: DVec3::X, height: sea + 700.0, rock: 7_000.0 });
    for (at, lead) in rocks.iter().enumerate().filter(|(_, l)| l.leader) {
        let sun_el = lead.dir.dot(sun).asin();
        if !sun_range.contains(&sun_el) {
            continue;
        }
        let near: Vec<_> = rocks.iter().enumerate().filter(|(i, l)| *i != at && l.dir.dot(lead.dir) > 0.97).map(|(_, l)| l).collect();
        let sun_flat = sun.reject_from(lead.dir).normalize();
        for k in 0..288 {
            let (turn, far) = ((k / 4) as f64 / 72.0, 1.0 + (k % 4) as f64 * 0.14);
            let turn = turn * std::f64::consts::TAU;
            let (x, y) = (lead.lean, lead.dir.cross(lead.lean));
            let out = x * turn.cos() + y * turn.sin();
            let up = (lead.dir * r + out * lead.height * far).normalize();
            let flat = (lead.dir - up * lead.dir.dot(up)).normalize();
            let side = flat.cross(up);
            let light = flat.dot(sun_flat);
            let mut score = lead.lean.dot(side).abs() * 12.0 - (light + 0.2).abs() * 7.0 - (sun_el - sun_want).abs() * 5.0;
            for l in &near {
                let to = (l.dir - up) * r;
                let (d, across) = (to.dot(flat), to.dot(side));
                let gap = d.hypot(across);
                // A dark one close by at the edge of the picture gives the scale.
                let free = gap - l.height * 0.19;
                if free < 350.0 {
                    score -= 20.0;
                } else if free < 1_800.0 && d > 0.0 && (0.62..1.05).contains(&(across / d).abs()) {
                    score += 9.0;
                }
                if d > 0.0 && d < lead.height * 5.0 {
                    let a = (across / d).abs();
                    // Beside the leader is good, in front of it is not.
                    score += if (0.25..0.75).contains(&a) { 1.6 } else { 0.0 } - if a < 0.22 && d < lead.height * far * 0.85 { 9.0 } else { 0.0 };
                }
            }
            score += (sea_cover(home, up).min(0.7) + sea_cover(home, lead.dir).min(0.7)) as f64 * 6.0;
            if score > best.0 {
                let height = (sea + 950.0).max(home.ground(up) + 250.0);
                best = (score, View { up, flat, height, rock: lead.height });
            }
        }
    }
    CACHE.with(|c| c[dusk as usize].set(Some((sys.seed, best.1))));
    best.1
}

/// Start and direction of a straight flight that passes the leader closely without touching any rock.
fn past_rocks(sys: &System, v: View) -> (DVec3, DVec3) {
    thread_local!(static CACHE: std::cell::Cell<Option<(u64, DVec3, DVec3)>> = const { std::cell::Cell::new(None) });
    if let Some((s, a, b)) = CACHE.get() {
        if s == sys.seed {
            return (a, b);
        }
    }
    let r = sys.bodies[sys.home].radius();
    let side = v.flat.cross(v.up);
    let start = along(v.up, -v.flat, r, v.rock * 1.2).0;
    let way = |offset: f64| {
        let aim = (v.up * r + v.flat * v.rock * 1.45 + side * v.rock * offset).normalize();
        (aim - start * aim.dot(start)).normalize()
    };
    let clear = |flat: DVec3| (0..=210).all(|i| !sys.rocks.solid(r, along(start, flat, r, i as f64 * 100.0).0 * (r + v.height + 500.0), 250.0));
    let flat = [0.62, -0.62, 0.8, -0.8, 1.0, -1.0, 1.3, -1.3, 1.7, -1.7].map(way).into_iter().find(|f| clear(*f)).unwrap_or(way(2.2));
    CACHE.set(Some((sys.seed, start, flat)));
    (start, flat)
}

/// The cave with the best light outside: direction of the rock, and where its mouth points.
fn cave(sys: &System) -> Option<&pvu_world::landmark::Landmark> {
    let home = &sys.bodies[sys.home];
    let sun = (-home.position).normalize();
    let score = |l: &pvu_world::landmark::Landmark| {
        let light = l.lean.dot(sun.reject_from(l.dir).normalize());
        -(l.dir.dot(sun).asin() - 0.34).abs() * 6.0 - (light + 0.3).abs() * 1.5 + sea_cover(home, l.dir).min(0.7) as f64 * 3.0
    };
    sys.rocks.places.iter().filter(|l| l.model % 4 == 3).max_by(|a, b| score(a).total_cmp(&score(b)))
}

/// Open country for a flight under and between the clouds, clear of giant rocks.
fn lowland(sys: &System) -> (DVec3, DVec3) {
    thread_local!(static CACHE: std::cell::Cell<Option<(u64, DVec3, DVec3)>> = const { std::cell::Cell::new(None) });
    if let Some((s, a, b)) = CACHE.get() {
        if s == sys.seed {
            return (a, b);
        }
    }
    let home = &sys.bodies[sys.home];
    let sun = (-home.position).normalize();
    let rocks = &sys.rocks.places;
    let mut best = (f64::MIN, DVec3::Y, DVec3::X);
    let n = 4_000;
    for i in 0..n {
        let up = fibonacci(i, n);
        let sun_el = up.dot(sun).asin();
        let c = height_at(&home.shape, home.seed, up);
        if !(0.25..0.9).contains(&sun_el) || !(5.0..700.0).contains(&c.height) || c.temperature < 0.5 {
            continue;
        }
        let flat = up.cross(sun).normalize();
        let way = [0.0, 4.0, 8.0, 12.0, 16.0, 20.0].map(|km| along(up, flat, home.radius(), km * 1000.0).0);
        let cover = way.iter().map(|d| sea_cover(home, *d) as f64).sum::<f64>() / 6.0;
        let clear = rocks.iter().flat_map(|l| way.map(|w| (w - l.dir).length() * home.radius())).fold(f64::MAX, f64::min);
        let dry = way.iter().filter(|d| (20.0..1_300.0).contains(&home.ground(**d))).count() as f64;
        let heights = way.map(|d| home.ground(d));
        let relief = heights.iter().fold(0.0, |a: f64, h| a.max(*h)) - heights.iter().fold(f64::MAX, |a: f64, h| a.min(*h));
        let score = (relief / 900.0).min(1.0) * 2.0 + dry * 0.6 + c.moisture as f64 - cover * 2.0 + (clear / 9_000.0).min(1.0) * 3.0 - (c.height as f64 / 700.0);
        if score > best.0 {
            best = (score, up, flat);
        }
    }
    CACHE.set(Some((sys.seed, best.1, best.2)));
    (best.1, best.2)
}

/// Metres between the points of a river's course.
const COURSE_STEP: f64 = 200.0;

/// The course of a river for a flight along it: directions from the planet centre.
fn river(sys: &System) -> std::rc::Rc<Vec<DVec3>> {
    type Found = Option<(u64, std::rc::Rc<Vec<DVec3>>)>;
    thread_local!(static CACHE: std::cell::RefCell<Found> = const { std::cell::RefCell::new(None) });
    if let Some(c) = CACHE.with_borrow(|c| c.as_ref().filter(|c| c.0 == sys.seed).map(|c| c.1.clone())) {
        return c;
    }
    let home = &sys.bodies[sys.home];
    let (r, sun) = (home.radius(), (-home.position).normalize());
    let at = |d: DVec3| height_at(&home.shape, home.seed, d);
    // Steps along the line where the distance to the river is zero.
    let follow = |from: DVec3, count: usize| {
        let (mut p, mut out) = (from, Vec::with_capacity(count));
        for _ in 0..count {
            let (x, y) = p.any_orthonormal_pair();
            let here = at(p);
            let e = 40.0 / r;
            let slope = (x * (at((p + x * e).normalize()).river - here.river) as f64 + y * (at((p + y * e).normalize()).river - here.river) as f64) / 40.0;
            let (size, to) = (slope.length().max(0.2), slope.normalize_or(x));
            p = (p - to * (here.river as f64 / size).clamp(-150.0, 150.0) / r).normalize();
            out.push(p);
            p = (p + p.cross(to) * (COURSE_STEP / r)).normalize();
        }
        out
    };
    let n = 12_000;
    let mut starts: Vec<(f64, DVec3)> = (0..n)
        .filter_map(|i| {
            let up = fibonacci(i, n);
            let c = at(up);
            let sun_el = up.dot(sun).asin();
            let fit = (0.3..1.0).contains(&sun_el) && c.river_half > 60.0 && c.river.abs() < 1_500.0 && c.temperature > 0.5 && c.height > 5.0;
            fit.then(|| (c.river_half as f64 / 200.0 + c.moisture as f64 - 3.0 * sea_cover(home, up) as f64, up))
        })
        .collect();
    starts.sort_by(|a, b| b.0.total_cmp(&a.0));
    let score = |c: &Vec<DVec3>| {
        c.iter().skip(5).step_by(6).enumerate().map(|(i, p)| {
            let (w, next) = (at(*p), c[(i * 6 + 6).min(c.len() - 1)]);
            let side = (next - *p).cross(*p).normalize_or_zero() * (1_400.0 / r);
            let walls = (home.ground((*p + side).normalize()) + home.ground((*p - side).normalize())) * 0.5 - home.ground(*p);
            let rock = sys.rocks.places.iter().map(|l| (l.dir - *p).length() * r).fold(f64::MAX, f64::min);
            (w.river_half > 40.0) as u32 as f64 + (walls / 350.0).clamp(0.0, 1.0) * 1.5 - 1.5 * sea_cover(home, *p) as f64 - 3.0 * (rock < 5_000.0) as u32 as f64
        }).sum::<f64>()
    };
    let best = starts.iter().take(60).map(|s| follow(s.1, 90)).max_by(|a, b| score(a).total_cmp(&score(b)));
    let best = std::rc::Rc::new(best.unwrap_or_else(|| follow(lowland(sys).0, 90)));
    CACHE.set(Some((sys.seed, best.clone())));
    best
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
        let view = viewpoint(sys, self == Route::Dusk);
        let (up0, flat0) = if matches!(self, Route::Lowland | Route::Meadow) { lowland(sys) } else { (view.up, view.flat) };
        let r = home.radius();
        match self {
            Route::Hover | Route::Dusk => {
                let yaw = (t * 0.5).sin() * 1.2;
                let (dir, fwd) = (up0, flat0);
                let side = fwd.cross(dir);
                let f = fwd * yaw.cos() + side * yaw.sin();
                (home.position + dir * (r + view.height), look(f + dir * 0.20, dir))
            }
            Route::Pillars => {
                // Past the leader on its open side, in a slight curve.
                let (start, flat) = past_rocks(sys, view);
                let (dir, fwd) = along(start, flat, r, t * 700.0);
                let lift = 350.0 * (t * 0.35).sin();
                let q = look(fwd + dir * (0.10 + 0.17 * (t * 0.35).cos() * 0.5), dir) * DQuat::from_rotation_z((t * 0.4).sin() * 0.2);
                (home.position + dir * (r + view.height + 500.0 + lift), q)
            }
            Route::Cave => {
                let Some(l) = cave(sys) else { return Route::Hover.pose(sys, t) };
                let side = l.lean.cross(l.dir);
                let sway = (t * 0.4).sin();
                let at = l.dir * (r + l.foot + l.height * (pvu_world::landmark::CAVE_FLOOR as f64 + 0.062)) + (l.lean * (-0.075 + 0.012 * t / 12.0) + side * 0.012 * sway) * l.height;
                (home.position + at, look(l.lean + l.dir * 0.03 + side * 0.10 * sway, l.dir))
            }
            Route::Above | Route::Orbit => {
                let (back, height, pitch) = if self == Route::Above { (2.2, 11_500.0, 0.42) } else { (7.0, 80_000.0, 0.95) };
                let (dir, fwd) = along(up0, -flat0, r, view.rock * back - t * 60.0);
                let fwd = -fwd;
                (home.position + dir * (r + height), look(fwd - dir * pitch, dir))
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
            Route::Meadow => {
                let d = t * 30.0;
                let (mut h, mut sum) = (0.0, 0.0);
                for k in -6..=6 {
                    let x = k as f64 / 7.0;
                    let weight = (1.0 - x * x).powi(2);
                    h += weight * home.ground(along(up0, flat0, r, d + k as f64 * 20.0).0);
                    sum += weight;
                }
                let (dir, fwd) = along(up0, flat0, r, d);
                let side = fwd.cross(dir);
                let yaw = (t * 0.3).sin() * 0.5;
                (home.position + dir * (r + h / sum + 9.0), look(fwd * yaw.cos() + side * yaw.sin() - dir * 0.10, dir))
            }
            Route::River => {
                let course = river(sys);
                // A moving average rounds the bends, for the way and for the height.
                let near = |d: f64, wide: f64| {
                    let (mut p, mut h, mut sum) = (DVec3::ZERO, 0.0, 0.0);
                    for (i, c) in course.iter().enumerate() {
                        let w = (1.0 - ((i as f64 * COURSE_STEP - d) / wide).powi(2)).max(0.0).powi(2);
                        if w > 0.0 {
                            p += *c * w;
                            h += home.ground(*c) * w;
                            sum += w;
                        }
                    }
                    (p.normalize(), h / sum)
                };
                let d = 900.0 + t * 420.0;
                let (dir, h) = near(d, 900.0);
                let ahead = near(d + 1_500.0, 1_100.0).0;
                let fwd = (ahead - dir).reject_from(dir).normalize();
                let turn = fwd.cross((near(d + 2_400.0, 1_100.0).0 - ahead).normalize()).dot(dir);
                let q = look(fwd - dir * 0.16, dir) * DQuat::from_rotation_z((turn * 0.5).clamp(-0.3, 0.3));
                (home.position + dir * (r + h + 210.0), q)
            }
            Route::Ascent | Route::Descent => {
                let t = if self == Route::Descent { 30.0 - t } else { t };
                let k = ease(t / 30.0);
                let alt = 300.0 * (r * 2.6 / 300.0f64).powf(k);
                let (dir, fwd) = along(up0, flat0, r, 30_000.0 * ease((t - 10.0) / 20.0));
                let pitch = -1.25 * ease((t - 9.0) / 18.0) + 0.02;
                (home.position + dir * (r + view.height - 300.0 + alt), look(fwd * pitch.cos() + dir * pitch.sin(), dir))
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
        for (sys, (name, route, len)) in [1, 39].map(System::new).iter().flat_map(|s| ALL.map(|r| (s, r))) {
            let mut last: Option<DQuat> = None;
            let n = (len * 30.0) as usize;
            for i in 0..=n {
                let (p, q) = route.pose(sys, i as f64 / 30.0);
                assert!(p.is_finite() && q.is_finite(), "{name} at {i}");
                let b = &sys.bodies[sys.nearest(p)];
                let rel = p - b.position;
                let h = rel.length() - b.radius() - b.ground(rel.normalize());
                assert!(!sys.rocks.solid(b.radius(), rel, 10.0) || sys.nearest(p) != sys.home, "{name} hits a rock at {i}");
                // The meadow flight is meant to be low: about 9 m, a little less over bumps.
                let least = if route == Route::Meadow { 5.0 } else { 20.0 };
                assert!(h > least, "{name} at {:.1} s: {h:.0} m", i as f64 / 30.0);
                if let Some(l) = last {
                    assert!(l.angle_between(q).min(std::f64::consts::TAU - l.angle_between(q)) < 0.15, "{name} jerks at {:.2} s", i as f64 / 30.0);
                }
                last = Some(q);
            }
        }
    }
}
