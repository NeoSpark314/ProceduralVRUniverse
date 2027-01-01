//! Detail selection and streaming. Decides which patches to draw and which to generate.
//! Knows nothing about the GPU: a patch is a slot number plus bounds.
//!
//! Rules it guarantees:
//! - a patch is replaced by its children only when all four are ready, so holes cannot appear;
//! - newly shown children start in their parent's shape and blend in, so late data never pops;
//! - at most `budget` patches are requested per frame.
use glam::{DVec3, Vec3, Vec4};
use pvu_world::cube::{PatchFrame, PatchId};

pub const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub slots: u32,
    /// A patch is refined when closer than `range` times its children's edge length.
    /// Neighbouring levels must not meet before they have finished morphing:
    /// 1 + 2.83 / range has to stay below 2 * MORPH_START.
    pub range: f64,
    pub max_level: u8,
    /// New patches per frame.
    pub budget: usize,
    /// Patches requested but not yet ready.
    pub max_in_flight: usize,
    /// Seconds for late patches to blend in.
    pub fade: f32,
    /// Patches about this many metres wide carry trees and rocks.
    pub scatter_edge: f64,
    /// How far they are drawn.
    pub scatter_range: f64,
    pub max_scatter: usize,
    /// Trees and their shadows reach this far beyond the ground they stand on, in metres.
    pub scatter_margin: f32,
    /// Wider cells carry groves, which take over where single trees end.
    pub grove_edge: f64,
    pub grove_range: f64,
    pub max_groves: usize,
    /// The smallest cells carry what covers the ground close by: grass, flowers and stones.
    pub near_edge: f64,
    pub near_range: f64,
    pub max_near: usize,
    /// Seconds of flight to look ahead.
    pub look_ahead: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self { slots: 2048, range: 3.6, max_level: 15, budget: 16, max_in_flight: 64, fade: 0.4, look_ahead: 0.6, scatter_edge: 300.0, scatter_range: 1750.0, max_scatter: 96, scatter_margin: 130.0, grove_edge: 1200.0, grove_range: 6000.0, max_groves: 64, near_edge: 75.0, near_range: 420.0, max_near: 64 }
    }
}

/// Trees can borrow ground that is this many levels coarser than their cells.
const MAX_COARSER: u8 = 2;
/// Fraction of a level's range where morphing starts.
pub const MORPH_START: f32 = 0.9;

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Free,
    Pending,
    Ready,
}

/// Box and sphere around a patch, relative to the planet centre.
#[derive(Clone, Copy, Default)]
struct Bounds {
    center: DVec3,
    /// Box axes scaled by their half lengths.
    axes: [Vec3; 3],
    radius: f64,
}

impl Bounds {
    fn new(f: &PatchFrame, radius: f64, min_h: f32, max_h: f32) -> Self {
        let (lo, hi) = (radius + min_h as f64, radius + max_h as f64);
        let x = (f.dir_at(1.0, 0.5) - f.dir_at(0.0, 0.5)).normalize();
        let z = f.dir;
        let y = z.cross(x).normalize();
        let x = y.cross(z);
        // Corners and edge middles at both heights, plus the centre, which bulges outwards.
        let (mut a, mut b) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
        let mut add = |p: DVec3| {
            let q = DVec3::new(p.dot(x), p.dot(y), p.dot(z));
            a = a.min(q);
            b = b.max(q);
        };
        for i in 0..9 {
            let d = f.dir_at((i % 3) as f64 * 0.5, (i / 3) as f64 * 0.5);
            add(d * lo);
            add(d * hi);
        }
        let (m, h) = ((a + b) * 0.5, (b - a) * 0.5 * 1.01);
        Self {
            center: x * m.x + y * m.y + z * m.z,
            axes: [(x * h.x).as_vec3(), (y * h.y).as_vec3(), (z * h.z).as_vec3()],
            radius: h.length(),
        }
    }
    /// `margin`: how far things on the patch can stick out of its box.
    fn in_view(&self, ctx: &Ctx, margin: f32) -> bool {
        let c = (self.center - ctx.cam).as_vec3().extend(1.0);
        let reach = |p: &Vec4| self.axes.iter().map(|a| p.truncate().dot(*a).abs()).sum::<f32>();
        ctx.views.is_empty() || ctx.views.iter().any(|v| v.iter().all(|p| p.dot(c) > -reach(p) - margin))
    }
}

