//! The performance lab: pictures, recorded flights, correctness checks and small benchmarks.
mod continuity;
mod visible;
mod views;

use glam::DVec3;
use pvu_app::{pilot::Input, routes, Engine, EyePose, Settings};
use pvu_render::Variants;
use pvu_stream::{Config, Request, Streamer};
use pvu_world::cube::{PatchFrame, PatchId};
use pvu_world::system::System;
use pvu_world::terrain::{self, Vertex, PATCH_VERTS};
use std::time::Instant;

const HELP: &str = "pvu-lab <command> [key=value ...]

  shot    route=hover t=0 size=1280x720 out=out/shot.png variants=... stereo=0 settle=60
  replay  route=lowland frames=600 size=640x360 stereo=1 variants=... out=out/replay.json
  continuity  route=lowland out=out/continuity variants=...   pops, shimmer and eye mismatch; see docs/CONTINUITY.md
  parity  compares GPU terrain with the CPU reference
  bench   times CPU patch generation and patch selection
  views   out=out/views pick=hover,cave variants=...   draws the standard views
  compare old=DIR new=DIR sheet=out/compare.png        says which of them changed (see scripts/check.py)

routes:   lowland, ascent, descent, transfer, hover, dusk, pillars, above, orbit, cave, river, meadow, all (replay only)
variants: gen=gpu|cpu haze=vertex|pixel skirts=on|off trees=on|off levels=on|off banks=on|off sea=on|off rocks=on|off under=on|off  (comma separated)";

