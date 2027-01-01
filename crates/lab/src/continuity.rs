//! Does the world hold still while its detail changes? Pops, shimmer and disagreement between the eyes.
//! Reports only: nothing here fails a build. See docs/CONTINUITY.md.
use crate::visible::{compare, light, luma, Map, Spot};
use crate::{gpu, read_pixels, save_png, target, Args, Gpu, FORMAT};
use glam::{DQuat, DVec3, Quat, Vec3};
use pvu_render::Variants;
use pvu_app::{routes, routes::Route, Engine, EyePose};

/// Steps per second of the fine replay: a headset's frame rate.
const FINE: f64 = 90.0;
/// Pixels per degree at the centre of a Quest 3.
const SHARP: f64 = 25.0;
type Light = Vec<[f32; 3]>;

/// One picture size and projection.
struct View {
    size: (u32, u32),
    pose: EyePose,
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    /// Drawn pixels per pixel that is compared, along one side.
    fine: u32,
}
impl View {
    fn new(g: &Gpu, size: (u32, u32), pose: EyePose) -> Self {
        let tex = target(g, size);
        Self { size, pose, fine: 1, view: tex.create_view(&Default::default()), tex }
    }
    /// Covers what both eyes see together.
    fn wide(g: &Gpu, width: u32) -> Self {
        let tan = [-1.38, 1.38, -1.19, 0.97];
        let height = (width as f32 * (tan[3] - tan[2]) / (tan[1] - tan[0])).round() as u32;
        Self::new(g, (width, height), EyePose { position: Vec3::ZERO, rotation: Quat::IDENTITY, tan })
    }
    /// The surroundings of a square, supersampled, and where the square is in there. The pixels that are
    /// compared stay those of the whole view.
    fn close_up(&self, g: &Gpu, s: Spot) -> (Self, Spot) {
        let area = (s.size * 2).max(64) as u32;
        let t = self.pose.tan;
        let px = [(t[1] - t[0]) / self.size.0 as f32, (t[3] - t[2]) / self.size.1 as f32];
        let align = |at: usize| (at as i32 + s.size as i32 / 2 - area as i32 / 2).div_euclid(s.size as i32) * s.size as i32;
        let (x, y) = (align(s.x), align(s.y));
        let tan = [t[0] + x as f32 * px[0], t[0] + (x + area as i32) as f32 * px[0], t[3] - (y + area as i32) as f32 * px[1], t[3] - y as f32 * px[1]];
        let fine = (256 / area).max(2);
        let v = Self { fine, ..Self::new(g, (area * fine, area * fine), EyePose { tan, ..self.pose }) };
        (v, Spot { x: (s.x as i32 - x) as usize, y: (s.y as i32 - y) as usize, size: s.size })
    }
    fn dims(&self) -> (usize, usize) {
        ((self.size.0 / self.fine) as usize, (self.size.1 / self.fine) as usize)
    }
    fn light(&self, rgba: &[u8]) -> Light {
        if self.fine == 1 { light(rgba) } else { shrink(&light(rgba), self.dims().0, self.fine as usize) }
    }
    /// Average size of a pixel in degrees.
    fn degrees(&self) -> f32 {
        (self.pose.tan[1].atan() - self.pose.tan[0].atan()).to_degrees() / self.dims().0 as f32
    }
    fn frame(&self, e: &mut Engine, (p, r): (DVec3, DQuat), dt: f64) {
        e.pilot.place(p, r);
        e.draw(dt, self.size, &[(&self.view, self.pose)]);
    }
}

/// What to fly and how to look at it.
struct Flight<'a> {
    g: &'a Gpu,
    route: Route,
    wide: View,
    tiny: View,
    /// Switch a variant at this time, to test the test: `plant=5.0:trees=off`.
    plant: Option<(f64, String)>,
    /// Variants to fly with, apart from the planted one.
    base: std::cell::Cell<Variants>,
}

/// Stays at one place until everything there is loaded and blended in.
fn settle(e: &mut Engine, tiny: &View, pose: (DVec3, DQuat)) {
    let mut calm = 0;
    e.next_pose = None;
    for _ in 0..80 {
        tiny.frame(e, pose, 0.1);
        let s = e.telemetry.last().unwrap();
        calm = if s.late == 0 && s.generated == 0 { calm + 1 } else { 0 };
        if calm > 6 {
            return;
        }
    }
}

/// The change of detail between two moments, and the two pictures of it.
struct Step {
    map: Map,
    old: Vec<u8>,
    new: Vec<u8>,
}