struct Node {
    id: PatchId,
    frame: PatchFrame,
    state: State,
    parent: u32,
    children: [u32; 4],
    min_h: f32,
    max_h: f32,
    bounds: Bounds,
    /// Its four quarters, in the order of `PatchId::child`.
    quarters: [(PatchFrame, Bounds); 4],
    last_used: u64,
    /// When the children were last shown, and since when without a break.
    split_frame: u64,
    split_time: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Quarter {
    Hidden,
    Full,
    Coarse,
}

/// A patch to draw this frame.
#[derive(Clone, Copy, Debug)]
pub struct DrawPatch {
    pub slot: u32,
    /// For trees: the corner and size of this cell within the patch that holds its ground.
    pub part: [f32; 3],
    pub id: PatchId,
    pub frame: PatchFrame,
    /// Patch centre (on the sea-level sphere) relative to the head.
    pub center: Vec3,
    /// Distance where the patch has fully become its parent's shape.
    pub morph_end: f32,
    /// For each quarter: is it in view, and does it still have its parent's shape as a whole? Then every second
    /// vertex is enough.
    pub quarters: [Quarter; 4],
    /// 0 = still shaped like the parent, 1 = fully blended in.
    pub fade: f32,
    pub distance: f32,
    pub min_h: f32,
    pub max_h: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Request {
    pub slot: u32,
    pub id: PatchId,
    pub frame: PatchFrame,
}

/// A view frustum relative to the head: points with dot(plane, p) >= 0 are inside.
pub type Planes = [Vec4; 4];

#[derive(Clone, Copy, Default, Debug)]
pub struct Stats {
    pub drawn: u32,
    pub resident: u32,
    pub in_flight: u32,
    pub requested: u32,
    /// Visible patches drawn coarser than wanted because data was late.
    pub late: u32,
    pub evicted: u32,
}

pub struct Streamer {
    cfg: Config,
    radius: f64,
    nodes: Vec<Node>,
    free: Vec<u32>,
    roots: [u32; 6],
    frame_no: u64,
    time: f64,
    in_flight: usize,
    paused: bool,
    wanted: Vec<(f64, u32, u32)>,
    pub draws: Vec<DrawPatch>,
    /// Patches that carry trees, nearest first. Always from one level, so trees never move.
    pub scatter: Vec<DrawPatch>,
    pub groves: Vec<DrawPatch>,
    pub near: Vec<DrawPatch>,
    /// Level and range of the cells for trees, for groves, and for what is near.
    rings: [(u8, f64); 3],
    pub requests: Vec<Request>,
    pub stats: Stats,
}

struct Ctx<'a> {
    /// Camera relative to the planet centre.
    cam: DVec3,
    cam_dir: DVec3,
    ahead: DVec3,
    views: &'a [Planes],
    horizon: f64,
}

impl Streamer {
    pub fn new(cfg: Config, radius: f64, min_spacing: f64) -> Self {
        let mut cfg = cfg;
        let face = radius * std::f64::consts::FRAC_PI_2 / pvu_world::cube::GRID as f64;
        cfg.max_level = cfg.max_level.min((face / min_spacing).log2().round() as u8);
        let mut s = Self {
            cfg,
            radius,
            nodes: Vec::with_capacity(cfg.slots as usize),
            free: (0..cfg.slots).rev().collect(),
            roots: [NONE; 6],
            frame_no: 0,
            time: 0.0,
            in_flight: 0,
            paused: false,
            wanted: Vec::with_capacity(1024),
            draws: Vec::with_capacity(1024),
            scatter: Vec::with_capacity(256),
            groves: Vec::with_capacity(256),
            near: Vec::with_capacity(256),
            rings: [(cfg.scatter_edge, cfg.scatter_range), (cfg.grove_edge, cfg.grove_range), (cfg.near_edge, cfg.near_range)].map(|(edge, range)| ((radius * std::f64::consts::FRAC_PI_2 / edge).log2().round() as u8, range)),
            requests: Vec::with_capacity(cfg.budget + 6),
            stats: Stats::default(),
        };
        for _ in 0..cfg.slots {
            s.nodes.push(Node {
                id: PatchId::root(0),
                frame: PatchFrame::new(PatchId::root(0)),
                state: State::Free,
                parent: NONE,
                children: [NONE; 4],
                min_h: 0.0,
                max_h: 0.0,
                bounds: Bounds::default(),
                quarters: [(PatchFrame::new(PatchId::root(0)), Bounds::default()); 4],
                last_used: 0,
                split_frame: 0,
                split_time: 0.0,
            });
        }
        s
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight
    }
    /// While paused, nothing new is requested; patches already on their way still arrive.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Edge length of a patch in metres.
    pub fn edge(&self, level: u8) -> f64 {
        self.radius * std::f64::consts::FRAC_PI_2 / (1u64 << level) as f64
    }
    fn range(&self, level: u8) -> f64 {
        self.cfg.range * self.edge(level)
    }