struct Args(Vec<(String, String)>);
impl Args {
    fn get(&self, k: &str, default: &str) -> String {
        self.0.iter().find(|a| a.0 == k).map_or(default.into(), |a| a.1.clone())
    }
    fn num(&self, k: &str, default: f64) -> f64 {
        self.get(k, &default.to_string()).parse().unwrap_or_else(|_| panic!("{k} must be a number"))
    }
    fn size(&self, default: &str) -> (u32, u32) {
        let s = self.get("size", default);
        let (w, h) = s.split_once('x').expect("size=WIDTHxHEIGHT");
        (w.parse().unwrap(), h.parse().unwrap())
    }
    fn settings(&self) -> Settings {
        let mut variants = Variants::default();
        let bad = variants.apply(&self.get("variants", ""));
        assert!(bad.is_empty(), "unknown variants: {bad:?}");
        let stream = Config { range: self.num("range", Config::default().range), ..Default::default() };
        Settings { seed: self.num("seed", 39.0) as u64, variants, stream, samples: self.num("msaa", 4.0) as u32, deterministic: true, ..Default::default() }
    }
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    name: String,
}
fn gpu() -> Gpu {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("no graphics adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&pvu_render::device_descriptor(&adapter))).expect("no device");
    Gpu { device, queue, name: adapter.get_info().name }
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn target(g: &Gpu, (width, height): (u32, u32)) -> wgpu::Texture {
    g.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn read_buffer(g: &Gpu, src: &wgpu::Buffer, offset: u64, size: u64) -> Vec<u8> {
    let b = g.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let mut e = g.device.create_command_encoder(&Default::default());
    e.copy_buffer_to_buffer(src, offset, &b, 0, size);
    g.queue.submit([e.finish()]);
    mapped(g, &b)
}
fn mapped(g: &Gpu, b: &wgpu::Buffer) -> Vec<u8> {
    b.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    g.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let v = b.slice(..).get_mapped_range().unwrap().to_vec();
    v
}

fn read_pixels(g: &Gpu, t: &wgpu::Texture) -> Vec<u8> {
    let (w, h) = (t.width(), t.height());
    let row = (w * 4).next_multiple_of(256);
    let b = g.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let mut e = g.device.create_command_encoder(&Default::default());
    e.copy_texture_to_buffer(
        t.as_image_copy(),
        wgpu::TexelCopyBufferInfo { buffer: &b, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
        t.size(),
    );
    g.queue.submit([e.finish()]);
    mapped(g, &b).chunks(row as usize).flat_map(|r| r[..w as usize * 4].to_vec()).collect()
}

fn save_png(path: &str, w: u32, h: u32, data: &[u8]) {
    if let Some(d) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(d).unwrap();
    }
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(data).unwrap();
}

fn shot(a: &Args) {
    let g = gpu();
    let size = a.size("1280x720");
    let mut e = Engine::new(&g.device, &g.queue, FORMAT, a.settings());
    let stereo = a.num("stereo", 0.0) > 0.0;
    let out = a.get("out", "out/shot.png");
    let tex = [target(&g, size), target(&g, size)];
    let views = [0, 1].map(|i| tex[i].create_view(&Default::default()));
    let poses = if stereo { EyePose::stereo() } else { [EyePose::mono(a.num("fov", 62.0).to_radians() as f32, size.0 as f32 / size.1 as f32); 2] };
    let eyes: Vec<_> = (0..1 + stereo as usize).map(|i| (&views[i], poses[i])).collect();
    // Several moments of one route share the start-up cost: t=0;5;10
    let times = a.get("t", "0");
    let many = times.contains(';');
    for t in times.split(';') {
        let (p, r) = routes::by_name(&a.get("route", "hover")).expect("unknown route").0.pose(&e.system, t.parse().unwrap());
        for _ in 0..a.num("settle", 60.0) as u32 {
            e.pilot.place(p, r);
            e.frame(1.0 / 90.0, &Input::default(), size, &eyes);
        }
        for i in 0..eyes.len() {
            let mut path = out.clone();
            if many {
                path = path.replace(".png", &format!("_{t}.png"));
            }
            if stereo {
                path = path.replace(".png", ["_l.png", "_r.png"][i]);
            }
            save_png(&path, size.0, size.1, &read_pixels(&g, &tex[i]));
        }
        let s = e.telemetry.last().unwrap();
        println!("t={t} patches {} triangles {} late {} resident {}", s.patches, s.triangles, s.late, s.resident);
    }
}

fn replay(a: &Args) {
    let g = gpu();
    let size = a.size("640x360");
    let eyes_n = if a.num("stereo", 1.0) > 0.0 { 2 } else { 1 };
    let tex = [target(&g, size), target(&g, size)];
    let views = [0, 1].map(|i| tex[i].create_view(&Default::default()));
    let poses = EyePose::stereo();
    let eyes: Vec<_> = (0..eyes_n).map(|i| (&views[i], poses[i])).collect();
    let pick = a.get("route", "lowland");
    let names: Vec<&str> = if pick == "all" { routes::ALL.iter().map(|r| r.0).collect() } else { vec![&pick] };
    let frames = a.num("frames", 600.0) as usize;
    let mut lines = Vec::new();
    println!("{} | {}x{} x{eyes_n} | {frames} frames | {}", g.name, size.0, size.1, a.get("variants", "default"));
    println!("{:<10} {:>16} {:>16} {:>9} {:>10} {:>6} {:>6} {:>21} {:>10}", "route", "stream ms p50/max", "encode ms p50/max", "patches", "triangles", "late", "pool", "gpu ms p50/p95/max", "image hash");
    for name in names {
        let (route, len) = routes::by_name(name).expect("unknown route");
        let mut e = Engine::new(&g.device, &g.queue, FORMAT, a.settings());
        let (p, r) = route.pose(&e.system, 0.0);
        for _ in 0..50 {
            e.pilot.place(p, r);
            e.frame(1.0 / 90.0, &Input::default(), size, &eyes);
        }
        e.telemetry.clear();
        e.play(Some(route));
        let mut hash = 0xcbf29ce484222325u64;
        for i in 0..frames {
            e.frame(len / frames as f64, &Input::default(), size, &eyes);
            if i % (frames / 5).max(1) == 0 {
                hash = read_pixels(&g, &tex[0]).iter().fold(hash, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
            }
        }
        let t = &e.telemetry;
        let (s, n) = (t.spread(|s| s.stream), t.spread(|s| s.encode));
        println!(
            "{name:<10} {:>8.2} /{:>7.2} {:>8.2} /{:>7.2} {:>9.0} {:>10.0} {:>6.0} {:>6.0} {:>21} {:>10.10}",
            s.median, s.max, n.median, n.max,
            t.spread(|s| s.patches as f32).max, t.spread(|s| s.triangles as f32).max, t.spread(|s| s.late as f32).max, t.spread(|s| s.resident as f32).max,
            { let g = t.gpu_total(); format!("{:.2}/{:.2}/{:.2}", g.median, g.p95, g.max) },
            format!("{hash:016x}")
        );
        lines.push(t.json(name));
    }
    let out = a.get("out", "out/replay.json");
    std::fs::create_dir_all(std::path::Path::new(&out).parent().unwrap()).unwrap();
    std::fs::write(&out, format!("[{}]\n", lines.join(",\n"))).unwrap();
}

/// Largest height difference, and the largest normal error in degrees, over patches at several levels.
fn parity_check() -> (f32, f32) {
    let g = gpu();
    let sys = System::new(1);
    let b = &sys.bodies[sys.home];
    let mut r = pvu_render::Renderer::new(&g.device, &g.queue, FORMAT, 1, 64, &sys);
    let requests: Vec<Request> = (0..16u32)
        .map(|i| {
            let level = (i % 16).min(15) as u8;
            let n = 1u32 << level;
            let id = PatchId { face: (i % 6) as u8, level, x: (n as u64 * 37 / 100) as u32, y: (n as u64 * 61 / 100) as u32 };
            Request { slot: i, id, frame: PatchFrame::new(id) }
        })
        .collect();
    let t = target(&g, (16, 16));
    let v = t.create_view(&Default::default());
    let eye = pvu_render::EyeView::new(Default::default(), Default::default(), [-1.0, 1.0, -1.0, 1.0], 0.1);
    let head = b.position + DVec3::Y * (b.radius() + 1000.0);
    let frame = pvu_render::Frame { head, time: 0.0, system: &sys, active: Some(sys.home), arrived: 1.0, draws: &[], scatter: &[], groves: &[], near: &[], requests: &requests, style: &Default::default() };
    r.render(&frame, (16, 16), &[pvu_render::Eye { target: &v, view: eye }]);
    let size = (PATCH_VERTS * size_of::<Vertex>()) as u64;
    let (mut dh, mut dn) = (0.0f32, 0.0f32);
    for q in &requests {
        let bytes = read_buffer(&g, r.pool(), q.slot as u64 * size, size);
        let got: &[Vertex] = bytemuck::cast_slice(&bytes);
        let mut want = vec![Vertex::default(); PATCH_VERTS];
        terrain::generate_patch(&b.shape, b.seed, &q.frame, &mut want);
        for (x, y) in got.iter().zip(&want) {
            dh = dh.max((x.height - y.height).abs());
            dn = dn.max(terrain::oct_decode(x.normal).angle_between(terrain::oct_decode(y.normal)).to_degrees());
        }
    }
    (dh, dn)
}

fn bench() {
    let sys = System::new(1);
    let b = &sys.bodies[sys.home];
    let mut out = vec![Vertex::default(); PATCH_VERTS];
    let id = PatchId { face: 0, level: 11, x: 1000, y: 900 };
    let mut best = f64::MAX;
    for _ in 0..5 {
        let t = Instant::now();
        for i in 0..40 {
            terrain::generate_patch(&b.shape, b.seed, &PatchFrame::new(PatchId { x: id.x + i, ..id }), &mut out);
        }
        best = best.min(t.elapsed().as_secs_f64() * 1e3 / 40.0);
    }
    println!("generate one patch on the CPU  {best:.3} ms");

    let mut s = Streamer::new(Config::default(), b.radius(), 0.3);
    let cam = |i: usize| DVec3::new((i as f64 * 2e-5).cos(), 0.3, (i as f64 * 2e-5).sin()).normalize() * (b.radius() + 400.0);
    let eyes = EyePose::stereo().map(|e| pvu_render::EyeView::new(e.rotation, e.position, e.tan, 0.1).planes());
    let mut worst = 0.0f64;
    let mut total = 0.0;
    for i in 0..2000 {
        let t = Instant::now();
        s.update(cam(i), DVec3::ZERO, i as f64 / 90.0, &eyes);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        for slot in s.requests.iter().map(|r| r.slot).collect::<Vec<_>>() {
            s.complete(slot, 0.0, 800.0);
        }
        if i >= 200 {
            total += ms;
            worst = worst.max(ms);
        }
    }
    println!("select patches for one frame   {:.3} ms, worst {worst:.3} ms, {} drawn", total / 1800.0, s.stats.drawn);
}

fn main() {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().unwrap_or_default();
    let args = Args(it.filter_map(|a| a.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect());
    match cmd.as_str() {
        "shot" => shot(&args),
        "replay" => replay(&args),
        "continuity" => continuity::run(&args),
        "parity" => {
            let (h, n) = parity_check();
            println!("largest difference: {h:.4} m in height, {n:.3} degrees in normals");
        }
        "bench" => bench(),
        "views" => views::draw(&args),
        "compare" => views::compare(&args),
        _ => println!("{HELP}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn gpu_matches_cpu_reference() {
        let (h, n) = super::parity_check();
        // River banks turn a rounding error in the distance to the river into height.
        assert!(h < 0.5, "height differs by {h} m");
        assert!(n < 3.0, "normals differ by {n} degrees");
    }
}
