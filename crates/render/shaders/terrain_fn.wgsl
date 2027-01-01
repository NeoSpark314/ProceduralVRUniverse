// Mirrors crates/world/src/terrain.rs::terrain. Change both together.
struct Shape {
    radius: f32, land_bias: f32, mountain_height: f32, hill_height: f32,
    mesa_step: f32, mesa_amount: f32, canyon_depth: f32, warp: f32,
    kind: u32, scale: f32, peak_height: f32, peak_density: f32,
    butte_height: f32, cold: f32, pad1: f32, pad2: f32,
}
const OCTAVES: u32 = 24u;
struct Sample { height: f32, temperature: f32, moisture: f32, mesa: f32, river: f32, river_half: f32 }

@group(0) @binding(0) var<storage, read> shapes: array<Shape>;
@group(0) @binding(1) var<storage, read> octaves: array<OctaveBase>;

fn oct_sample(i: u32, o: vec3f) -> vec4f {
    let b = octaves[i];
    let q = b.frac + o * b.freq;
    let c = floor(q);
    return noised(b.cell + vec3i(c), q - c);
}
fn wave(x: f32) -> f32 { let t = fract(x) * 2.0 - 1.0; return 4.0 * t * (1.0 - abs(t)); }
fn wave_slope(x: f32) -> f32 { let t = fract(x) * 2.0 - 1.0; return 8.0 * (1.0 - 2.0 * abs(t)); }

fn lone_peaks(b: OctaveBase, density: f32, p: vec3f, up: vec3f, rough: f32) -> f32 {
    let q = b.frac + p * b.freq;
    let first = floor(q - 0.5);
    var best = 0.0;
    for (var i = 0u; i < 8u; i++) {
        let c = first + vec3f(f32(i & 1u), f32((i >> 1u) & 1u), f32(i >> 2u));
        let h = hash3(b.cell + vec3i(c));
        var k = h * 0x9E3779B1u;
        k ^= k >> 15u;
        if (f32(k & 255u) >= density * 256.0) { continue; }
        let at = vec3f(f32(h & 1023u), f32((h >> 10u) & 1023u), f32((h >> 20u) & 1023u)) / 1023.0;
        let d = c + at - q;
        let rise = dot(d, up);
        let flat_d = d - up * rise;
        let e = normalize(cross(up, at - vec3f(0.47, 0.52, 0.44)));
        let size = 0.20 + 0.08 * f32((k >> 8u) & 255u) / 255.0;
        let side = flat_d + (e + cross(up, e) * 0.45) * (size * 0.34);
        let pyramid = abs(dot(flat_d, e)) + abs(dot(flat_d, cross(up, e)));
        let u = f32((k >> 8u) & 255u) / 255.0;
        let len = length(flat_d);
        let t = min(len / size, 1.0);
        let sharp = (len + pyramid) * 0.42;
        let m = sharp + (len * 0.95 - sharp) * (t * t) + rough;
        let y = max(clamp(1.0 - m / size, 0.0, 1.0), clamp(0.66 - (length(side) * 0.95 + rough) / size, 0.0, 1.0));
        let shape = y * (0.36 + 0.64 * y) * smoothstep(0.0, 0.25, y);
        best = max(best, shape * (0.72 + 0.28 * u) * (1.0 - smoothstep(0.12, 0.30, abs(rise))));
    }
    return best;
}

