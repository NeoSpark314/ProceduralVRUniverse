struct Patch {
    center: vec3f, slot: u32,
    c0: vec3f, half: f32,
    u: vec3f, au: f32,
    v: vec3f, av: f32,
    morph_end: f32, fade: f32, edge: f32, level: f32,
    tile_big: vec4f,   // offset, scale
    tile_small: vec4f,
}
struct Vertex { height: f32, normal: u32, normal_coarse: u32, material: u32 }
@group(2) @binding(0) var<storage, read> patches: array<Patch>;
@group(2) @binding(1) var<storage, read> pool: array<Vertex>;

struct V {
    @builtin(position) pos: vec4f,
    @location(0) rel: vec3f,
    @location(1) normal: vec3f,
    @location(2) height: f32,
    @location(3) material: vec4f,
    @location(4) tile: vec4f,
    @location(5) haze: vec4f,
    @location(6) light: vec3f,
    @location(7) @interpolate(flat) level: f32,
}
fn oct_decode(e: u32) -> vec3f {
    let p = unpack2x16snorm(e);
    let z = 1.0 - abs(p.x) - abs(p.y);
    let t = max(-z, 0.0);
    return normalize(vec3f(p.x - select(-t, t, p.x >= 0.0), p.y - select(-t, t, p.y >= 0.0), z));
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> V {
    let p = patches[ii];
    // Indices beyond the grid are skirt vertices: the edge again, pushed down.
    let skirt = vi >= 1089u;
    var i: u32; var j: u32;
    if (skirt) {
        let k = vi - 1089u; let e = k % 33u;
        switch k / 33u {
            case 0u: { i = e; j = 0u; }
            case 1u: { i = e; j = 32u; }
            case 2u: { i = 0u; j = e; }
            default: { i = 32u; j = e; }
        }
    } else { i = vi % 33u; j = vi / 33u; }

    let R = g.planet.w;
    let first = p.slot * 1089u;
    let own = pool[first + j * 33u + i];
    let far = pool[first + (j & 62u) * 33u + (i & 62u)];
    let dir0 = normalize(p.c0);

    // How far this vertex has slid towards its place in the parent's coarser grid.
    let off0 = dir_offset(p.c0, p.half, p.u, p.au, p.v, p.av, vec2f(f32(i), f32(j)) / 32.0);
    let at = p.center + off0 * R + (dir0 + off0) * max(own.height, 0.0);
    let d = length(at) / p.morph_end;
    let m = max(clamp((d - g.opts.x) / (1.0 - g.opts.x), 0.0, 1.0), 1.0 - p.fade);

    let st = (vec2f(f32(i), f32(j)) - vec2f(f32(i & 1u), f32(j & 1u)) * m) / 32.0;
    let off = dir_offset(p.c0, p.half, p.u, p.au, p.v, p.av, st);
    let radial = normalize(dir0 + off);
    let h = mix(own.height, far.height, m);
    var rel = p.center + off * R + (dir0 + off) * max(h, 0.0);
    if (skirt) { rel -= radial * p.edge * 0.03; }

    var o: V;
    o.pos = view.view_proj * vec4f(rel, 1.0);
    o.rel = rel;
    o.normal = mix(oct_decode(own.normal), oct_decode(far.normal_coarse), m);
    o.height = h;
    o.material = mix(unpack4x8unorm(own.material), unpack4x8unorm(far.material), m);
    o.tile = vec4f(p.tile_big.xy + st * p.tile_big.z, p.tile_small.xy + st * p.tile_small.z);
    let dist = length(rel);
    o.haze = vec4f(0.0, 0.0, 0.0, 1.0);
    if (g.time.w < 0.5) { o.haze = air(rel / dist, dist); }
    let alt = max(h, 0.0);
    o.light = sun_light(alt, dot(radial, g.sun.xyz)) * cloud_shadow(radial, alt);
    o.level = p.level;
    return o;
}

@fragment
fn fs(i: V) -> @location(0) vec4f {
    let dist = length(i.rel);
    let dir = i.rel / dist;
    let up = normalize(i.rel - g.planet.xyz);
    let big = textureSample(t_tile, rep, i.tile.xy);
    let small = textureSample(t_tile, rep, i.tile.zw);
    // Far away the repeating pattern would show as a grid, so it fades to its average.
    let plain = smoothstep(1800.0, 9000.0, dist);
    let noise = mix(mix(big, small, 0.45), vec4f(0.5), plain);
    // Browsers only allow derivatives outside branches.
    let gx = dpdx(i.tile.zw); let gy = dpdy(i.tile.zw);
    let N = normalize(i.normal);
    let sun = g.sun.xyz;
    let mu = dot(up, sun);
    let amb = skylight(mu);

    var c: vec3f;
    if (i.height > 0.0) {
        let slope = dot(N, up);
        let albedo = ground_color(g.pal, g.style_b.x, i.height, slope, i.material.x, i.material.y, i.material.z, noise, mix(big.y, 0.5, plain),
            mix(0.25, 0.85, smoothstep(g.style_b.z * 0.25, g.style_b.z * 0.95, dist)));
        let ao = 0.35 + 0.65 * i.material.w;
        let diff = max(dot(N, sun), 0.0);
        // Warm light bounced from sunlit ground fills the shadows.
        let bounce = i.light * 0.10 * max(0.6 - 0.4 * dot(N, sun), 0.0) * max(dot(up, sun), 0.0);
        c = albedo * (i.light * SUN_POWER * diff * 0.30 * mix(ao, 1.0, 0.5) + (amb * (0.55 + 0.45 * slope) + bounce * SUN_POWER * 0.3) * ao);
    } else {
        let t = g.time.x;
        let r1 = textureSampleGrad(t_tile, rep, i.tile.zw + vec2f(t * 0.011, t * 0.007), gx, gy).xy;
        let r2 = textureSampleGrad(t_tile, rep, i.tile.zw * 0.37 - vec2f(t * 0.005, t * 0.009), gx * 0.37, gy * 0.37).zw;
        let calm = 1.0 / (1.0 + dist * 0.00015);
        // The wave pattern repeats, so it goes before the repeats get small enough to form a grid.
        let q = (r1 + r2 - 1.0) * 0.19 * (1.0 - smoothstep(150.0, 1600.0, dist));
        let side = normalize(cross(up, vec3f(0.31, 0.77, 0.56)));
        let W = normalize(up + side * q.x + cross(up, side) * q.y);
        let depth = -i.height;
        let body = water_color(g.pal, depth + (noise.x - 0.5) * 12.0);
        let refl = reflect(dir, W);
        let fres = 0.03 + 0.97 * pow(clamp(1.0 + dot(dir, W), 0.0, 1.0), 5.0);
        let lift = normalize(refl + up * max(0.02 - dot(refl, up), 0.0));
        let glint = pow(max(dot(refl, sun), 0.0), mix(60.0, 420.0, calm));
        c = body * (i.light * SUN_POWER * 0.30 * max(dot(W, sun), 0.0) + amb);
        // Glowing water after sunset: bright along the shore, drifting veils further out.
        c += night_glow(mu) * (2.0 * exp(-depth / 4.0) + 0.55 * smoothstep(0.58, 0.76, noise.z + (r1.x - 0.5) * 0.3));
        c = mix(c, sky(lift).rgb, fres) + i.light * glint * SUN_POWER * 0.9 * (0.2 + fres);
        // Foam lines that roll in along the shore.
        let wave = sin(depth * 0.55 - t * 0.9 + noise.y * 9.0) * 0.5 + 0.5;
        let foam = smoothstep(9.0, 0.5, depth) * smoothstep(0.55, 0.85, wave * 0.6 + mix(small.z, 0.5, smoothstep(150.0, 1600.0, dist)) * 0.6) + smoothstep(1.6, 0.2, depth) * 0.8;
        c = mix(c, vec3f(0.85) * (i.light * SUN_POWER * 0.28 * max(dot(up, sun), 0.0) + amb), clamp(foam, 0.0, 1.0) * 0.8 * (1.0 - 0.85 * plain));
    }
    var haze = i.haze;
    if (g.time.w > 0.5) { haze = air(dir, dist); }
    c = c * haze.a + haze.rgb;
    if (g.opts.z > 0.5) {
        let k = i.level * 2.4;
        c = mix(c, vec3f(0.5 + 0.5 * cos(k), 0.5 + 0.5 * cos(k + 2.1), 0.5 + 0.5 * cos(k + 4.2)), 0.55);
    }
    return vec4f(finish_color(c), 1.0);
}
