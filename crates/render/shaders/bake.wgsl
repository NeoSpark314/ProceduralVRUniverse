// One-off bakes at load: cloud patterns, deep space and the look of every planet from afar.
struct Bake { shape: u32, face_base: u32, seed: f32, res: f32, pal: array<vec4f, 8> }
@group(0) @binding(2) var<uniform> b: Bake;
@group(0) @binding(3) var out_tex: texture_storage_2d_array<rgba8unorm, write>;

fn n3(p: vec3f) -> f32 { let c = floor(p); return noised(vec3i(c), p - c).x; }
fn fbm(p0: vec3f, oct: u32) -> f32 {
    var p = p0; var a = 0.5; var s = 0.0;
    for (var i = 0u; i < oct; i++) { s += a * n3(p); p = p * 2.03 + vec3f(17.1, 3.7, 9.2); a *= 0.5; }
    return s;
}
fn swirl(d: vec3f, f: f32, k: f32) -> vec3f {
    return d + vec3f(fbm(d * f + 5.3, 4u), fbm(d * f + 41.7, 4u), fbm(d * f - 23.9, 4u)) * k;
}

// Mirrors crates/world/src/system.rs::sea_cover.
fn sea_cover(d: vec3f) -> f32 {
    var p = d * 2.6 + 11.7; var a = 1.0; var s = 0.0;
    for (var i = 0; i < 3; i++) { s += a * n3(p); p = p * 2.1 + 3.3; a *= 0.5; }
    // Finer shapes the CPU leaves out; `hidden_by_sea` keeps a margin for them.
    for (var i = 0; i < 4; i++) { s += a * n3(p) * 0.9; p = p * 2.1 + 3.3; a *= 0.55; }
    return clamp(0.50 + s * 1.7, 0.0, 1.0);
}
@compute @workgroup_size(8, 8, 1)
fn clouds(@builtin(global_invocation_id) id: vec3u) {
    let d = face_dir(id.z, (vec2f(id.xy) + 0.5) / b.res);
    let q = swirl(d, 2.3, 0.35);
    // Weather systems decide where clouds gather, billows give them their edge.
    let weather = fbm(q * 3.1 + b.seed, 4u);
    let puff = 1.0 - abs(fbm(swirl(d, 7.0, 0.10) * 15.0 + b.seed, 6u)) * 2.4;
    let bank = fbm(q * 9.0 - b.seed, 6u);
    let r = clamp(0.47 + weather * 0.95 + (puff - 0.6) * 0.32 + bank * 0.35, 0.0, 1.0);
    let g1 = clamp(0.5 + fbm(q * 6.0 + 77.0, 6u) * 1.2, 0.0, 1.0);
    textureStore(out_tex, id.xy, id.z, vec4f(r, g1, sea_cover(d), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn space(@builtin(global_invocation_id) id: vec3u) {
    let d = face_dir(id.z, (vec2f(id.xy) + 0.5) / b.res);
    let axis = vec3f(0.0, 0.8, -0.6);
    let q = swirl(d, 1.7, 0.45);
    let band = exp(-pow(dot(d, axis) * 3.4 + fbm(q * 2.0, 5u) * 0.9, 2.0));
    let dust = smoothstep(-0.1, 0.35, fbm(q * 5.0 + 9.0, 6u));
    let neb = smoothstep(0.02, 0.5, fbm(q * 1.6 + 31.0, 6u));
    var c = vec3f(0.55, 0.48, 0.62) * band * (1.0 - 0.8 * dust);
    c += mix(vec3f(0.10, 0.24, 0.55), vec3f(0.62, 0.16, 0.38), smoothstep(-0.2, 0.25, n3(q * 2.3))) * neb * (0.35 + 0.6 * band);
    c += vec3f(0.012, 0.016, 0.03);
    textureStore(out_tex, id.xy, id.z, vec4f(clamp(c, vec3f(0.0), vec3f(1.0)), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn planet(@builtin(global_invocation_id) id: vec3u) {
    if (f32(id.x) >= b.res || f32(id.y) >= b.res) { return; }
    let d = face_dir(id.z, (vec2f(id.xy) + 0.5) / b.res);
    let s = shapes[b.shape];
    var c: vec3f;
    if (s.kind == 1u) {
        // Gas giant: latitude bands, sheared and broken up by turbulence.
        let lat = d.y;
        let t = swirl(vec3f(d.x, d.y * 3.2, d.z), 2.2, 0.22);
        let wob = fbm(vec3f(d.x * 2.2, lat * 15.0, d.z * 2.2) + b.seed, 5u) * 0.055 + fbm(t * 5.0, 5u) * 0.045;
        let y = (lat + wob) * 8.5;
        let i = floor(y); let f = smoothstep(0.25, 0.75, fract(y));
        let a = b.pal[u32(rnd1(i) * 7.99)].rgb; let e = b.pal[u32(rnd1(i + 1.0) * 7.99)].rgb;
        c = mix(a, e, f) * (0.86 + 0.5 * fbm(vec3f(t.x * 7.0, t.y * 15.0, t.z * 7.0), 5u));
        // One great storm.
        let st = normalize(vec3f(0.55, -0.33, 0.77));
        let sd = vec2f(dot(d - st, normalize(cross(st, vec3f(0.0, 1.0, 0.0)))), (d.y - st.y) * 1.9);
        let sr = length(sd) * 5.0;
        if (dot(d, st) > 0.0) { c = mix(c, b.pal[3].rgb * (0.9 + 0.25 * sin(sr * 14.0 + atan2(sd.y, sd.x) * 2.0)), smoothstep(1.0, 0.8, sr) * 0.85); }
    } else {
        let first = b.shape * OCTAVES;
        let R = s.radius;
        let t = terrain(s, first, d * R, d, 5u);
        if (t.height > 0.0) {
            c = ground_color(b.pal, 0.9, t.height, 0.93 - 0.20 * smoothstep(1200.0, 3600.0, t.height), t.temperature, t.moisture, t.mesa, vec4f(0.5), 0.5, 0.9);
        } else { c = water_color(b.pal, -t.height); }
        // Same clouds statistics as the real layer, close enough from afar.
        let cl = smoothstep(0.62, 0.80, clamp(0.5 + fbm(swirl(d, 2.3, 0.35) * 3.1 + b.seed, 7u) * 1.25, 0.0, 1.0));
        c = mix(c, vec3f(0.8), cl * b.pal[0].w);
        if (b.pal[1].w > 0.5) { c = mix(c, vec3f(0.80, 0.75, 0.66), smoothstep(0.47, 0.53, sea_cover(d))); }
    }
    textureStore(out_tex, id.xy, b.face_base + id.z, vec4f(clamp(c, vec3f(0.0), vec3f(1.0)), 1.0));
}
fn rnd1(x: f32) -> f32 { return f32(hash3(vec3i(i32(x), 7, 13)) & 0xffffu) / 65536.0; }

// Towering cloud banks for the distance, drawn later as flat cards. Each is a heap of balls
// with puffy surfaces. Stored: normal (right, up), share of light from the sky, opacity.
fn heap(p: vec2f, card: f32) -> vec2f {
    // Front surface and how deep the point sits inside the outline.
    var sum = 0.0; var total = 1e-6; var inside = -1.0;
    for (var i = 0.0; i < 30.0; i += 1.0) {
        let a = rnd1(card * 101.0 + i * 3.0); let b2 = rnd1(card * 101.0 + i * 3.0 + 1.0); let c = rnd1(card * 101.0 + i * 3.0 + 2.0);
        var at: vec2f; var r: f32;
        if (i < 11.0) {
            // A continuous base.
            r = mix(0.07, 0.12, b2);
            at = vec2f(0.14 + 0.072 * i, 0.10 + 0.05 * a);
        } else {
            // Two towers that narrow towards the top.
            let second = (u32(i) & 1u) == 1u;
            let t = (i - 11.0) / 18.0;
            let core = select(0.36, 0.64, second) + (rnd1(card + 900.0) - 0.5) * 0.14;
            let top = select(0.72, 0.46, second != (rnd1(card + 300.0) > 0.5)) * mix(0.8, 1.1, rnd1(card + 500.0));
            r = mix(0.15, 0.085, t) * mix(0.8, 1.1, b2);
            at = vec2f(core + (a - 0.5) * mix(0.36, 0.10, t), 0.13 + (top - 0.05) * t);
        }
        at = vec2f(clamp(at.x, r + 0.03, 0.97 - r), min(at.y, 0.93 - r));
        let d = (p - at) / r;
        let q = 1.0 - dot(d, d);
        inside = max(inside, q * r);
        // Blend the balls into one mass instead of a pile.
        let w = exp(q * 2.6);
        total += w;
        sum += w * (sqrt(max(q, 0.0)) * r + (c - 0.5) * 0.05);
    }
    return vec2f(sum / total * 1.5, inside);
}
fn puffs(p: vec2f, card: f32) -> f32 {
    var s = 0.0; var a = 0.5; var q = vec3f(p * 9.0, card * 7.7 + 0.5);
    for (var i = 0; i < 5; i++) { s += a * (1.0 - 2.6 * abs(n3(q))); q = q * 2.07 + 3.1; a *= 0.5; }
    return s;
}
@compute @workgroup_size(8, 8, 1)
fn cards(@builtin(global_invocation_id) id: vec3u) {
    if (f32(id.x) >= b.res || f32(id.y) >= b.res) { return; }
    let card = f32(id.z);
    let uv = (vec2f(id.xy) + 0.5) / b.res;
    let p0 = vec2f(uv.x, 1.0 - uv.y);
    let warp = vec2f(n3(vec3f(p0 * 7.0, card + 0.3)), n3(vec3f(p0 * 7.0, card + 20.3))) * 0.05;
    let p = p0 + warp;
    let e = 0.006;
    let k = 0.014;
    let h0 = heap(p, card);
    let f0 = puffs(p, card);
    let hx = heap(p + vec2f(e, 0.0), card).x + k * puffs(p + vec2f(e, 0.0), card);
    let hy = heap(p + vec2f(0.0, e), card).x + k * puffs(p + vec2f(0.0, e), card);
    let z = h0.x + k * f0;
    let n = normalize(vec3f(clamp(z - hx, -0.03, 0.03), clamp(z - hy, -0.03, 0.03), e));
    let solid = smoothstep(-0.014, 0.022, h0.y + 0.045 * (f0 - 0.30));
    // A flat, soft base.
    let alpha = solid * smoothstep(0.03, 0.15, p0.y + 0.05 * f0) * smoothstep(0.0, 0.03, min(uv.x, 1.0 - uv.x));
    let sky_light = clamp(0.95 * smoothstep(0.05, 0.50, p0.y) + 0.10 + 0.12 * (f0 - 0.3), 0.0, 1.0);
    textureStore(out_tex, id.xy, id.z, vec4f(n.xy * 0.5 + 0.5, sky_light, alpha));
}

// Billows of the cloud sea, a seamless tile: height, slope, and a finer pattern.
fn domes(p: vec2f, cells: i32, salt: i32) -> f32 {
    let q = p * f32(cells);
    let c = vec2i(floor(q));
    var top = 0.0;
    for (var j = -1; j <= 1; j++) { for (var i = -1; i <= 1; i++) {
        let k = c + vec2i(i, j);
        let w = ((k % cells) + cells) % cells;
        let h = hash3(vec3i(w, salt));
        let at = vec2f(k) + vec2f(f32(h & 255u), f32((h >> 8u) & 255u)) / 255.0;
        let r = 0.65 + 0.45 * f32((h >> 16u) & 255u) / 255.0;
        let d = (q - at) / r;
        // Round heads with creases between them, like cauliflower.
        top = max(top, sqrt(max(1.0 - dot(d, d), 0.0)));
    } }
    return top;
}
fn billow(p: vec2f) -> f32 {
    // Bent coordinates, so the heaps are not round.
    let t = p * 2.0 * 3.14159265;
    let q = p + vec2f(sin(t.y * 2.0 + 1.0) + sin(t.y * 5.0 + t.x), sin(t.x * 2.0) + sin(t.x * 5.0 - t.y * 2.0)) * 0.018;
    var s = domes(q, 5, 3) * (0.55 + 0.25 * sin(t.x + 1.0) * sin(t.y));
    if (b.res > 40.0) { s += domes(q + 0.37, 11, 5) * 0.27; }
    if (b.res > 90.0) { s += domes(q + 0.11, 25, 7) * 0.13; }
    if (b.res > 200.0) { s += domes(p + 0.71, 53, 9) * 0.06; }
    return s;
}
@compute @workgroup_size(8, 8, 1)
fn billows(@builtin(global_invocation_id) id: vec3u) {
    if (id.z > 0u || f32(id.x) >= b.res || f32(id.y) >= b.res) { return; }
    let p = (vec2f(id.xy) + 0.5) / b.res;
    let e = 1.0 / b.res;
    let h = billow(p);
    let g2 = vec2f(billow(p + vec2f(e, 0.0)) - billow(p - vec2f(e, 0.0)), billow(p + vec2f(0.0, e)) - billow(p - vec2f(0.0, e))) / (2.0 * e);
    textureStore(out_tex, id.xy, 0u, vec4f(h * 0.8, clamp(g2 / 24.0 + 0.5, vec2f(0.0), vec2f(1.0)), 1.0));
}
