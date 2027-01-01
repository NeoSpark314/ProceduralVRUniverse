struct Globals {
    sun: vec4f,       // direction, cosine of angular radius
    planet: vec4f,    // centre relative to the head, radius
    up: vec4f,        // head's up direction on the planet, altitude
    sun_h: vec4f,     // horizontal direction towards the sun, cloud cover
    horizon: vec4f,   // horizon angle from zenith, top limit angle, how far it has faded in, active (0/1)
    rayleigh: vec4f,  // coefficient, scale height
    mie: vec4f,       // coefficient, scale height, atmosphere thickness, cloud altitude
    time: vec4f,      // seconds, exposure, encode sRGB (0/1), fog per pixel (0/1)
    opts: vec4f,      // morph start, skirts (0/1), debug view, smallest body angle
    ambient: vec4f,
    sun_pos: vec4f,   // relative to the head
    style_a: vec4f,   // sunlight tint, saturation
    style_b: vec4f,   // rock bands, tree size, how far trees reach
    dusk: vec4f,      // colour of haze and shade around sunset
    glow: vec4f,      // light from water and some trees after sunset
    sea: vec4f,       // height of the cloud sea, height of its billows, there is one (0/1)
    sun_x: vec4f,     // two axes across the sunlight, for shadow maps
    sun_y: vec4f,
    shade: array<vec4f, 2>, // per shadow map: 1 / half size, offsets along sun_x, sun_y and sun
    piles: array<vec4f, 8>, // groups of rocks near the head: centre against the head, radius
    pal: array<vec4f, 8>, // lush, dry, rock, strata, sand, snow, shallow, deep
}
struct Body {
    center: vec3f, radius: f32,
    axis: vec3f, ring_in: f32,
    rim: vec3f, ring_out: f32,
    albedo_index: u32, kind: u32, grid: u32, cover: f32,
}
struct View { view_proj: mat4x4f, eye: vec4f }

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var lin: sampler;
@group(0) @binding(2) var rep: sampler;
@group(0) @binding(3) var t_trans: texture_2d<f32>;
@group(0) @binding(4) var t_sky: texture_2d<f32>;
@group(0) @binding(5) var t_air: texture_3d<f32>;
@group(0) @binding(6) var t_cloud: texture_cube<f32>;
@group(0) @binding(7) var t_tile: texture_2d<f32>;
@group(0) @binding(8) var t_space: texture_cube<f32>;
@group(0) @binding(9) var t_bodies: texture_cube_array<f32>;
@group(0) @binding(10) var<uniform> bodies: array<Body, 8>;
@group(0) @binding(11) var t_cards: texture_2d_array<f32>;
@group(0) @binding(12) var t_billow: texture_2d_array<f32>;
@group(0) @binding(13) var t_shade: texture_depth_2d_array;
@group(0) @binding(14) var cmp: sampler_comparison;
@group(1) @binding(0) var<uniform> view: View;

const PI = 3.14159265;
const SUN_POWER = 20.0;

