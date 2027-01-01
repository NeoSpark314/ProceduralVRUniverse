// The cloud sea: one solid, softly shaded surface. Its mesh is a disc around the head that reaches
// the horizon, with rings that widen with distance; its shape and light belong to the planet.
const SEA_SPOKES = 112u;
const SEA_RINGS = 64u;
const TILE_A = 19000.0;
const TILE_B = 5300.0;
struct SeaV { @builtin(position) pos: vec4f, @location(0) rel: vec3f }

struct Billow { height: f32, slope: vec3f }
fn billow_at(p: vec3f, w: vec3f, tile: f32, lod: f32) -> Billow {
    let q = p / tile;
    let x = textureSampleLevel(t_billow, rep, q.yz, 0, lod);
    let y = textureSampleLevel(t_billow, rep, q.zx, 0, lod);
    let z = textureSampleLevel(t_billow, rep, q.xy, 0, lod);
    let gx = (x.yz - 0.5) * 24.0; let gy = (y.yz - 0.5) * 24.0; let gz = (z.yz - 0.5) * 24.0;
    return Billow((x.x * w.x + y.x * w.y + z.x * w.z) / 0.8,
        (vec3f(0.0, gx) * w.x + vec3f(gy.y, 0.0, gy.x) * w.y + vec3f(gz, 0.0) * w.z) / tile);
}
fn sides(n: vec3f) -> vec3f { let w = n * n * n * n; return w / (w.x + w.y + w.z); }

@vertex
fn sea_vs(@builtin(vertex_index) vi: u32) -> SeaV {
    let i = vi % (SEA_SPOKES + 1u); let j = vi / (SEA_SPOKES + 1u);
    let R = g.planet.w; let alt = g.up.w; let up = g.up.xyz;
    let top = g.sea.x + g.sea.y;
    // As far as the cloud tops can rise above the horizon.
    let reach = min(acos(clamp(R / (R + max(alt, 0.0)), 0.0, 1.0)) + acos(R / (R + top)) + 0.01, 1.7);
    let near = clamp(abs(alt - g.sea.x) * 0.04, 25.0, 4000.0) / R;
    let t = f32(j) / f32(SEA_RINGS);
    let phi = near * (pow(reach / near + 1.0, t) - 1.0);
    let a = f32(i) / f32(SEA_SPOKES) * 2.0 * PI;
    let axis = select(vec3f(0.0, 1.0, 0.0), vec3f(1.0, 0.0, 0.0), abs(up.y) > 0.9);
    let e1 = normalize(cross(up, axis)); let e2 = cross(up, e1);
    let flat_dir = e1 * cos(a) + e2 * sin(a);
    let s = sin(phi); let half = sin(phi * 0.5);
    let n = up * cos(phi) + flat_dir * s;
    let P = n * R;
    let w = sides(n);
    // Wide rings see a blurred surface, so it does not crawl as they move over it.
    let step_m = phi * R * 0.06;
    let h = billow_at(P, w, TILE_A, log2(max(step_m / TILE_A * 512.0, 1.0))).height * 0.72 + billow_at(P, w, TILE_B, log2(max(step_m / TILE_B * 512.0, 1.0))).height * 0.28;
    let cover = smoothstep(0.42, 0.60, sea_cover(n));
    let H = g.sea.x + (h - 0.55) * g.sea.y * 1.6 - (1.0 - cover) * 500.0;
    var o: SeaV;
    o.rel = flat_dir * ((R + H) * s) + up * (H - alt - (R + H) * 2.0 * half * half);
    o.pos = view.view_proj * vec4f(o.rel, 1.0);
    return o;
}

@fragment
fn sea_fs(i: SeaV) -> @location(0) vec4f {
    let P = i.rel - g.planet.xyz;
    let up = normalize(P);
    let dist = length(i.rel);
    let dir = i.rel / dist;
    let sun = g.sun.xyz;
    let w = sides(up);
    let px = max(length(dpdx(P)), length(dpdy(P)));
    let a = billow_at(P, w, TILE_A, log2(max(px / TILE_A * 512.0, 1.0)));
    let b = billow_at(P, w, TILE_B, log2(max(px / TILE_B * 512.0, 1.0)));
    // Light uses blurred heaps: soft cloud, not cracked plaster. Fine detail stays in the colour.
    let soft = billow_at(P, w, TILE_A, log2(max(px / TILE_A * 512.0, 1.0)) + 2.3);
    let fine = billow_at(P, w, TILE_B, log2(max(px / TILE_B * 512.0, 1.0)) + 1.6);
    let edge = sea_cover(up) + (a.height - 0.5) * 0.10 + (b.height - 0.5) * 0.05;
    let alpha = smoothstep(0.47, 0.515, edge) * smoothstep(50.0, 520.0, dist);
    if (alpha < 0.01) { discard; }
    let h = a.height * 0.65 + b.height * 0.35;
    let slope = (soft.slope * mix(3.4, 1.6, smoothstep(30000.0, 110000.0, dist)) + a.slope * 0.35 + fine.slope * 0.6) * g.sea.y;
    let N = normalize(up - slope);
    let mu = dot(up, sun);
    let below = step(0.0, dot(dir, up)) * step(g.up.w, g.sea.x);
    let shade = landmark_shadow(i.rel);
    // Cloud scatters light: it wraps around, and valleys stay darker than crowns.
    let wrap = smoothstep(-0.30, 0.85, dot(N, sun) - mu * 0.35 + 0.08);
    let crown = smoothstep(0.15, 0.85, h);
    let light = sun_light(g.sea.x, mu) * SUN_POWER * CLOUD_TINT;
    // Broad patches of peach, as if painted in two passes.
    let broad = textureSampleLevel(t_cloud, lin, up.yzx, 0.0).r;
    let warm = mix(vec3f(1.0, 0.70, 0.52), vec3f(1.0, 0.96, 0.90), clamp(crown * 0.9 + (broad - 0.45) * 1.2, 0.0, 1.0));
    let silver = pow(max(dot(dir, sun), 0.0), 6.0) * 0.06;
    var c = light * warm * (0.025 + 0.175 * wrap * (0.35 + 0.65 * crown) + silver) * mix(0.10, 1.0, shade) * smoothstep(-0.06, 0.10, mu)
        + skylight(mu) * (0.34 + 0.38 * crown);
    c = mix(c, light * 0.035 + skylight(mu) * (0.35 + 0.2 * b.height), below);
    let haze = clear_air(dir, dist);
    return vec4f(finish_color(c * haze.a + haze.rgb) * alpha, alpha);
}