    /// Reports a finished patch with its height bounds.
    pub fn complete(&mut self, slot: u32, min_h: f32, max_h: f32) {
        let n = &mut self.nodes[slot as usize];
        debug_assert_eq!(n.state, State::Pending);
        n.state = State::Ready;
        n.min_h = min_h;
        n.max_h = max_h;
        n.bounds = Bounds::new(&n.frame, self.radius, min_h, max_h);
        n.quarters = std::array::from_fn(|k| {
            let f = PatchFrame::new(n.id.child(k as u32));
            (f, Bounds::new(&f, self.radius, min_h, max_h))
        });
        self.in_flight -= 1;
    }

    /// `cam`: head position relative to the planet centre. Fills `draws` and `requests`.
    pub fn update(&mut self, cam: DVec3, velocity: DVec3, time: f64, views: &[Planes]) {
        self.frame_no += 1;
        self.time = time;
        self.draws.clear();
        self.scatter.clear();
        self.groves.clear();
        self.near.clear();
        self.requests.clear();
        self.wanted.clear();
        self.stats = Stats::default();

        let cam_r = cam.length();
        let horizon = (self.radius / cam_r.max(self.radius)).acos();
        // Never look further ahead than the height allows to matter.
        let step = (velocity * self.cfg.look_ahead).clamp_length_max((cam_r - self.radius).abs().max(50.0));
        let ctx = Ctx { cam, cam_dir: cam / cam_r, ahead: cam + step, views, horizon };

        for face in 0..6 {
            if self.roots[face] == NONE {
                if self.paused {
                    return;
                }
                self.roots[face] = self.alloc(PatchId::root(face as u8), NONE).expect("pool smaller than six roots");
            }
            let r = self.roots[face];
            self.nodes[r as usize].last_used = self.frame_no;
            if self.nodes[r as usize].state == State::Ready {
                self.visit(r, &ctx, 1.0);
            }
        }
        self.issue_requests();
        // Near patches first, so hidden pixels are rejected early.
        self.draws.sort_unstable_by(|a, b| a.distance.total_cmp(&b.distance));
        for (list, most) in [(&mut self.scatter, self.cfg.max_scatter), (&mut self.groves, self.cfg.max_groves), (&mut self.near, self.cfg.max_near)] {
            list.sort_unstable_by(|a, b| a.distance.total_cmp(&b.distance));
            list.truncate(most);
        }
        self.stats.drawn = self.draws.len() as u32;
        self.stats.resident = self.cfg.slots - self.free.len() as u32;
        self.stats.in_flight = self.in_flight as u32;
    }

    /// (distance, closest direction) from `cam` to the patch's surface.
    fn distance(&self, n: &Node, cam: DVec3) -> (f64, DVec3) {
        self.distance_to(&n.frame, &n.bounds, n, cam)
    }
    fn distance_to(&self, frame: &PatchFrame, bounds: &Bounds, n: &Node, cam: DVec3) -> (f64, DVec3) {
        let r = cam.length();
        let (lo, hi) = (self.radius + n.min_h as f64, self.radius + n.max_h as f64);
        match frame.closest_dir(cam / r) {
            // Seen from the side, the nearest point of a mountain is not its top.
            Some(d) => ((cam - d * d.dot(cam).clamp(lo, hi)).length() * 0.98, d),
            None => {
                (((cam - bounds.center).length() - bounds.radius).max(0.0), frame.dir)
            }
        }
    }

    fn visible(&self, n: &Node, ctx: &Ctx, closest: DVec3, margin: f32) -> bool {
        self.above_horizon(n, ctx, closest) && n.bounds.in_view(ctx, margin)
    }
    fn above_horizon(&self, n: &Node, ctx: &Ctx, closest: DVec3) -> bool {
        // Below the horizon: even the highest point is hidden by the sea-level sphere.
        let top = (self.radius / (self.radius + n.max_h as f64)).acos();
        let ang = closest.dot(ctx.cam_dir).clamp(-1.0, 1.0).acos();
        ang <= ctx.horizon + top + 1e-4
    }