impl Flight<'_> {
    /// Loads the surroundings at `t` with the picture kept tiny, and lets all blending finish.
    fn load(&self, e: &mut Engine, t: f64) {
        self.plant(e, t);
        settle(e, &self.tiny, self.route.pose(&e.system, t));
    }

    fn plant(&self, e: &mut Engine, t: f64) {
        e.renderer.variants = self.base.get();
        if let Some((_, v)) = self.plant.as_ref().filter(|p| t >= p.0) {
            assert!(e.renderer.variants.apply(v).is_empty(), "unknown variant to plant: {v}");
        }
    }

    /// Arrives at `t` in flight, so that what is still loading or blending there is as it would be.
    fn approach(&self, e: &mut Engine, t: f64) {
        let n = 9;
        self.load(e, (t - n as f64 / FINE).max(0.0));
        for i in (0..n).rev() {
            self.tiny.frame(e, self.route.pose(&e.system, (t - i as f64 / FINE).max(0.0)), 1.0 / FINE);
        }
    }

    /// Calls `each` for `n` steps of length `dt` from `start`, with the change of detail in each step.
    fn fly(&self, e: &mut Engine, view: &View, start: f64, dt: f64, n: usize, mut each: impl FnMut(usize, Step)) {
        let at = |e: &Engine, t: f64| self.route.pose(&e.system, t);
        let eye = [(&view.view, view.pose)];
        let mut held: Option<Vec<u8>> = None;
        for i in 0..=n {
            let t = start + i as f64 * dt;
            self.plant(e, t);
            let next = at(e, t + dt);
            e.next_pose = Some(next);
            view.frame(e, at(e, t), if i == 0 { 1.0 / FINE } else { dt });
            if let Some(old) = held.take() {
                let new = read_pixels(self.g, &view.tex);
                let map = compare(&view.light(&old), &view.light(&new), view.dims(), view.degrees());
                each(i - 1, Step { map, old, new });
            }
            if i < n {
                e.hold(next, dt, view.size, &eye);
                held = Some(read_pixels(self.g, &view.tex));
            }
        }
        e.next_pose = None;
    }

    /// The largest jump within one frame at the headset's rate, between `start` and `start + len`. Narrows a long
    /// interval down first.
    fn jump(&self, e: &mut Engine, start: f64, len: f64) -> Jump {
        let frames = (len * FINE).round() as usize;
        if frames > 12 {
            let (part, mut maps) = (frames.div_ceil(6), Vec::new());
            self.approach(e, start);
            self.fly(e, &self.wide, start, part as f64 / FINE, 6, |_, s| maps.push(s.map));
            let (i, _) = sudden(&maps.iter().collect::<Vec<_>>()).iter().map(|s| s.1).enumerate().fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
            return self.jump(e, start + (i * part) as f64 / FINE, part as f64 / FINE);
        }
        let mut steps = Vec::new();
        self.approach(e, start);
        self.fly(e, &self.wide, start, 1.0 / FINE, frames, |_, s| steps.push(s));
        let maps: Vec<&Map> = steps.iter().map(|s| &s.map).collect();
        let (i, spot, size) = sudden(&maps).into_iter().enumerate().fold((0, 0, 0.0), |a, (i, (spot, v))| if v > a.2 { (i, spot, v) } else { a });
        let s = steps.swap_remove(i);
        Jump { kind: Kind::Pop, t: start + (i + 1) as f64 / FINE, size, seen: 0.0, spot: s.map.spot(spot), old: s.old, new: s.new }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// The change comes all at once, however slowly time passes.
    Pop,
    /// The change shrinks with the time step: something slides or swims while the head moves.
    Swim,
}

struct Jump {
    t: f64,
    kind: Kind,
    size: f32,
    /// Visibility when this step is repeated from a fresh start.
    seen: f32,
    spot: Spot,
    old: Vec<u8>,
    new: Vec<u8>,
}

/// For every step the place that changes most beyond what is usual there in the steps around it.
/// Gradual blending changes every step a little, so it cancels; a pop stands alone.
fn sudden(maps: &[&Map]) -> Vec<(usize, f32)> {
    (0..maps.len())
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(3), (i + 4).min(maps.len()));
            // Aliasing lives in the smallest squares, so a larger one wins at the same visibility.
            let mut best = (0, 0.0f32);
            let mut best_rank = 0.0f32;
            let mut around = Vec::with_capacity(7);
            for (k, &v) in maps[i].v.iter().enumerate() {
                let size = (maps[i].size(k) as f32).sqrt();
                if v * size <= best_rank {
                    continue;
                }
                around.clear();
                around.extend((lo..hi).filter(|j| *j != i).map(|j| maps[j].v[k]));
                around.sort_unstable_by(f32::total_cmp);
                let usual = around.get(around.len() / 2).copied().unwrap_or(0.0);
                if (v - usual) * size > best_rank {
                    (best, best_rank) = ((k, v - usual), (v - usual) * size);
                }
            }
            best
        })
        .collect()
}

