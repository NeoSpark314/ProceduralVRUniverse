// Mirrors crates/world/src/terrain.rs::terrain. Change both together.
struct Shape {
    radius: f32, land_bias: f32, mountain_height: f32, hill_height: f32,
    mesa_step: f32, mesa_amount: f32, canyon_depth: f32, warp: f32,
    kind: u32, scale: f32, pad0: f32, pad1: f32,
}
const OCTAVES: u32 = 23u;
struct Sample { height: f32, temperature: f32, moisture: f32, mesa: f32 }

@group(0) @binding(0) var<storage, read> shapes: array<Shape>;
@group(0) @binding(1) var<storage, read> octaves: array<OctaveBase>;

fn oct_sample(i: u32, o: vec3f) -> vec4f {
    let b = octaves[i];
    let q = b.frac + o * b.freq;
    let c = floor(q);
    return noised(b.cell + vec3i(c), q - c);
}
fn terrain(s: Shape, first: u32, o: vec3f, lat: f32, detail: u32) -> Sample {
    let p = o + oct_sample(first + 7u, o).yzw * s.warp;
    var cont = s.land_bias;
    var a = 1.0;
    for (var k = 0u; k < 4u; k++) { cont += a * oct_sample(first + k, p).x; a *= 0.5; }
    let land = smoothstep(-0.01, 0.07, cont);
    let mountain = smoothstep(-0.12, 0.30, oct_sample(first + 4u, p).x + cont * 0.35);
    let mesa = smoothstep(0.06, 0.20, oct_sample(first + 5u, p).x) * s.mesa_amount * (1.0 - 0.8 * mountain);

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
    var h = base + land * (mountain * ridge * s.mountain_height + hill * s.hill_height + 12.0);

    let f = h / s.mesa_step;
    let i = floor(f);
    let terrace = (i + smoothstep(0.26, 0.66, f - i)) * s.mesa_step + hill * 60.0;
    h += (terrace - h) * (mesa * land);

    let cut = (1.0 - smoothstep(0.004, 0.045, abs(oct_sample(first + 6u, p).x))) * land * (1.0 - mountain);
    h -= cut * clamp(h + 30.0, 0.0, s.canyon_depth);

    let cool = max(h, 0.0) / 7500.0;
    let wob = oct_sample(first + 8u, p);
    return Sample(h, clamp(1.12 - lat * lat * 1.05 - cool + wob.y * 0.06, 0.0, 1.0),
        clamp(0.5 + wob.x * 0.9 + 0.15 * (1.0 - land), 0.0, 1.0), mesa);
}
