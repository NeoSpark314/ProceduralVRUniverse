//! Standard views for `scripts/check.py`: draw them in two builds, then say in a few lines what changed.
use super::{gpu, read_pixels, save_png, target, Args, FORMAT};
use pvu_app::{pilot::Input, routes, Engine, EyePose};
use std::{fs, path::Path};

/// Name, route and moment. Together they show every part of the world once, from a cave to a whole planet.
const VIEWS: [(&str, &str, f64); 14] = [
    ("hover", "hover", 0.0),
    ("dusk", "dusk", 0.0),
    ("pillars", "pillars", 12.0),
    ("cave", "cave", 6.0),
    ("river", "river", 9.0),
    ("meadow", "meadow", 15.0),
    ("above", "above", 0.0),
    ("orbit", "orbit", 0.0),
    ("forest", "lowland", 0.0),
    ("edge", "descent", 14.0),
    ("planet", "ascent", 30.0),
    ("rings", "transfer", 0.0),
    ("between", "transfer", 20.0),
    ("moon", "transfer", 38.0),
];
const W: u32 = 640;
const H: u32 = 360;

/// Simulated time at which every view is drawn, however long its ground took to arrive.
const MOMENT: f64 = 1.0;

/// Writes `<view>.png` and `<view>.txt` (counts) into `out`.
pub fn draw(a: &Args) {
    let g = gpu();
    let out = a.get("out", "out/views");
    fs::create_dir_all(&out).unwrap();
    let pick = a.get("pick", "");
    let pick: Vec<&str> = pick.split(',').filter(|p| !p.is_empty()).collect();
    if let Some(p) = pick.iter().find(|p| VIEWS.iter().all(|v| v.0 != **p)) {
        panic!("unknown view {p}; there are {}", VIEWS.map(|v| v.0).join(" "));
    }
    let (small, full) = (target(&g, (64, 36)), target(&g, (W, H)));
    let (small_view, full_view) = (small.create_view(&Default::default()), full.create_view(&Default::default()));
    let pose = EyePose::mono(62f32.to_radians(), W as f32 / H as f32);
    for (name, route, t) in VIEWS.iter().filter(|v| pick.is_empty() || pick.contains(&v.0)) {
        // A new engine each time, so a view does not depend on which others were drawn.
        let mut e = Engine::new(&g.device, &g.queue, FORMAT, a.settings());
        let (p, r) = routes::by_name(route).unwrap().0.pose(&e.system, *t);
        let mut frame = |dt: f64, last: bool| {
            e.pilot.place(p, r);
            let (view, size) = if last { (&full_view, (W, H)) } else { (&small_view, (64, 36)) };
            e.frame(dt, &Input::default(), size, &[(view, pose)]);
            (*e.telemetry.last().unwrap(), e.time())
        };
        // Time nearly stands still until all ground is there. Then it runs on, so that late ground finishes blending in.
        let (mut quiet, mut settled) = (0, false);
        for _ in 0..240 {
            let s = frame(1e-4, false).0;
            quiet = if s.late + s.generated == 0 { quiet + 1 } else { 0 };
            if quiet == 4 {
                settled = true;
                break;
            }
        }
        let mut now = frame(1e-4, false).1;
        for left in (1..=10).rev() {
            now = frame((MOMENT - now) / left as f64, false).1;
        }
        let s = frame(0.0, true).0;
        save_png(&format!("{out}/{name}.png"), W, H, &read_pixels(&g, &full));
        let counts = format!("triangles {} draws {} patches {} settled {}\n", s.triangles, s.draw_calls, s.patches, settled as u32);
        fs::write(format!("{out}/{name}.txt"), counts).unwrap();
    }
    println!("adapter {}", g.name);
}

fn load(path: &Path) -> Option<Vec<u8>> {
    let mut r = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).ok()?)).read_info().ok()?;
    let mut data = vec![0; r.output_buffer_size()];
    r.next_frame(&mut data).ok()?;
    (data.len() == (W * H * 4) as usize).then_some(data)
}

struct Change {
    name: String,
    /// Share of pixels that differ clearly, in percent, and the mean difference out of 255.
    clear: f64,
    mean: f64,
    place: &'static str,
    images: [Vec<u8>; 2],
}

/// Views described in full; the rest get a few words each.
const LINES: usize = 4;

/// A difference of this much in one colour channel, out of 255, counts as clearly visible.
const CLEAR: u8 = 8;