    fn visit(&mut self, i: u32, ctx: &Ctx, fade: f32) {
        let n = &self.nodes[i as usize];
        let (dist, closest) = self.distance(n, ctx.cam);
        let vis = self.visible(n, ctx, closest, 0.0);
        let trees = dist < self.rings[1].1 && (vis || self.visible(n, ctx, closest, self.cfg.scatter_margin));
        let (level, n_id) = (n.id.level, n.id);
        let child_range = self.range(level + 1);
        for (k, (cell, range)) in self.rings.into_iter().enumerate() {
            if level == cell && trees && dist < range {
                let d = self.draw(i, ctx, 1.0, dist, range);
                [&mut self.scatter, &mut self.groves, &mut self.near][k].push(d);
            }
        }
        let may_split = level < self.cfg.max_level;
        let split = may_split && dist < child_range;
        // Beyond the horizon nothing can come into view by turning the head.
        let below = closest.dot(ctx.cam_dir).clamp(-1.0, 1.0).acos() > ctx.horizon + 0.35;
        // Trees want ground of their own level even where the terrain is drawn coarser. Otherwise they would come and
        // go with its level of detail.
        let planted = self.rings.iter().any(|(cell, range)| level < *cell && level + MAX_COARSER >= *cell && dist < range * 1.05);
        let soon = may_split && !below && (split || planted || self.distance(n, ctx.ahead).0 < child_range * 1.08);

        if split || soon {
            let kids = self.nodes[i as usize].children;
            let mut ready = true;
            for (k, &c) in kids.iter().enumerate() {
                if c == NONE {
                    ready = false;
                    let p = dist / child_range + if vis { 0.0 } else { 4.0 } + if split { 0.0 } else { 2.0 };
                    self.wanted.push((p + level as f64 * 0.05, i, k as u32));
                } else {
                    let kid = &mut self.nodes[c as usize];
                    kid.last_used = self.frame_no;
                    ready &= kid.state == State::Ready;
                }
            }
            if split && ready {
                let n = &mut self.nodes[i as usize];
                if n.split_frame + 1 != self.frame_no {
                    // On time, the children still have their parent's shape and morph with distance. Only late ones
                    // blend over time: until they catch up, they do not match their neighbours.
                    n.split_time = if dist > child_range * 0.985 { f64::NEG_INFINITY } else { self.time };
                }
                n.split_frame = self.frame_no;
                let f = (((self.time - n.split_time) as f32) / self.cfg.fade).clamp(0.0, 1.0);
                for c in kids {
                    self.visit(c, ctx, f);
                }
                return;
            }
            if split && vis {
                self.stats.late += 1;
            }
        }
        if vis {
            let end = if level == 0 { f64::from(f32::MAX) } else { self.range(level) };
            let d = self.draw(i, ctx, fade, dist, end);
            self.draws.push(DrawPatch { quarters: self.quarters(i, ctx, end), ..d });
        }
        if trees {
            for (k, (cell, range)) in self.rings.into_iter().enumerate() {
                if level < cell && level + MAX_COARSER >= cell && dist < range {
                    self.scatter_coarse(i, n_id, [0.0, 0.0, 1.0], ctx, k);
                }
            }
        }
    }

    /// Trees stand on cells of one size. Where the terrain is coarser than that, their own patches are loaded but
    /// not drawn. Until they are there, each cell borrows its part of the coarser one.
    fn scatter_coarse(&mut self, i: u32, id: PatchId, part: [f32; 3], ctx: &Ctx, k: usize) {
        let (cell, range) = self.rings[k];
        let frame = PatchFrame::new(id);
        let n = &self.nodes[i as usize];
        let bounds = Bounds::new(&frame, self.radius, n.min_h, n.max_h);
        let dist = ((ctx.cam - bounds.center).length() - bounds.radius).max(0.0);
        if dist > range || !bounds.in_view(ctx, self.cfg.scatter_margin) {
            return;
        }
        if id.level < cell {
            let half = part[2] * 0.5;
            for q in 0..4 {
                let c = id.child(q);
                let own = if part[2] == 1.0 { self.nodes[i as usize].children[q as usize] } else { NONE };
                if own != NONE && self.nodes[own as usize].state == State::Ready {
                    self.nodes[own as usize].last_used = self.frame_no;
                    self.scatter_coarse(own, c, [0.0, 0.0, 1.0], ctx, k);
                    continue;
                }
                self.scatter_coarse(i, c, [part[0] + half * (c.x & 1) as f32, part[1] + half * (c.y & 1) as f32, half], ctx, k);
            }
            return;
        }
        let d = DrawPatch { id, frame, part, center: (frame.dir * self.radius - ctx.cam).as_vec3(), ..self.draw(i, ctx, 1.0, dist, range) };
        [&mut self.scatter, &mut self.groves, &mut self.near][k].push(d);
    }