/// Before, after and difference, side by side, around the place that jumps.
fn save_jump(path: &str, j: &Jump, (w, h): (usize, usize)) {
    let side = (j.spot.size * 4).clamp(160, 320).min(w).min(h);
    let corner = |at: usize, max: usize| (at + j.spot.size / 2).saturating_sub(side / 2).min(max - side);
    let (x0, y0) = (corner(j.spot.x, w), corner(j.spot.y, h));
    let mut out = Vec::with_capacity(side * side * 12);
    for y in y0..y0 + side {
        let row = (y * w + x0) * 4..(y * w + x0 + side) * 4;
        out.extend_from_slice(&j.old[row.clone()]);
        out.extend_from_slice(&j.new[row.clone()]);
        // The difference, four times stronger, on grey.
        out.extend(row.map(|i| if i % 4 == 3 { 255 } else { (128 + (j.new[i] as i32 - j.old[i] as i32) * 4).clamp(0, 255) as u8 }));
    }
    save_png(path, side as u32 * 3, side as u32, &out);
}

/// A window of `width` pixels in the middle of the view at a headset's sharpness. `fine` pixels for one,
/// moved by a part of a pixel.
fn sharp(g: &Gpu, width: u32, fine: u32, eye: Vec3, shift: [f32; 2]) -> View {
    let px = (1.0 / SHARP).to_radians().tan() as f32;
    let half = width as f32 * 0.5;
    let t = |s: f32| [(-half + s) * px, (half + s) * px];
    let (x, y) = (t(shift[0]), t(-shift[1]));
    View::new(g, (width * fine, width * fine), EyePose { position: eye, rotation: Quat::IDENTITY, tan: [x[0], x[1], y[0], y[1]] })
}

/// Draws a settled moment without letting time pass.
fn still(g: &Gpu, e: &mut Engine, v: &View) -> Light {
    let pose = (e.pilot.position, e.pilot.rotation);
    v.frame(e, pose, 0.0);
    light(&read_pixels(g, &v.tex))
}

fn shrink(v: &Light, width: usize, fine: usize) -> Light {
    let mut out = vec![[0.0; 3]; width * width];
    for (i, p) in v.iter().enumerate() {
        let (x, y) = (i % (width * fine), i / (width * fine));
        let o = &mut out[y / fine * width + x / fine];
        for k in 0..3 {
            o[k] += p[k] / (fine * fine) as f32;
        }
    }
    out
}

const SHIFTS: [[f32; 2]; 4] = [[0.0, 0.0], [0.5, 0.25], [0.25, 0.75], [0.75, 0.5]];

/// How much brightness flickers, in percent, when the head moves by parts of a pixel: the error against a
/// supersampled picture at four shifts, and how much that error varies. A steady error is not shimmer.
/// Also returns the same number for the supersampled picture against one with half as many samples a side.
fn shimmer(g: &Gpu, e: &mut Engine, width: u32) -> (f32, f32) {
    let w = width as usize;
    let mut errors: [Vec<Vec<f32>>; 2] = Default::default();
    for s in SHIFTS {
        let [one, half, full] = [1, 4, 8].map(|n| shrink(&still(g, e, &sharp(g, width, n, Vec3::ZERO, s)), w, n as usize));
        for (out, v) in errors.iter_mut().zip([&one, &half]) {
            out.push(v.iter().zip(&full).map(|(a, b)| (luma(*a) - luma(*b)) / (luma(*b) + 0.005)).collect());
        }
    }
    let flicker = |e: &[Vec<f32>]| {
        let n = e.len() as f32;
        let per_pixel = |i: usize| {
            let mean = e.iter().map(|v| v[i]).sum::<f32>() / n;
            e.iter().map(|v| (v[i] - mean).powi(2)).sum::<f32>() / n
        };
        ((0..w * w).map(per_pixel).sum::<f32>() / (w * w) as f32).sqrt() * 100.0
    };
    (flicker(&errors[0]), flicker(&errors[1]))
}

