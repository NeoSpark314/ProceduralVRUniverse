struct V {
    @builtin(position) pos: vec4f,
    @location(0) rel: vec3f,
    @location(1) normal: vec3f,
    @location(2) height: f32,
    @location(3) material: vec4f,
    @location(4) tile: vec4f,
    @location(5) haze: vec4f,
    @location(6) light: vec3f,
    @location(7) river: vec3f,   // distance to its middle, half its width, level of detail for the debug view
}
// One layer of rock: how its face leans up (ledge) or down (undercut), and its dark joint.
fn layer_edge(x: f32) -> vec2f {
    let i = floor(x); let f = x - i;
    let cut = 0.3 + 0.4 * fract(sin(i * 12.9898) * 43758.5453);
    let v = select(f / cut, (f - cut) / (1.0 - cut), f > cut);
    return vec2f(smoothstep(0.78, 1.0, v) - (1.0 - smoothstep(0.0, 0.16, v)), 1.0 - smoothstep(0.0, 0.14, v));
}
@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) ii: u32) -> V {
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
    if (skirt) { rel -= radial * p.edge * 0.08; }

    var o: V;
    o.pos = view.view_proj * vec4f(rel, 1.0);
    o.rel = rel;
    o.normal = mix(oct_decode(own.normal), oct_decode(far.normal_coarse), m);
    o.height = h;
    o.material = mix(unpack4x8unorm(own.material), unpack4x8unorm(far.material), m);
    o.tile = vec4f(p.tile_big.xy + st * p.tile_big.z, p.tile_small.xy + st * p.tile_small.z);
    let dist = length(rel);
    o.haze = vec4f(0.0, 0.0, 0.0, 1.0);
    if (g.time.w < 0.5) { o.haze = veil(rel, max(h, 0.0)); }
    let alt = max(h, 0.0);
    o.light = sun_light(alt, dot(radial, g.sun.xyz)) * cloud_shadow(radial, alt);
    o.river = vec3f(mix(unpack2x16snorm(own.river), unpack2x16snorm(far.river), m) * vec2f(16000.0, 400.0), p.level);
    return o;
}