fn sun_light(alt: f32, mu: f32) -> vec3f {
    // Transmittance towards the sun from a height, by cosine of the sun's zenith angle.
    let u = sqrt(clamp((mu + 0.35) / 1.35, 0.0, 1.0));
    let v = sqrt(clamp(alt / g.mie.z, 0.0, 1.0));
    return textureSampleLevel(t_trans, lin, vec2f(u, v), 0.0).rgb * g.style_a.rgb;
}
// How close to sunset a place is, 0..1, by cosine of the sun's zenith angle.
fn duskness(mu: f32) -> f32 { return 1.0 - smoothstep(0.0, 0.24, mu); }
// Skylight on the ground.
fn skylight(mu: f32) -> vec3f {
    return mix(g.ambient.rgb, g.dusk.rgb * 0.55, duskness(mu)) * smoothstep(-0.20, 0.22, mu) + vec3f(0.010, 0.010, 0.026);
}
fn night_glow(mu: f32) -> vec3f { return g.glow.rgb * (1.0 - smoothstep(-0.02, 0.13, mu)); }
// Depth range of the shadow maps, metres to both sides of their centre.
const SHADE_DEPTH = 500000.0;
// 1 where sunlight reaches a point past the landmarks. Two maps: a fine one near, a wide one beyond.
fn landmark_shadow(rel: vec3f) -> f32 {
    if (g.sea.z < 0.5) { return 1.0; }
    let p = vec3f(dot(rel, g.sun_x.xyz), dot(rel, g.sun_y.xyz), dot(rel, g.sun.xyz));
    var out = 1.0;
    for (var i = 0u; i < 2u; i++) {
        let m = g.shade[i];
        let q = (p.xy + m.yz) * m.x;
        if (max(abs(q.x), abs(q.y)) < 0.97) {
            let z = 0.5 + (p.z + m.w) / (2.0 * SHADE_DEPTH) + 0.0017 / (m.x * SHADE_DEPTH);
            let lit = textureSampleCompareLevel(t_shade, cmp, vec2f(q.x, -q.y) * 0.5 + 0.5, i, z);
            // Shadows dissolve where the sun only grazes the planet.
            // They also dissolve before the map ends, at a distance that does not jump with the map.
            let near = 1.0 - smoothstep(0.78, 1.0, max(abs(p.x), abs(p.y)) / g.sun_y.w);
            return mix(1.0, lit, near * smoothstep(0.0, 0.06, dot(normalize(rel - g.planet.xyz), g.sun.xyz)));
        }
    }
    return out;
}
// Thickness of the cloud sea, 0..1: thin at its edges, swelling towards its middle.
fn cloud_mass(cover: f32) -> f32 { let x = clamp((cover - 0.47) / 0.45, 0.0, 1.0); return x * (2.0 - x); }
// Shadow of the cloud sea on what lies below. From far away the clouds seem to float higher than
// they do, so their shadows stay visible and lift them off the ground.
fn sea_shadow(radial: vec3f, alt: f32, dist: f32) -> f32 {
    if (g.sea.z < 0.5) { return 1.0; }
    let mu = dot(radial, g.sun.xyz);
    let lift = max(g.sea.x - alt, 0.0) * mix(1.0, 2.6, smoothstep(20000.0, 160000.0, dist)) / max(mu, 0.16);
    let c = sea_cover(normalize(radial * g.planet.w + g.sun.xyz * lift));
    return 1.0 - 0.80 * smoothstep(0.45, 0.58, c) * (1.0 - smoothstep(g.sea.x - 300.0, g.sea.x + 200.0, alt));
}
fn sea_cover(radial: vec3f) -> f32 { return textureSampleLevel(t_cloud, lin, radial, 0.0).b; }
const CLOUD_TINT = vec3f(1.06, 0.97, 0.85);
// Colour of cloud seen from inside or as a soft edge.
fn mist_color(radial: vec3f) -> vec3f {
    let mu = dot(radial, g.sun.xyz);
    return sun_light(g.sea.x, mu) * SUN_POWER * 0.13 * CLOUD_TINT + skylight(mu) * 0.7;
}
// Air over a cloud sea is clearer than it should be: far rocks and the ground seen from orbit keep
// their colour, while the horizon still fades.
fn clear_air(dir: vec3f, dist: f32) -> vec4f {
    let level = 1.0 - smoothstep(0.08, 0.45, -dot(dir, g.up.xyz));
    return air(dir, dist * mix(1.0, mix(0.28, 1.0, smoothstep(5000.0, 70000.0, dist) * level), g.sea.z));
}
// Haze and the cloud sea's mist between the head and a point at a height.
fn veil(rel: vec3f, height: f32) -> vec4f {
    let dist = length(rel);
    var a = clear_air(rel / dist, dist);
    if (g.sea.z > 0.5) {
        let hi = max(height, g.up.w) + 15.0; let lo = min(height, g.up.w) - 15.0;
        let inside = max(min(hi, g.sea.x) - max(lo, g.sea.x - 700.0), 0.0) / (hi - lo);
        let radial = normalize(rel - g.planet.xyz);
        // Seen from far above, closed cloud lets nothing through.
        let thin = mix(380.0, 105.0, smoothstep(3000.0, 14000.0, dist) * smoothstep(200.0, 2000.0, g.up.w - g.sea.x));
        let m = exp(-inside * dist / thin * smoothstep(0.465, 0.56, sea_cover(radial)));
        a = vec4f(a.rgb + mist_color(radial) * (1.0 - m) * a.a, a.a * m);
    }
    return a;
}
fn azimuth(dir: vec3f) -> f32 {
    let h = dir - g.up.xyz * dot(dir, g.up.xyz);
    return acos(clamp(dot(h, g.sun_h.xyz) / max(length(h), 1e-5), -1.0, 1.0)) / PI;
}
fn zenith(dir: vec3f) -> f32 { return acos(clamp(dot(dir, g.up.xyz), -1.0, 1.0)); }