fn change(name: &str, old: Vec<u8>, new: Vec<u8>) -> Option<Change> {
    let (mut clear, mut sum, mut cells) = (0u32, 0u64, [0u64; 9]);
    for (i, (x, y)) in old.chunks(4).zip(new.chunks(4)).enumerate() {
        let d = (0..3).map(|c| x[c].abs_diff(y[c])).max().unwrap();
        let (px, py) = (i as u32 % W, i as u32 / W);
        clear += (d > CLEAR) as u32;
        sum += d as u64;
        cells[(py * 3 / H * 3 + px * 3 / W) as usize] += d as u64;
    }
    if sum == 0 {
        return None;
    }
    let names = ["top left", "top", "top right", "left", "centre", "right", "bottom left", "bottom", "bottom right"];
    let most = (0..9).max_by_key(|i| cells[*i]).unwrap();
    let place = if cells[most] * 4 > sum { names[most] } else { "all over" };
    let n = (W * H) as f64;
    Some(Change { name: name.into(), clear: clear as f64 * 100.0 / n, mean: sum as f64 / n, place, images: [old, new] })
}

/// Old, new and amplified difference side by side, one row per view, at half size.
fn sheet(path: &str, rows: &[&Change]) {
    let (w, h) = (W / 2, H / 2);
    let mut out = vec![255u8; (w * 3 * h * 4) as usize * rows.len()];
    for (row, c) in rows.iter().enumerate() {
        for y in 0..h {
            for x in 0..w {
                let at = |img: &[u8], ch: u32| {
                    let px = |dx: u32, dy: u32| img[(((y * 2 + dy) * W + x * 2 + dx) * 4 + ch) as usize] as u32;
                    ((px(0, 0) + px(1, 0) + px(0, 1) + px(1, 1)) / 4) as u8
                };
                for ch in 0..3 {
                    let (a, b) = (at(&c.images[0], ch), at(&c.images[1], ch));
                    for (col, v) in [a, b, a.abs_diff(b).saturating_mul(4)].into_iter().enumerate() {
                        out[(((row as u32 * h + y) * w * 3 + col as u32 * w + x) * 4 + ch) as usize] = v;
                    }
                }
            }
        }
    }
    save_png(path, w * 3, h * rows.len() as u32, &out);
}

/// Compares the views in `new` with those in `old`. Prints one line per clear change, worst first, and draws the
/// worst few into `sheet`. Counts are compared too, because a cheaper or dearer frame can look the same.
pub fn compare(a: &Args) {
    let (old, new, out) = (a.get("old", ""), a.get("new", ""), a.get("sheet", "out/compare.png"));
    let pick = a.get("pick", "");
    let (mut changes, mut faint, mut same) = (Vec::new(), 0, 0);
    let (mut notes, mut moves) = (Vec::new(), Vec::new());
    for (name, ..) in VIEWS.iter().filter(|v| pick.is_empty() || pick.split(',').any(|p| p == v.0)) {
        let file = |dir: &str, ext: &str| Path::new(dir).join(format!("{name}.{ext}"));
        let (Some(x), Some(y)) = (load(&file(&old, "png")), load(&file(&new, "png"))) else {
            notes.push(format!("{name}: missing on one side"));
            continue;
        };
        match change(name, x, y) {
            Some(c) if c.clear >= 0.005 => changes.push(c),
            Some(_) => faint += 1,
            None => same += 1,
        }
        let counts = |dir: &str| fs::read_to_string(file(dir, "txt")).unwrap_or_default();
        let (x, y) = (counts(&old), counts(&new));
        if y.contains("settled 0") {
            notes.push(format!("{name}: ground still missing after 240 frames"));
        }
        let pairs = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        let moved: Vec<String> = pairs(&x).chunks(2).zip(pairs(&y).chunks(2)).filter(|(p, q)| p != q && p[0] != "settled").map(|(p, q)| format!("{} {} to {}", p[0], p[1], q[1])).collect();
        if !moved.is_empty() {
            moves.push((*name, moved.join(", ")));
        }
    }
    changes.sort_by(|a, b| b.clear.total_cmp(&a.clear));
    println!("{} changed, {faint} faintly, {same} identical", changes.len());
    // What could not be checked comes first, so that it is never cut off.
    notes.iter().for_each(|n| println!("{n}"));
    for c in changes.iter().take(LINES) {
        let counts = moves.iter().find(|m| m.0 == c.name).map_or(String::new(), |m| format!("; {}", m.1));
        println!("{}: {:.2}% of pixels clearly, mean {:.2} of 255, mostly {}{counts}", c.name, c.clear, c.mean, c.place);
    }
    if changes.len() > LINES {
        println!("less: {}", changes[LINES..].iter().map(|c| format!("{} {:.2}%", c.name, c.clear)).collect::<Vec<_>>().join(", "));
    }
    // Counts that moved although the picture did not.
    let hidden: Vec<_> = moves.iter().filter(|m| changes.iter().all(|c| c.name != m.0)).collect();
    hidden.iter().take(LINES).for_each(|m| println!("{} looks the same; {}", m.0, m.1));
    if hidden.len() > LINES {
        println!("counts also moved in {} more views", hidden.len() - LINES);
    }
    let _ = fs::remove_file(&out);
    if !changes.is_empty() {
        let rows: Vec<&Change> = changes.iter().take(a.num("rows", 3.0) as usize).collect();
        sheet(&out, &rows);
        println!("picture {out} (old, new, difference x4; rows: {})", rows.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "));
    }
}
