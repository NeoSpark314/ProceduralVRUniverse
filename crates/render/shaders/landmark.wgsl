// Giant rocks. All of them share a few models; a model is a 64 x 64 sheet of points, and coarser
// versions skip points. Between two versions the skipped points slide onto their neighbours.
struct Rock { foot: vec3f, height: f32, x: vec3f, model: u32, up: vec3f, morph: f32, stride: u32, sway: f32, pad0: f32, pad1: f32 }
struct Point { pos: vec3f, normal: u32, open: f32, pad0: f32, pad1: f32, pad2: f32 }
struct PartPoint { pos: vec3f, normal: u32, uv: vec2f, part: u32, open: f32 }
@group(2) @binding(0) var<storage, read> rocks: array<Rock>;
@group(2) @binding(1) var<storage, read> points: array<Point>;
@group(2) @binding(2) var<storage, read> parts: array<PartPoint>;

fn oct_normal(e: u32) -> vec3f {
    let p = unpack2x16snorm(e);
    let z = 1.0 - abs(p.x) - abs(p.y);
    let t = max(-z, 0.0);
    return normalize(vec3f(p.x - select(-t, t, p.x >= 0.0), p.y - select(-t, t, p.y >= 0.0), z));
}
struct RockV {
    @builtin(position) pos: vec4f, @location(0) rel: vec3f, @location(1) normal: vec3f, @location(2) haze: vec4f,
    @location(3) light: vec3f, @location(4) sheet: vec3f, @location(5) open: f32, @location(6) up: vec3f, @location(7) plan: vec2f,
}
fn turn(r: Rock, v: vec3f) -> vec3f { return r.x * v.x + r.up * v.y + cross(r.x, r.up) * v.z; }
fn above_sea(rel: vec3f) -> f32 { return length(rel - g.planet.xyz) - g.planet.w; }

@vertex
fn rock_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> RockV {
    let r = rocks[ii];
    let i = vi % 65u; let j = vi / 65u;
    let mask = ~(r.stride * 2u - 1u);
    let a = points[r.model * 4225u + vi];
    let b = points[r.model * 4225u + (j & mask) * 65u + (i & mask)];
    let p = mix(a.pos, b.pos, r.morph);
    var o: RockV;
    o.rel = r.foot + turn(r, p) * r.height;
    o.pos = view.view_proj * vec4f(o.rel, 1.0);
    o.normal = turn(r, mix(oct_normal(a.normal), oct_normal(b.normal), r.morph));
    o.open = mix(a.open, b.open, r.morph);
    let h = above_sea(o.rel);
    o.haze = veil(o.rel, h);
    o.up = normalize(o.rel - g.planet.xyz);
    o.light = sun_light(max(h, 0.0), dot(o.up, g.sun.xyz));
    o.plan = p.xz * r.height;
    o.sheet = vec3f(f32(i) / 64.0, p.y * r.height, h);
    return o;
}
@vertex
fn rock_shadow_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> @builtin(position) vec4f {
    // Here the foot is given relative to the centre of the shadow map, and the map's half size in `sway`.
    let r = rocks[ii];
    let p = r.foot + turn(r, points[r.model * 4225u + vi].pos) * r.height;
    return vec4f(dot(p, g.sun_x.xyz) / r.sway, dot(p, g.sun_y.xyz) / r.sway, 0.5 + dot(p, g.sun.xyz) / (2.0 * SHADE_DEPTH), 1.0);
}