fn terrain(s: Shape, first: u32, o: vec3f, up: vec3f, detail: u32) -> Sample {
    let w = oct_sample(first + 7u, o);
    let p = o + w.yzw * s.warp;
    var cont = s.land_bias;
    var a = 1.0;
    for (var k = 0u; k < 4u; k++) { cont += a * oct_sample(first + k, p).x; a *= 0.5; }
    let land = smoothstep(-0.01, 0.07, cont);
    let mountain = smoothstep(-0.12, 0.30, oct_sample(first + 4u, p).x + cont * 0.35);
    let mesa = smoothstep(-0.08, 0.08, oct_sample(first + 5u, p).x) * s.mesa_amount * (1.0 - 0.8 * mountain);
    let bend = oct_sample(first + 9u, p).x; let twist = oct_sample(first + 10u, p).x;
    let curl = oct_sample(first + 11u, p).x; let kink = oct_sample(first + 12u, p).x;
    let table = bend + 0.45 * twist + 0.16 * curl + 0.06 * kink;
    let buttes = (smoothstep(0.13, 0.18, table) * 0.55 + smoothstep(0.27, 0.31, table) * 0.45) * mesa * smoothstep(0.0, 0.10, cont);

    var amp = 0.5; var ridge = 0.0; var hill = 0.0; var weight = 1.0;
    var d = vec3f(0.0);
    for (var k = 9u; k < 9u + detail; k++) {
        let n = oct_sample(first + k, p);
        d += n.yzw * (amp * 0.55);
        let erode = 1.0 / (1.0 + dot(d, d));
        hill += amp * n.x * erode;
        var r = max(1.0 - abs(n.x * 1.9), 0.0);
        r = r * r;
        ridge += amp * r * weight * (0.35 + 0.65 * erode);
        weight = clamp(r * 1.7, 0.0, 1.0);
        amp *= 0.5;
    }
    let base = select(cont * 4200.0, cont * 1500.0, cont > 0.0);
    let peak = lone_peaks(octaves[first + OCTAVES - 1u], s.peak_density, p, up, hill * 0.30 + (0.3 - ridge) * 0.16) * land;
    var h = base + land * (mountain * ridge * s.mountain_height + hill * s.hill_height + 12.0) + peak * s.peak_height * (0.62 + 0.95 * ridge);

    h += buttes * s.butte_height * land;
    let f = h / s.mesa_step;
    let g = f + 0.10 * wave(f * 0.37) + 0.05 * wave(f * 0.83 + 0.3);
    let slope = 1.0 + 0.037 * wave_slope(f * 0.37) + 0.0415 * wave_slope(f * 0.83 + 0.3);
    let i = floor(g);
    let step_h = (i + smoothstep(0.26, 0.66, g - i) - g) / slope * s.mesa_step + hill * 60.0;
    let terraced = max(mesa, smoothstep(0.02, 0.15, peak) * min(0.25 + 0.9 * ridge, 0.8));
    h += step_h * (terraced * land);

    let line = oct_sample(first + 6u, p);
    let across = line.yzw - up * dot(line.yzw, up);
    let valley = line.x / (max(length(across), 0.35) * octaves[first + 6u].freq) + bend * 900.0 + twist * 350.0;
    let room = 90.0 + 700.0 * smoothstep(-0.25, 0.15, w.x);
    let river = valley + room * (1.9 * curl + 0.9 * kink);
    let open = (1.0 - mountain) * smoothstep(0.0, 0.02, cont) * (1.0 - smoothstep(0.0, 0.1, peak));
    let river_half = (210.0 - 150.0 * smoothstep(0.0, 0.35, cont)) * (1.0 + 0.5 * twist) * smoothstep(0.15, 0.55, open);
    let level = max(cont, 0.0) * 900.0 + 1.5;
    let bank = max(abs(river) - river_half, 0.0);
    let wall = max(abs(valley) - room - river_half, 0.0);
    h -= (1.0 - smoothstep(40.0, 1000.0, wall)) * open * clamp(h - level - 5.0 - bank * 0.04, 0.0, s.canyon_depth);
    h += (level - h) * (1.0 - smoothstep(0.0, 50.0 + room * 0.25, bank)) * smoothstep(0.0, 25.0, river_half);

    let cool = max(h, 0.0) / 9500.0;
    let wob = oct_sample(first + 8u, p);
    return Sample(h, clamp(1.12 - up.y * up.y * s.cold - cool + wob.y * 0.06, 0.0, 1.0),
        clamp(0.5 + wob.x * 0.9 + 0.15 * (1.0 - land) + 0.22 * (1.0 - smoothstep(0.0, 2200.0, bank)) * smoothstep(0.0, 25.0, river_half), 0.0, 1.0),
        terraced, river, river_half);
}