/// The part of the picture, in percent, where the eyes see different things: squares of 8 pixels in the left eye
/// that look visibly unlike every place in the right eye that stereo depth could match them to.
fn mismatch(g: &Gpu, e: &mut Engine, width: u32) -> f32 {
    let w = width as usize;
    let [l, r] = EyePose::stereo().map(|p| still(g, e, &sharp(g, width, 1, p.position, [0.0; 2])));
    unmatched(&l, &r, w)
}

fn unmatched(l: &Light, r: &Light, w: usize) -> f32 {
    const B: usize = 8;
    // The nearest thing worth matching is 4 m away.
    let reach = (0.063f64 / 4.0).atan().to_degrees() * SHARP;
    let reach = reach.ceil() as usize;
    let (mut bad, mut all) = (0, 0);
    for y in (0..w - B + 1).step_by(B) {
        for x in (reach.next_multiple_of(B)..w - B).step_by(B) {
            let pixels = || (0..B * B).map(|i| (x + i % B, y + i / B));
            let mean = pixels().map(|(x, y)| luma(l[y * w + x])).sum::<f32>() / (B * B) as f32;
            let texture = (pixels().map(|(x, y)| (luma(l[y * w + x]) - mean).powi(2)).sum::<f32>() / (B * B) as f32).sqrt();
            let best = (0..=reach * 2)
                .map(|half| {
                    // Disparity in half pixels; things in the right eye lie further left.
                    let (a, b) = (half / 2, half.div_ceil(2));
                    let other = |x: usize, y: usize| (luma(r[y * w + x - a]) + luma(r[y * w + x - b])) * 0.5;
                    (pixels().map(|(x, y)| (luma(l[y * w + x]) - other(x, y)).powi(2)).sum::<f32>() / (B * B) as f32).sqrt()
                })
                .fold(f32::MAX, f32::min);
            all += 1;
            bad += (best > 0.05 * (mean + 0.005) + 0.7 * texture) as u32;
        }
    }
    bad as f32 * 100.0 / all as f32
}