// Cloud piles up softly against whatever stands in it.
fn wade(c: vec3f, h: f32, up: vec3f, n: f32, shade: f32) -> vec3f {
    let k = exp(-max(h - g.sea.x - 60.0 + (n - 0.5) * 520.0, 0.0) / 260.0) * smoothstep(0.42, 0.55, sea_cover(up));
    let mu = dot(up, g.sun.xyz);
    let mist = sun_light(g.sea.x, mu) * SUN_POWER * 0.13 * CLOUD_TINT * mix(0.12, 1.0, shade) + skylight(mu) * 0.62;
    return mix(c, mist, k * 0.95 * g.sea.z);
}
@fragment
fn rock_fs(i: RockV) -> @location(0) vec4f {
    let broad = textureSample(t_tile, rep, vec2f(i.sheet.x * 2.0, i.sheet.y / 5200.0));
    let strokes = textureSample(t_tile, rep, vec2f(i.sheet.x * 9.0, i.sheet.y / 9000.0));
    let close = textureSample(t_tile, rep, vec2f(i.sheet.x * 40.0, i.sheet.y / 260.0));
    let above = textureSample(t_tile, rep, i.plan / 900.0);
    let N = normalize(i.normal);
    let up = normalize(i.up);
    let sun = g.sun.xyz;
    let dist = length(i.rel);
    let near = 1.0 - smoothstep(600.0, 5000.0, dist);
    // Faint, uneven bands and long vertical strokes, like a dry brush.
    let band_h = i.sheet.y / 330.0 + broad.x * 0.8;
    let t = fract(sin(floor(band_h) * 12.9898) * 43758.5453);
    let t2 = fract(sin((floor(band_h) + 1.0) * 12.9898) * 43758.5453);
    let band = mix(t, t2, smoothstep(0.86, 1.0, fract(band_h)));
    var albedo = mix(g.pal[2].rgb, g.pal[3].rgb, smoothstep(0.35, 0.95, band) * 0.42);
    albedo *= 1.0 - 0.42 * smoothstep(0.60, 0.80, strokes.y) * (1.0 - abs(dot(N, up)));
    albedo *= 0.90 + 0.20 * broad.z + (close.x - 0.5) * 0.35 * near;
    // Blocks of slightly different tone, like marks of a flat brush.
    let col = i.sheet.x * 46.0 + broad.w * 1.2;
    let pick = fract(sin(floor(col) * 78.233) * 43758.5453);
    let row = fract(sin(floor(i.sheet.y / 520.0 + pick * 7.0 + broad.x) * 39.425 + pick * 91.7) * 24634.6345);
    albedo *= 0.90 + 0.19 * mix(row, above.z, smoothstep(0.5, 0.8, dot(N, up)));
    // Moss on flat tops and ledges.
    let flat_top = smoothstep(0.62, 0.86, dot(N, up) + (above.y - 0.5) * 0.35);
    albedo = mix(albedo, mix(g.pal[0].rgb, g.pal[1].rgb, smoothstep(0.35, 0.7, above.x)), flat_top * smoothstep(0.45, 0.65, i.open));
    // Deep in a cave only cold light is left.
    let deep = 1.0 - smoothstep(0.08, 0.42, i.open);
    let mu = dot(up, sun);
    let shade = landmark_shadow(i.rel + N * 25.0);
    let lit = i.light * shade * max(dot(N, sun), 0.0);
    // Light thrown back by the bright clouds below.
    let bounce = mist_color(up) * (0.5 - 0.5 * dot(N, up)) * (0.10 + 0.9 * smoothstep(0.16, 0.34, i.open) * (1.0 - smoothstep(0.34, 0.62, i.open))) * g.sea.z;
    var c = albedo * (lit * SUN_POWER * 0.32 + skylight(mu) * i.open * mix(0.62, 0.40, deep) * mix(vec3f(1.0), vec3f(0.20, 0.27, 0.28) / albedo, 0.85) + bounce * i.open + vec3f(0.002, 0.010, 0.016) * deep);
    c = wade(c, i.sheet.z, up, textureSample(t_tile, rep, vec2f(i.sheet.x * 4.0, i.sheet.y / 1500.0 + 0.3)).x, shade);
    return vec4f(finish_color(c * i.haze.a + i.haze.rgb), 1.0);
}

