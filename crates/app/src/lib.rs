//! Ties the modules together: flight, streaming, rendering, and measurement.
pub mod pilot;
pub mod routes;
pub mod telemetry;

use glam::{DQuat, DVec3, Quat, Vec3};
use pilot::{Input, Pilot};
use pvu_render::{Eye, EyeView, Frame, Renderer, Variants};
use pvu_stream::{Config, DrawPatch, Streamer};
use pvu_world::style::Style;
use pvu_world::system::{sea_cover_fine, Body, Kind, System};
use routes::Route;
use telemetry::{Sample, Telemetry};
use web_time::Instant;

pub const NEAR: f32 = 0.1;
/// Terrain and atmosphere take over from the distant-planet view at this many radii.
const ACTIVE_RANGE: f64 = 40.0;
/// Over this part of the way closer a planet's ground and air replace its picture from afar. It takes
/// `ARRIVAL_TIME` seconds at least, counted from the moment the ground is there.
const ARRIVAL: f64 = 0.4;
const ARRIVAL_TIME: f64 = 0.7;

/// Position and projection of one eye in the ship's seat. Metres; -Z is forward.
#[derive(Clone, Copy, Debug)]
pub struct EyePose {
    pub position: Vec3,
    pub rotation: Quat,
    /// Tangents of the half angles: left, right, down, up.
    pub tan: [f32; 4],
}

impl EyePose {
    pub fn mono(fov_y: f32, aspect: f32) -> Self {
        let t = (fov_y * 0.5).tan();
        Self { position: Vec3::ZERO, rotation: Quat::IDENTITY, tan: [-t * aspect, t * aspect, -t, t] }
    }
    /// Two parallel eyes, roughly a Quest 3.
    pub fn stereo() -> [Self; 2] {
        [-1.0f32, 1.0].map(|s| Self {
            position: Vec3::new(s * 0.0315, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            tan: if s < 0.0 { [-1.38, 0.84, -1.19, 0.97] } else { [-0.84, 1.38, -1.19, 0.97] },
        })
    }
}

pub struct Settings {
    pub seed: u64,
    pub stream: Config,
    pub samples: u32,
    pub variants: Variants,
    /// Wait for generated patches, so a replay draws identical frames on every run.
    pub deterministic: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self { seed: 39, stream: Config::default(), samples: 4, variants: Variants::default(), deterministic: false }
    }
}

pub struct Engine {
    pub system: System,
    pub pilot: Pilot,
    pub renderer: Renderer,
    pub telemetry: Telemetry,
    pub route: Option<(Route, f64)>,
    pub style: Style,
    streamer: Option<(usize, Streamer)>,
    arrived: f64,
    settings: Settings,
    time: f64,
    last_head: Option<DVec3>,
    /// Where the next frame will look from. Set it to keep what that view needs when culling, so that
    /// `hold` can draw it with this frame's detail.
    pub next_pose: Option<(DVec3, DQuat)>,
    /// Choose the ground for this view instead of the one that is drawn. A close-up then shows what the whole view
    /// would, including mistakes in culling.
    pub cull_as: Option<EyePose>,
}

/// Is a patch of ground out of sight below the cloud sea? Follows the lines of sight to nine points of
/// the patch and asks whether the sea is closed where they enter it. Cover changes over tens of
/// kilometres, so this is enough for patches that are small against that.
fn hidden_by_sea(b: &Body, cam: DVec3, d: &DrawPatch) -> bool {
    let Some(sea) = b.sea else { return false };
    let (r, size) = (b.radius(), d.frame.half * b.radius() * 2.0);
    let above = cam.length() - r - sea;
    if above < 300.0 || size > 9_000.0 || d.max_h as f64 > sea - 650.0 {
        return false;
    }
    (0..9).all(|k| {
        let to = d.frame.dir_at((k % 3) as f64 * 0.5, (k / 3) as f64 * 0.5) * (r + d.max_h.max(0.0) as f64) - cam;
        let (len, ray) = (to.length(), to.normalize());
        // Where the line of sight goes below the top of the sea.
        let (half, c) = (cam.dot(ray), cam.length_squared() - (r + sea).powi(2));
        let root = half * half - c;
        if root <= 0.0 {
            return false;
        }
        let enter = -half - root.sqrt();
        let at = (cam + ray * enter).normalize();
        // The sea fades out right in front of the head, and on the night side when seen from space.
        let lit = enter < 55_000.0 || at.dot(-b.position.normalize()) > 0.09;
        enter > 900.0 && enter < len && lit && sea_cover_fine(b, at) > 0.66
    })
}