// Light scattered in (rgb) and share that passes through (a), all the way to space.
// A planet that comes into range gains its air little by little.
fn arriving(a: vec4f) -> vec4f { return mix(vec4f(0.0, 0.0, 0.0, 1.0), a, g.horizon.z); }
fn sky(dir: vec3f) -> vec4f {
    if (g.horizon.w < 0.5) { return vec4f(0.0, 0.0, 0.0, 1.0); }
    let th = zenith(dir);
    if (th < g.horizon.y) { return vec4f(0.0, 0.0, 0.0, 1.0); }
    let x = clamp((g.horizon.x - th) / (g.horizon.x - g.horizon.y), 0.0, 1.0);
    let n = vec2f(textureDimensions(t_sky));
    let uv = vec2f(azimuth(dir), sqrt(x)) * (1.0 - 1.0 / n) + 0.5 / n;
    let s = textureSampleLevel(t_sky, lin, uv, 0.0);
    // Fade the rim seen from space.
    let edge = select(1.0, smoothstep(0.0, 0.06, 1.0 - x), g.horizon.y > 0.0);
    return arriving(vec4f(s.rgb * edge, mix(1.0, s.a, edge)));
}

struct Span { near: f32, far: f32 }
// Above zero where a line of sight meets the ground.
fn to_ground(mu: f32) -> f32 {
    let b = (g.planet.w + g.up.w) * mu;
    return select(-1.0, b * b - g.up.w * (2.0 * g.planet.w + g.up.w), mu < 0.0);
}
// Table and lookup must agree on which side of the horizon they are: the angle alone is too coarse to tell.
fn air_span(mu: f32, below: bool) -> Span {
    let R = g.planet.w; let alt = g.up.w; let r = R + alt; let H = g.mie.z;
    let b = r * mu;
    let ca = (alt - H) * (r + R + H);
    let da = max(b * b - ca, 0.0);               // top of the atmosphere
    let near = select(0.0, max(-b - sqrt(da), 0.0), alt > H);
    var far = -b + sqrt(da);
    if (below) { far = -b - sqrt(max(to_ground(mu), 0.0)); }
    return Span(near, max(far, near + 1.0));
}
// Haze between the head and a point.
fn air(dir: vec3f, dist: f32) -> vec4f {
    if (g.horizon.w < 0.5) { return vec4f(0.0, 0.0, 0.0, 1.0); }
    let mu = clamp(dot(dir, g.up.xyz), -1.0, 1.0);
    let th = acos(mu);
    let n = vec3f(textureDimensions(t_air));
    let below = to_ground(mu) > 0.0;
    var v: f32;
    let px = 0.5 / n.y;
    if (!below) {
        let x = clamp((g.horizon.x - th) / (g.horizon.x - g.horizon.y), 0.0, 1.0);
        v = 0.5 - px - sqrt(x) * (0.5 - 2.0 * px);
    } else {
        let x = clamp((th - g.horizon.x) / (PI - g.horizon.x), 0.0, 1.0);
        v = 0.5 + px + sqrt(x) * (0.5 - 2.0 * px);
    }
    let s = air_span(mu, below);
    let w = sqrt(clamp((dist - s.near) / (s.far - s.near), 0.0, 1.0));
    let u = azimuth(dir) * (1.0 - 1.0 / n.x) + 0.5 / n.x;
    return arriving(textureSampleLevel(t_air, lin, vec3f(u, v, w * (1.0 - 1.0 / n.z) + 0.5 / n.z), 0.0));
}

fn cloud_cover(dir: vec3f) -> f32 {
    // Two slowly drifting layers, so the pattern evolves instead of just sliding.
    let a = g.time.x * 0.0006;
    let d1 = vec3f(dir.x * cos(a) - dir.z * sin(a), dir.y, dir.x * sin(a) + dir.z * cos(a));
    let d2 = vec3f(dir.x * cos(a * 0.4) + dir.z * sin(a * 0.4), dir.y, -dir.x * sin(a * 0.4) + dir.z * cos(a * 0.4));
    let n = textureSampleLevel(t_cloud, lin, d1, 0.0).r * 0.62 + textureSampleLevel(t_cloud, lin, d2.zxy, 0.0).g * 0.38;
    return n;
}
fn cloud_density(n: f32) -> f32 {
    let t = mix(0.78, 0.36, g.sun_h.w);
    return smoothstep(t, t + 0.16, n);
}
fn cloud_shadow(radial: vec3f, alt: f32) -> f32 {
    let mu = dot(radial, g.sun.xyz);
    let lift = max(g.mie.w - alt, 0.0) / max(mu, 0.12);
    let d = normalize(radial * (g.planet.w + alt) + g.sun.xyz * lift);
    return 1.0 - 0.78 * cloud_density(cloud_cover(d) + 0.05) * step(alt, g.mie.w);
}