@fragment
fn fs(i: V) -> @location(0) vec4f {
    let dist = length(i.rel);
    let dir = i.rel / dist;
    let up = normalize(i.rel - g.planet.xyz);
    let big = textureSample(t_tile, rep, i.tile.xy);
    let small = textureSample(t_tile, rep, i.tile.zw);
    // Browsers only allow derivatives outside branches.
    let gx = dpdx(i.tile.zw); let gy = dpdy(i.tile.zw);
    let river_px = max(fwidth(i.river.x), 0.01);
    // Mist or cloud hides this place completely: nothing below needs a look.
    if (g.style_b.w > 0.5 && i.haze.a < 0.004) { return vec4f(finish_color(i.haze.rgb), 1.0); }
    // Far away the repeating pattern would show as a grid, so it fades to its average.
    let plain = smoothstep(1800.0, 9000.0, dist);
    // Broad patches of the same brushwork take over there, each kilometres wide.
    let P = i.rel - g.planet.xyz;
    var broad = vec4f(0.5);
    if (plain > 0.0 && i.height > 0.0) {
        let x = billow_at(P, sides(up), 31000.0, max(log2(dist * 0.0012 / 31000.0 * 512.0), 0.0));
        broad = vec4f(x.height * 0.9, 0.5 + x.slope.x * 1.2, x.height, 0.5 + x.slope.z * 1.2);
    }
    let noise = mix(mix(big, small, 0.45), broad, plain);
    let N = normalize(i.normal);
    let sun = g.sun.xyz;
    let mu = dot(up, sun);
    let amb = skylight(mu);
    let sunlight = i.light * landmark_shadow(i.rel) * sea_shadow(up, max(i.height, 0.0), dist);

    // Rivers are painted per pixel, so they stay sharp and whole where the mesh is far coarser than they are.
    // Far away they are a little wider than real, and never thinner than a pixel: then they fade instead.
    let wide = i.river.y * (1.0 + 1.2 * smoothstep(8000.0, 60000.0, dist));
    let seen = max(wide, 0.8 * river_px);
    var wet = (1.0 - smoothstep(seen - 0.6 * river_px, seen + 0.6 * river_px, abs(i.river.x))) * min(wide / (0.8 * river_px), 1.0) * step(4.0, wide);
    if (i.height <= 0.0) { wet = 1.0; }
    var c = vec3f(0.0);
    if (wet < 0.999) {
        let slope = dot(N, up);
        // From high up one vertex stands for a whole valley side: bare rock or river sand there would draw a zigzag.
        let high = smoothstep(10000.0, 32000.0, dist);
        let valley = smoothstep(0.0, 25.0, i.river.y) * (1.0 - smoothstep(3000.0, 9000.0, abs(i.river.x)));
        let seen_slope = mix(slope, 1.0, high * max(1.0 - smoothstep(500.0, 1200.0, i.height), valley));
        let seen_height = i.height + 40.0 * high * valley;
        let albedo = ground_color(g.pal, g.style_b.x, seen_height, seen_slope, i.material.x, i.material.y, i.material.z, noise, mix(big.y, 0.5, plain),
            mix(0.25, 0.85, smoothstep(g.style_b.z * 0.25, g.style_b.z * 0.95, dist)));
        let ao = 0.35 + 0.65 * i.material.w;
        // Relief flattens with distance as the ground gets coarser; leaning its slopes more keeps it.
        let L = normalize(N + (N - up * slope) * 1.8 * smoothstep(12000.0, 120000.0, dist));
        // Steep ground is stacked rock, like the giant pillars: lit ledges, dark joints.
        let steep = (1.0 - smoothstep(0.74, 0.90, slope)) * (1.0 - smoothstep(25000.0, 70000.0, dist));
        var joint = 0.0;
        var M = L;
        if (steep > 0.0) {
            let warp = (big.x - 0.5) * 40.0 * (1.0 - plain);
            let a = layer_edge((i.height + warp) / 96.0);
            let b = layer_edge((i.height + warp * 0.5) / 17.0) * (1.0 - smoothstep(700.0, 4000.0, dist));
            M = normalize(L + up * (a.x * 0.75 + b.x * 0.4) * steep);
            joint = (a.y * 0.5 + b.y * 0.35) * steep;
        }
        let diff = max(dot(M, sun), 0.0) * (1.0 - joint);
        // Warm light bounced from sunlit ground fills the shadows.
        let bounce = i.light * 0.10 * max(0.6 - 0.4 * dot(N, sun), 0.0) * max(dot(up, sun), 0.0);
        c = albedo * (sunlight * SUN_POWER * diff * 0.30 * mix(ao, 1.0, 0.5) + (amb * (0.55 + 0.45 * slope) + bounce * SUN_POWER * 0.3) * ao * (1.0 - joint * 0.6));
    }
    if (wet > 0.001) {
        let land = c;
        let t = g.time.x;
        let r1 = textureSampleGrad(t_tile, rep, i.tile.zw + vec2f(t * 0.011, t * 0.007), gx, gy).xy;
        let r2 = textureSampleGrad(t_tile, rep, i.tile.zw * 0.37 - vec2f(t * 0.005, t * 0.009), gx * 0.37, gy * 0.37).zw;
        let calm = 1.0 / (1.0 + dist * 0.00015);
        // The wave pattern repeats, so it goes before the repeats get small enough to form a grid.
        let q = (r1 + r2 - 1.0) * 0.19 * (1.0 - smoothstep(150.0, 1600.0, dist));
        let side = normalize(cross(up, vec3f(0.31, 0.77, 0.56)));
        let W = normalize(up + side * q.x + cross(up, side) * q.y);
        let across = min(abs(i.river.x) / max(wide, 1.0), 1.0);
        let depth = select(0.5 + 26.0 * (1.0 - across * across), -i.height, i.height <= 0.0);
        let body = water_color(g.pal, depth + (noise.x - 0.5) * 12.0);
        let refl = reflect(dir, W);
        let fres = 0.03 + 0.97 * pow(clamp(1.0 + dot(dir, W), 0.0, 1.0), 5.0);
        let lift = normalize(refl + up * max(0.02 - dot(refl, up), 0.0));
        let glint = pow(max(dot(refl, sun), 0.0), mix(60.0, 420.0, calm));
        c = body * (sunlight * SUN_POWER * 0.30 * max(dot(W, sun), 0.0) + amb);
        // Glowing water after sunset: bright along the shore, drifting veils further out.
        c += night_glow(mu) * (2.0 * exp(-depth / 4.0) + 0.55 * smoothstep(0.58, 0.76, noise.z + (r1.x - 0.5) * 0.3));
        c = mix(c, sky(lift).rgb, fres) + sunlight * glint * SUN_POWER * 0.9 * (0.2 + fres);
        // From high above the sun paints a broad, soft path on the water.
        c += sunlight * SUN_POWER * vec3f(0.060, 0.052, 0.040) * pow(max(dot(reflect(dir, up), sun), 0.0), 9.0) * smoothstep(8000.0, 90000.0, dist);
        // Foam lines that roll in along the shore.
        let wave = sin(depth * 0.55 - t * 0.9 + noise.y * 9.0) * 0.5 + 0.5;
        let foam = smoothstep(9.0, 0.5, depth) * smoothstep(0.55, 0.85, wave * 0.6 + mix(small.z, 0.5, smoothstep(150.0, 1600.0, dist)) * 0.6) + smoothstep(1.6, 0.2, depth) * 0.8;
        c = mix(c, vec3f(0.85) * (i.light * SUN_POWER * 0.28 * max(dot(up, sun), 0.0) + amb), clamp(foam, 0.0, 1.0) * 0.8 * (1.0 - 0.85 * plain));
        c = mix(land, c, wet);
    }
    var haze = i.haze;
    if (g.time.w > 0.5) { haze = veil(i.rel, max(i.height, 0.0)); }
    c = c * haze.a + haze.rgb;
    if (g.opts.z > 0.5) {
        let k = i.river.z * 2.4;
        c = mix(c, vec3f(0.5 + 0.5 * cos(k), 0.5 + 0.5 * cos(k + 2.1), 0.5 + 0.5 * cos(k + 4.2)), 0.55);
    }
    return vec4f(finish_color(c), 1.0);
}