    fn quarters(&self, i: u32, ctx: &Ctx, end: f64) -> [Quarter; 4] {
        let n = &self.nodes[i as usize];
        n.quarters.each_ref().map(|(frame, bounds)| {
            let (dist, closest) = self.distance_to(frame, bounds, n, ctx.cam);
            if !bounds.in_view(ctx, 0.0) || !self.above_horizon(n, ctx, closest) {
                Quarter::Hidden
            } else if dist > end {
                Quarter::Coarse
            } else {
                Quarter::Full
            }
        })
    }

    fn draw(&self, i: u32, ctx: &Ctx, fade: f32, dist: f64, end: f64) -> DrawPatch {
        let n = &self.nodes[i as usize];
        DrawPatch {
            slot: i,
            part: [0.0, 0.0, 1.0],
            id: n.id,
            frame: n.frame,
            center: (n.frame.dir * self.radius - ctx.cam).as_vec3(),
            quarters: [Quarter::Full; 4],
            morph_end: end as f32,
            fade,
            distance: dist as f32,
            min_h: n.min_h,
            max_h: n.max_h,
        }
    }

    fn issue_requests(&mut self) {
        let room = self.cfg.max_in_flight.saturating_sub(self.in_flight).min(self.cfg.budget);
        if self.wanted.is_empty() || room == 0 || self.paused {
            return;
        }
        let mut wanted = std::mem::take(&mut self.wanted);
        wanted.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        if self.free.len() < room {
            self.evict(room * 4);
        }
        for &(_, parent, k) in wanted.iter().take(room) {
            let id = self.nodes[parent as usize].id.child(k);
            match self.alloc(id, parent) {
                Some(c) => self.nodes[parent as usize].children[k as usize] = c,
                None => break,
            }
        }
        self.wanted = wanted;
    }

    fn alloc(&mut self, id: PatchId, parent: u32) -> Option<u32> {
        let slot = self.free.pop()?;
        let frame = PatchFrame::new(id);
        let n = &mut self.nodes[slot as usize];
        *n = Node {
            id,
            frame,
            state: State::Pending,
            parent,
            children: [NONE; 4],
            min_h: 0.0,
            max_h: 0.0,
            bounds: Bounds::default(),
            quarters: n.quarters,
            last_used: self.frame_no,
            split_frame: 0,
            split_time: 0.0,
        };
        self.requests.push(Request { slot, id, frame });
        self.in_flight += 1;
        self.stats.requested += 1;
        Some(slot)
    }