pub fn run(a: &Args) {
    let g = gpu();
    let started = std::time::Instant::now();
    let pick = a.get("route", "lowland");
    let names: Vec<&str> = if pick == "all" { routes::ALL.iter().map(|r| r.0).collect() } else { pick.split(';').collect() };
    let (width, hz, out) = (a.num("width", 512.0) as u32, a.num("hz", 10.0), a.get("out", "out/continuity"));
    let most = a.num("events", 3.0) as usize;
    // Jumps weaker than this are not worth a line.
    let least = a.num("min", 1.0) as f32;
    let plant = a.get("plant", "");
    println!("{:<9} {:>5} {:>6} {:>5} {:>8} {:>6}  worst jumps (strength @ seconds, cause, degrees wide)", "route", "pops", "worst", "swim", "shimmer", "eyes");
    for name in names {
        let (route, len) = routes::by_name(name).expect("unknown route");
        let f = Flight {
            g: &g,
            route,
            wide: View::wide(&g, width),
            tiny: View::wide(&g, 16),
            plant: plant.split_once(':').map(|(t, v)| (t.parse().expect("plant=SECONDS:VARIANT"), v.into())),
            base: a.settings().variants.into(),
        };
        let (from, to) = (a.num("from", 0.0), a.num("to", len).min(len));
        let mut e = Engine::new(&g.device, &g.queue, FORMAT, a.settings());
        e.cull_as = Some(f.wide.pose);

        // Coarse pass: where does the picture change more than around it?
        let mut maps = Vec::new();
        f.load(&mut e, from);
        f.fly(&mut e, &f.wide, from, 1.0 / hz, ((to - from) * hz).round() as usize, |_, s| maps.push(s.map));
        let mut found: Vec<(usize, f32)> = sudden(&maps.iter().collect::<Vec<_>>()).into_iter().enumerate().filter(|(_, s)| s.1 > least).map(|(i, s)| (i, s.1 * (maps[i].size(s.0) as f32).sqrt())).collect();
        found.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
        drop(maps);

        // Fine pass at the headset's frame rate. Then time slows down fivefold at each jump: a slide shrinks with
        // the step, a pop does not.
        let tries = found.len().min(most * 2 + 1);
        let mut jumps = Vec::new();
        for (i, _) in &found[..tries] {
            let mut j = f.jump(&mut e, from + *i as f64 / hz, 1.0 / hz);
            if j.size < least {
                continue;
            }
            let start = j.t - 1.0 / FINE;
            f.approach(&mut e, start);
            // Supersampled, so that an edge cannot jump just by reaching the next sample.
            let (close, spot) = f.wide.close_up(&g, j.spot);
            f.fly(&mut e, &close, start, 1.0 / FINE, 1, |_, s| j.seen = s.map.at(spot));
            f.approach(&mut e, start);
            let mut slow = 0.0f32;
            f.fly(&mut e, &close, start, 1.0 / FINE / 5.0, 5, |_, s| slow = slow.max(s.map.at(spot)));
            j.size = j.seen.max(slow);
            if j.size < least {
                continue;
            }
            if slow < j.size * 0.5 {
                j.kind = Kind::Swim;
            }
            jumps.push(j);
        }
        jumps.sort_unstable_by(|a, b| b.size.total_cmp(&a.size));
        let worst = |k: Kind| jumps.iter().filter(|j| j.kind == k).map(|j| j.size).fold(0.0, f32::max);
        let (pops, pop, swim) = (jumps.iter().filter(|j| j.kind == Kind::Pop).count(), worst(Kind::Pop), worst(Kind::Swim));
        // Pops first: they are the ones to fix.
        jumps.sort_by_key(|j| j.kind == Kind::Swim);
        jumps.truncate(most);

        // Leave out one part of the world at a time: the jump goes away with its cause.
        let all_on = f.base.get();
        let mut causes = Vec::new();
        for j in &jumps {
            let start = j.t - 1.0 / FINE;
            f.approach(&mut e, start);
            let (close, spot) = f.wide.close_up(&g, j.spot);
            let mut left = |part: &str| {
                let mut v = all_on;
                v.apply(part);
                f.base.set(v);
                let mut v = 0.0;
                f.fly(&mut e, &close, start, 1.0 / FINE, 1, |_, s| v = s.map.at(spot));
                v
            };
            // A jump that a fresh start does not repeat comes from what was loaded on the way.
            let whole = left("");
            let mut best = (if whole < j.size * 0.5 { "loading" } else { "ground/sky" }, whole * 0.5);
            for part in ["trees", "rocks", "sea", "banks"] {
                let v = left(&format!("{part}=off"));
                if v < best.1 {
                    best = (part, v);
                }
            }
            causes.push(best.0);
            f.base.set(all_on);
        }
        let mut text = Vec::new();
        for (j, c) in jumps.iter().zip(&causes) {
            save_jump(&format!("{out}/{name}-{:.2}.png", j.t), j, f.wide.dims());
            text.push(format!("{} {:.1}@{:.2} {c} {:.1}", if j.kind == Kind::Pop { "pop" } else { "swim" }, j.size, j.t, j.spot.size as f32 * f.wide.degrees()));
        }

        // Still moments: aliasing and the two eyes.
        e.cull_as = None;
        let moments = a.num("moments", 3.0) as usize;
        let (mut flicker, mut check, mut eyes) = (0.0f32, 0.0f32, 0.0f32);
        for i in 0..moments {
            let p = route.pose(&e.system, from + (to - from) * (i as f64 + 0.5) / moments as f64);
            settle(&mut e, &f.tiny, p);
            let (s, c) = shimmer(&g, &mut e, 256);
            (flicker, check) = (flicker.max(s), check.max(c));
            eyes = eyes.max(mismatch(&g, &mut e, 256));
        }
        let more = if found.len() > tries { "+" } else { "" };
        println!(
            "{name:<9} {:>5} {:>6.1} {:>5.1} {:>8} {:>5.1}%  {}",
            format!("{pops}{more}"),
            pop,
            swim,
            format!("{flicker:.1}%{}", if check > flicker * 0.3 { "?" } else { "" }),
            eyes,
            if text.is_empty() { "-".into() } else { text.join(" | ") }
        );
    }
    println!("{:.0} s. Before and after pictures: {out}/ROUTE-SECONDS.png", started.elapsed().as_secs_f32());
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: usize = 128;

    fn wall(shift: usize) -> Light {
        // A rough wall, seen `shift` pixels further left.
        (0..W * W).map(|i| [0.2 + 0.1 * (((i % W + shift) * 3 / 7 + i / W / 5) * 7919 % 13) as f32 / 13.0; 3]).collect()
    }

    #[test]
    fn eyes_agree_on_depth_but_not_on_something_only_one_sees() {
        assert_eq!(unmatched(&wall(0), &wall(6), W), 0.0);
        let mut r = wall(6);
        for y in 40..72 {
            r[y * W + 40..y * W + 72].fill([0.8; 3]);
        }
        let bad = unmatched(&wall(0), &r, W);
        assert!((4.0..20.0).contains(&bad), "{bad} %");
    }
}