impl Engine {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, settings: Settings) -> Self {
        let system = System::new(settings.seed);
        let mut renderer = Renderer::new(device, queue, format, settings.samples, settings.stream.slots, &system);
        renderer.variants = settings.variants;
        let (position, rotation) = routes::start(&system);
        Self { pilot: Pilot::new(position, rotation), system, renderer, telemetry: Telemetry::default(), route: None, style: Style::default(), streamer: None, arrived: 1.0, settings, time: 0.0, last_head: None, next_pose: None, cull_as: None }
    }

    pub fn play(&mut self, route: Option<Route>) {
        self.route = route.map(|r| (r, 0.0));
        self.last_head = None;
    }

    /// Advances by `dt` seconds and draws. `eyes` pairs a target with its pose.
    pub fn frame(&mut self, dt: f64, input: &Input, size: (u32, u32), eyes: &[(&wgpu::TextureView, EyePose)]) {
        let dt = dt.clamp(0.0, 0.1);
        match &mut self.route {
            Some((route, t)) => {
                *t += dt;
                let (p, r) = route.pose(&self.system, *t);
                self.pilot.place(p, r);
            }
            None => self.pilot.step(&self.system, input, dt),
        }
        self.draw(dt, size, eyes);
    }

    /// Like `frame`, but leaves the pilot exactly where it is.
    pub fn draw(&mut self, dt: f64, size: (u32, u32), eyes: &[(&wgpu::TextureView, EyePose)]) {
        let t0 = Instant::now();
        self.time += dt;

        // Everything is drawn relative to the point between the eyes.
        let n = eyes.len().max(1) as f32;
        let mid = eyes.iter().map(|e| e.1.position).sum::<Vec3>() / n;
        let ship = self.pilot.rotation;
        let head = self.pilot.position + ship * mid.as_dvec3();
        let velocity = match self.last_head {
            Some(l) if dt > 0.0 => (head - l) / dt,
            _ => DVec3::ZERO,
        };
        self.last_head = Some(head);
        let poses: Vec<EyePose> = eyes.iter().map(|e| e.1).collect();
        let views = eye_views(head, self.pilot.position, ship, &poses);

        let near = self.system.nearest(head);
        let b = &self.system.bodies[near];
        let active = (b.kind == Kind::Terrain && (head - b.position).length() < b.radius() * ACTIVE_RANGE).then_some(near);
        let closeness = self.closeness(near, head);
        if self.streamer.as_ref().map(|s| s.0) != active {
            // Results still on their way belong to the planet we left.
            while self.streamer.as_ref().is_some_and(|s| s.1.in_flight() > 0) {
                let s = &mut self.streamer.as_mut().unwrap().1;
                let mut any = false;
                for (slot, lo, hi) in self.renderer.poll_completed(true) {
                    s.complete(slot, lo, hi);
                    any = true;
                }
                if !any {
                    self.renderer.forget_in_flight();
                    break;
                }
            }
            // Planets that appear at the edge of their range fade in; a start on the ground does not.
            self.arrived = f64::from(closeness > 0.5);
            self.streamer = active.map(|i| (i, Streamer::new(self.settings.stream, self.system.bodies[i].radius(), 0.3)));
        }
        // Waiting for the GPU happens in repeatable replays only, so it does not count.
        let mut waited = 0.0;
        if let Some((i, s)) = &mut self.streamer {
            let w = Instant::now();
            let completed = self.renderer.poll_completed(self.settings.deterministic);
            waited = w.elapsed().as_secs_f32() * 1e3;
            for (slot, lo, hi) in completed {
                s.complete(slot, lo, hi);
            }
            s.set_paused(!self.renderer.can_generate());
            let cull = self.cull_as.map_or(poses, |p| vec![p]);
            let now = eye_views(head, self.pilot.position, ship, &cull);
            let next = self.next_pose.map(|(p, r)| eye_views(head, p, r, &cull));
            let planes: Vec<_> = now.iter().chain(next.iter().flatten()).map(|v| v.planes()).collect();
            s.update(head - self.system.bodies[*i].position, velocity, self.time, &planes);
            let body = &self.system.bodies[*i];
            if self.renderer.variants.sea && !self.renderer.variants.under {
                let cam = head - body.position;
                s.draws.retain(|d| !hidden_by_sea(body, cam, d));
                s.scatter.retain(|d| !hidden_by_sea(body, cam, d));
                s.groves.retain(|d| !hidden_by_sea(body, cam, d));
                s.near.retain(|d| !hidden_by_sea(body, cam, d));
            }
        }
        let there = self.streamer.as_ref().is_some_and(|s| !s.1.draws.is_empty() || self.arrived > 0.0);
        self.arrived = if there { closeness.min(self.arrived + dt / ARRIVAL_TIME) } else { 0.0 };
        let t1 = Instant::now();

        let (draws, scatter, groves, near, requests, stats) = match &self.streamer {
            Some((_, s)) => (&s.draws[..], &s.scatter[..], &s.groves[..], &s.near[..], &s.requests[..], s.stats),
            None => (&[][..], &[][..], &[][..], &[][..], &[][..], Default::default()),
        };
        let frame = Frame { head, time: self.time, system: &self.system, active, arrived: self.arrived as f32, draws, scatter, groves, near, requests, style: &self.style };
        let targets: Vec<Eye> = eyes.iter().zip(&views).map(|((t, _), v)| Eye { target: t, view: *v }).collect();
        self.renderer.render(&frame, size, &targets);
        let t2 = Instant::now();

        let ms = |a: Instant, b: Instant| (b - a).as_secs_f32() * 1e3;
        self.telemetry.push_gpu(self.renderer.gpu_times(self.settings.deterministic));
        self.telemetry.push(Sample {
            dt: dt as f32 * 1e3,
            stream: ms(t0, t1) - waited,
            encode: ms(t1, t2),
            patches: stats.drawn,
            triangles: self.renderer.stats.triangles,
            draw_calls: self.renderer.stats.draw_calls,
            generated: stats.requested,
            late: stats.late,
            resident: stats.resident,
        });
    }

    /// Draws the view from another pose with the detail the last frame chose. Comparing it with the next
    /// frame shows what a change of detail does to the picture, without any camera motion.
    pub fn hold(&mut self, (position, rotation): (DVec3, DQuat), dt: f64, size: (u32, u32), eyes: &[(&wgpu::TextureView, EyePose)]) {
        let head = self.last_head.expect("hold needs a frame before it");
        let poses: Vec<EyePose> = eyes.iter().map(|e| e.1).collect();
        let views = eye_views(head, position, rotation, &poses);
        let (active, draws, scatter, groves, near) = match &self.streamer {
            Some((i, s)) => (Some(*i), &s.draws[..], &s.scatter[..], &s.groves[..], &s.near[..]),
            None => (None, &[][..], &[][..], &[][..], &[][..]),
        };
        let frame = Frame { head, time: self.time + dt, system: &self.system, active, arrived: self.arrived as f32, draws, scatter, groves, near, requests: &[], style: &self.style };
        let targets: Vec<Eye> = eyes.iter().zip(&views).map(|((t, _), v)| Eye { target: t, view: *v }).collect();
        self.renderer.render(&frame, size, &targets);
    }

    /// 0 where a planet takes over from its picture, or from another planet; 1 well inside its range.
    fn closeness(&self, near: usize, head: DVec3) -> f64 {
        let away = |b: &Body| (head - b.position).length() / b.radius();
        let bodies = &self.system.bodies;
        let edge = bodies.iter().enumerate().filter(|(i, _)| *i != near).map(|(_, b)| away(b)).fold(ACTIVE_RANGE, f64::min);
        ((edge / away(&bodies[near]) - 1.0) / ARRIVAL).clamp(0.0, 1.0)
    }

    /// Name of the nearest body and height above its ground in metres.
    pub fn whereabouts(&self) -> (&str, f64) {
        let b = &self.system.bodies[self.system.nearest(self.pilot.position)];
        let rel = self.pilot.position - b.position;
        (&b.name, rel.length() - b.radius() - if rel.length() < b.radius() * 1.1 { b.ground(rel.normalize()) } else { 0.0 })
    }
    pub fn time(&self) -> f64 {
        self.time
    }
}

/// Eyes of a ship at `position`, relative to `head`.
fn eye_views(head: DVec3, position: DVec3, ship: DQuat, eyes: &[EyePose]) -> Vec<EyeView> {
    let view = |e: &EyePose| EyeView::new((ship.as_quat() * e.rotation).normalize(), (position + ship * e.position.as_dvec3() - head).as_vec3(), e.tan, NEAR);
    eyes.iter().map(view).collect()
}

/// Rotation looking along `forward` with `up` as close to up as possible.
pub fn look(forward: DVec3, up: DVec3) -> DQuat {
    let z = -forward.normalize();
    let x = up.cross(z).normalize();
    DQuat::from_mat3(&glam::DMat3::from_cols(x, z.cross(x), z))
}