    /// Frees the patches unused for longest. Only leaves go, so the tree stays whole.
    fn evict(&mut self, count: usize) {
        let now = self.frame_no;
        let mut old: Vec<(u64, u32)> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.state == State::Ready && n.last_used + 1 < now && n.parent != NONE && n.children == [NONE; 4])
            .map(|(i, n)| (n.last_used, i as u32))
            .collect();
        old.sort_unstable();
        for &(_, i) in old.iter().take(count) {
            let p = self.nodes[i as usize].parent;
            for c in &mut self.nodes[p as usize].children {
                if *c == i {
                    *c = NONE;
                }
            }
            self.nodes[i as usize].state = State::Free;
            self.free.push(i);
            self.stats.evicted += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: f64 = 200_000.0;

    fn settle(s: &mut Streamer, cam: DVec3) {
        for f in 0..400 {
            s.update(cam, DVec3::ZERO, f as f64, &[]);
            let r: Vec<_> = s.requests.iter().map(|r| r.slot).collect();
            let idle = r.is_empty();
            for slot in r {
                s.complete(slot, 0.0, 2000.0);
            }
            if idle && s.stats.late == 0 && f > 3 {
                return;
            }
        }
        panic!("never settled: {:?}", s.stats);
    }

    #[test]
    fn covers_visible_surface_exactly_once() {
        let mut s = Streamer::new(Config::default(), R, 0.3);
        let cam = DVec3::new(0.3, 0.5, 0.9).normalize() * (R + 500.0);
        settle(&mut s, cam);
        // Sample points within the horizon: each lies in exactly one drawn patch.
        let up = cam.normalize();
        let side = up.any_orthonormal_vector();
        for i in 0..500 {
            let a = i as f64 * 0.7;
            let d = (i as f64 / 500.0).powi(3) * 0.06;
            let p = (up + (side * a.cos() + up.cross(side) * a.sin()) * d).normalize();
            let hits = s.draws.iter().filter(|q| q.frame.closest_dir(p).is_some_and(|c| (c - p).length() < 1e-12)).count();
            assert!((1..=2).contains(&hits), "{hits} patches at {i}"); // 2 only on a shared edge
        }
    }

    #[test]
    fn neighbours_differ_by_at_most_one_level_when_settled() {
        let mut s = Streamer::new(Config::default(), R, 0.3);
        settle(&mut s, DVec3::new(0.2, 0.9, 0.35).normalize() * (R + 50.0));
        let find = |p: DVec3| s.draws.iter().find(|q| q.frame.closest_dir(p).is_some_and(|c| (c - p).length() < 1e-9)).map(|q| q.id.level);
        for q in &s.draws {
            for (a, b) in [(-0.01, 0.5), (1.01, 0.5), (0.5, -0.01), (0.5, 1.01)] {
                if let Some(l) = find(q.frame.dir_at(a, b)) {
                    assert!((l as i32 - q.id.level as i32).abs() <= 1, "{:?} next to level {l}", q.id);
                }
            }
        }
    }

    #[test]
    fn culling_keeps_everything_in_view() {
        let mut s = Streamer::new(Config::default(), R, 0.3);
        let up = DVec3::new(0.1, 0.4, 0.9).normalize();
        let cam = up * (R + 900.0);
        settle(&mut s, cam);
        let side = up.any_orthonormal_vector();
        // A narrow pyramid looking 30 degrees below the horizon.
        let f = (side * 0.866 - up * 0.5).as_vec3();
        let x = f.cross(up.as_vec3()).normalize();
        let y = x.cross(f);
        let planes: Planes = [f * 0.5 + x, f * 0.5 - x, f * 0.5 + y, f * 0.5 - y].map(|p| p.normalize().extend(0.0));
        let all: Vec<_> = s.draws.iter().map(|d| (d.id, d.frame)).collect();
        s.update(cam, DVec3::ZERO, 1e6, &[planes]);
        let kept: std::collections::HashSet<_> = s.draws.iter().map(|d| d.id).collect();
        for (id, frame) in &all {
            for i in 0..25 {
                let p = (frame.dir_at((i % 5) as f64 / 4.0, (i / 5) as f64 / 4.0) * (R + 1000.0) - cam).as_vec3().extend(1.0);
                if planes.iter().all(|q| q.dot(p) > 0.0) {
                    assert!(kept.contains(id), "{id:?} is in view but was culled");
                }
            }
        }
        // The view is wide and points at the densest part, so about half stays.
        assert!(kept.len() * 5 < all.len() * 3, "{} of {} kept", kept.len(), all.len());
    }

    #[test]
    fn pool_never_overflows_in_fast_flight() {
        let mut s = Streamer::new(Config { slots: 1200, ..Default::default() }, R, 0.3);
        let mut queue = std::collections::VecDeque::new();
        for f in 0..3000 {
            let a = f as f64 * 4e-5;
            let alt = 800.0 + 700.0 * (f as f64 * 0.01).sin();
            let cam = DVec3::new(a.cos(), 0.2, a.sin()).normalize() * (R + alt);
            s.update(cam, DVec3::new(-a.sin(), 0.0, a.cos()) * 700.0, f as f64 / 90.0, &[]);
            queue.push_back(s.requests.iter().map(|r| r.slot).collect::<Vec<_>>());
            if queue.len() > 3 {
                for slot in queue.pop_front().unwrap() {
                    s.complete(slot, 0.0, 100.0);
                }
            }
            assert!(s.stats.requested as usize <= s.cfg.budget + 6);
            assert!(s.stats.resident <= 1200);
        }
        assert!(s.stats.drawn > 20);
    }
}
