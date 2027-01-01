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
    textureStore(out_tex, id.xy, id.z, vec4f(r, g1, 0.0, 1.0));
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
        let t = terrain(s, first, d * R, d.y, 5u);
        if (t.height > 0.0) {
            c = ground_color(b.pal, 0.9, t.height, 0.93 - 0.20 * smoothstep(1200.0, 3600.0, t.height), t.temperature, t.moisture, t.mesa, vec4f(0.5));
        } else { c = water_color(b.pal, -t.height); }
        // Same clouds statistics as the real layer, close enough from afar.
        let cl = smoothstep(0.62, 0.80, clamp(0.5 + fbm(swirl(d, 2.3, 0.35) * 3.1 + b.seed, 7u) * 1.25, 0.0, 1.0));
        c = mix(c, vec3f(0.8), cl * b.pal[0].w);
    }
    textureStore(out_tex, id.xy, b.face_base + id.z, vec4f(clamp(c, vec3f(0.0), vec3f(1.0)), 1.0));
}
fn rnd1(x: f32) -> f32 { return f32(hash3(vec3i(i32(x), 7, 13)) & 0xffffu) / 65536.0; }