struct PartV { @builtin(position) pos: vec4f, @location(0) rel: vec3f, @location(1) normal: vec3f, @location(2) haze: vec4f, @location(3) light: vec3f, @location(4) uv: vec2f, @location(5) up: vec3f, @location(6) @interpolate(flat) part: u32, @location(7) h: f32, @location(8) open: f32 }
@vertex
fn part_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> PartV {
    let r = rocks[ii];
    let p = parts[vi];
    var o: PartV;
    o.rel = r.foot + turn(r, p.pos) * r.height;
    o.pos = view.view_proj * vec4f(o.rel, 1.0);
    o.normal = turn(r, oct_normal(p.normal));
    o.uv = p.uv;
    o.part = p.part;
    o.open = p.open;
    o.up = normalize(o.rel - g.planet.xyz);
    o.h = above_sea(o.rel);
    o.haze = veil(o.rel, o.h);
    o.light = sun_light(max(o.h, 0.0), dot(o.up, g.sun.xyz)) * landmark_shadow(o.rel + o.up * 40.0);
    return o;
}
@fragment
fn plant_fs(i: PartV) -> @location(0) vec4f {
    let N = normalize(i.normal);
    let sun = g.sun.xyz;
    let mu = dot(i.up, sun);
    // Coral plates, paler at the rim; the stalks are green. Thin, so light shines through.
    let plate = mix(vec3f(0.62, 0.16, 0.10), vec3f(0.92, 0.38, 0.23), smoothstep(0.2, 0.95, i.uv.y));
    let albedo = select(plate, mix(vec3f(0.07, 0.20, 0.13), vec3f(0.85, 0.30, 0.18), smoothstep(0.35, 1.0, i.uv.y)), i.part == 1u);
    let lit = abs(dot(N, sun)) * 0.55 + 0.35;
    var c = albedo * (i.light * SUN_POWER * 0.32 * lit + skylight(mu) * (0.65 + 0.35 * dot(N, i.up)));
    if (i.part >= 3u) {
        // Cave pools: clear teal water that mirrors the bright mouth, in rims of stone.
        let ripple = textureSampleLevel(t_tile, rep, i.uv * vec2f(1.0, 0.5) + g.time.x * 0.01, 1.0).x;
        let V = normalize(-i.rel);
        let fresnel = pow(1.0 - clamp(dot(V, i.up), 0.0, 1.0), 4.0);
        let water = vec3f(0.05, 0.42, 0.34) * (0.35 + i.open * 2.0) * (0.7 + 0.6 * smoothstep(0.4, 0.7, ripple)) + mist_color(i.up) * fresnel * i.open * 0.9;
        let stone = mix(g.pal[3].rgb, vec3f(0.2, 0.24, 0.25), 0.6) * (skylight(mu) * 2.6 * i.open + i.light * SUN_POWER * 0.32 * max(dot(N, sun), 0.0));
        c = select(stone, water + i.light * vec3f(0.05, 0.42, 0.34) * 2.0, i.part == 3u);
    }
    return vec4f(finish_color(select(wade(c, i.h, i.up, 0.5, 1.0), c, i.part >= 3u) * i.haze.a + i.haze.rgb), 1.0);
}
@fragment
fn falls_fs(i: PartV) -> @location(0) vec4f {
    // Streaks slide down and thin out into spray.
    let a = textureSample(t_tile, rep, vec2f(i.uv.x * 0.55, i.uv.y * 0.9 - g.time.x * 0.045));
    let b = textureSample(t_tile, rep, vec2f(i.uv.x * 1.3 + 0.4, i.uv.y * 1.6 - g.time.x * 0.075));
    let edge = smoothstep(0.0, 0.28, i.uv.x) * (1.0 - smoothstep(0.72, 1.0, i.uv.x));
    let body = smoothstep(0.30, 0.75, a.x * 0.6 + b.y * 0.5 + 0.12 - i.uv.y * 0.18);
    let alpha = edge * body * (0.95 - 0.55 * i.uv.y) * smoothstep(g.sea.x - 150.0, g.sea.x + 250.0, i.h);
    if (alpha < 0.01) { discard; }
    let c = vec3f(0.92, 0.90, 0.86) * (i.light * SUN_POWER * 0.20 + skylight(dot(i.up, g.sun.xyz)) * 1.15 + mist_color(i.up) * 0.35);
    return vec4f(finish_color(c * i.haze.a + i.haze.rgb) * alpha, alpha);
}