fn ring_band(x: f32, lod: f32) -> vec2f {
    // Brightness and opacity across the rings, x in 0..1.
    let n = textureSampleLevel(t_tile, rep, vec2f(x * 0.9, 0.13), lod).r * 0.6 + textureSampleLevel(t_tile, rep, vec2f(x * 4.0, 0.61), max(lod + 2.0, 1.0)).g * 0.4;
    let gap = smoothstep(0.0, 0.015, abs(x - 0.62) - 0.02);
    return vec2f(0.55 + 0.6 * n, smoothstep(0.0, 0.04, x) * smoothstep(1.0, 0.94, x) * gap * smoothstep(0.25, 0.62, n + 0.12));
}

fn finish_color(c: vec3f) -> vec3f {
    let e = c * g.time.y;
    let x = max(mix(vec3f(dot(e, vec3f(0.2126, 0.7152, 0.0722))), e, g.style_a.w), vec3f(0.0));
    // Filmic curve that keeps saturated colours lively.
    let m = clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
    if (g.time.z < 0.5) { return m; }
    return select(1.055 * pow(m, vec3f(1.0 / 2.4)) - 0.055, m * 12.92, m < vec3f(0.0031308));
}
// Other bodies sit so far from the sun that the direction is the same across one body.
fn sun_at(center: vec3f) -> vec3f { return normalize(g.sun_pos.xyz - center); }

// ---- Shape of the cloud sea ----
const TILE_A = 11300.0;
const TILE_B = 4100.0;
struct Billow { height: f32, slope: vec3f }
fn billow_at(p: vec3f, w: vec3f, tile: f32, lod: f32) -> Billow {
    let q = p / tile;
    // Most places need one of the three projections only.
    var x = vec4f(0.0); var y = x; var z = x;
    if (w.x > 0.0) { x = textureSampleLevel(t_billow, rep, q.yz, 0, lod); }
    if (w.y > 0.0) { y = textureSampleLevel(t_billow, rep, q.zx, 0, lod); }
    if (w.z > 0.0) { z = textureSampleLevel(t_billow, rep, q.xy, 0, lod); }
    let gx = (x.yz - 0.5) * 24.0; let gy = (y.yz - 0.5) * 24.0; let gz = (z.yz - 0.5) * 24.0;
    return Billow((x.x * w.x + y.x * w.y + z.x * w.z) / 0.8,
        (vec3f(0.0, gx) * w.x + vec3f(gy.y, 0.0, gy.x) * w.y + vec3f(gz, 0.0) * w.z) / tile);
}
fn sides(n: vec3f) -> vec3f { let m = n * n * n * n; let w = max(m * m - 0.02 * max(m.x, max(m.y, m.z)) * max(m.x, max(m.y, m.z)), vec3f(0.0)); return w / (w.x + w.y + w.z); }

// Height of the heaps, 0..1, for a mesh with points `step_m` metres apart.
fn billow_height(P: vec3f, w: vec3f, step_m: f32) -> f32 {
    return billow_at(P, w, TILE_A, max(log2(step_m / TILE_A * 512.0), 1.0)).height * 0.62 + billow_at(P, w, TILE_B, max(log2(step_m / TILE_B * 512.0), 1.0)).height * 0.38;
}
// Cloud piles up around groups of rocks: height 0..1 and how it falls off outwards.
fn piles(rel: vec3f) -> vec4f {
    var out = vec4f(0.0);
    for (var i = 0u; i < 8u; i++) {
        let p = g.piles[i];
        if (p.w <= 0.0) { break; }
        let d = rel - p.xyz;
        let flat = d - g.up.xyz * dot(d, g.up.xyz);
        // A wall around the group, a little lower in its middle.
        let x = dot(flat, flat) / (p.w * p.w);
        let k = exp(-x * x) * (1.0 - smoothstep(0.75, 0.99, length(p.xyz) / g.sun_x.w));
        if (k > out.w) { out = vec4f(flat * (-4.0 * x * k / (p.w * p.w)), k); }
    }
    return out;
}
// Height of the cloud surface against its mean level, from billows and piles, each 0..1.
fn sea_shape(h: f32, pile: f32, cover: f32) -> f32 {
    return (h - 0.5) * g.sea.y * 2.6 + pile * (180.0 + 620.0 * h) + (cloud_mass(cover) - 0.4) * 750.0;
}
