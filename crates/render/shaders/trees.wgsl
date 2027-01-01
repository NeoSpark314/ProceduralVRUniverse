// Draws the trees that `trees_grow.wgsl` listed: small conifers of two cones.
@group(2) @binding(0) var<storage, read> trees: array<Tree>;
struct TreeV { @builtin(position) pos: vec4f, @location(0) color: vec3f, @location(1) normal: vec3f, @location(2) haze: vec4f, @location(3) light: vec3f, @location(4) glow: vec3f }

fn hash1(x: f32) -> f32 { return fract(sin(x * 127.1) * 43758.547); }

/// A tuft of ten blades, or a stone of nine facets.
fn small_thing(t: Tree, vi: u32, stone: bool) -> TreeV {
    let up = ground_normal(t.ground);
    let sx = normalize(cross(up, vec3f(0.31, 0.77, 0.56)));
    let sy = cross(up, sx);
    let corner = vi % 3u;
    let face = vi / 3u;
    var o: TreeV;
    var at = vec3f(0.0);
    var tint = vec3f(2.0);
    o.glow = vec3f(0.0);
    if (stone) {
        // Two rings of three corners and a peak, all pushed about.
        var ids = vec3u(6u);
        let s = face % 3u;
        let n = (s + 1u) % 3u;
        if (face < 3u) { ids = vec3u(s, n, s + 3u); } else if (face < 6u) { ids = vec3u(n, n + 3u, s + 3u); } else if (face < 9u) { ids = vec3u(s + 3u, n + 3u, 6u); }
        var p: array<vec3f, 3>;
        for (var j = 0u; j < 3u; j++) {
            let k = ids[j];
            let r = hash1(t.turn + f32(k) * 1.7);
            let a = t.turn + (f32(k % 3u) + select(0.0, 0.45, k >= 3u) + r * 0.35) / 3.0 * 6.2832;
            let high = select(select(-0.15, 0.50 + 0.25 * r, k >= 3u), 0.85, k == 6u);
            let wide = select(select(0.85, 0.62, k >= 3u) * (0.8 + 0.4 * r), 0.15, k == 6u);
            p[j] = (sx * cos(a) + sy * sin(a)) * wide + up * high;
        }
        at = p[corner];
        let c = cross(p[1] - p[0], p[2] - p[0]);
        o.normal = normalize(c * sign(dot(c, p[0] + p[1] + p[2] - up * 0.9)) + up * 1e-4);
        tint *= mix(0.8, 1.15, hash1(t.turn + f32(face)));
    } else {
        let r = hash1(t.turn + f32(face) * 3.1);
        let a = t.turn + f32(face) * 2.4;
        let out = sx * cos(a) + sy * sin(a);
        let across = cross(up, out);
        let top = corner == 2u;
        // The blades lean outwards from a loose ring.
        at = out * (0.25 + 0.55 * r) + across * select((f32(corner) - 0.5) * 0.34, 0.0, top);
        if (top) { at += up * (0.65 + 0.5 * r) + out * 0.35; } else { at -= up * 0.08; }
        o.normal = normalize(up + out * select(0.0, 0.35, top));
        tint = select(vec3f(1.75), vec3f(2.5, 2.7, 2.2), top);
        let bloom = unpack4x8unorm(t.glow);
        // Every third blade of a flowering tuft ends in a petal.
        if (bloom.w > 0.5 && top && face % 3u == 0u) { tint = bloom.rgb * 2.0 / max(unpack4x8unorm(t.color).rgb, vec3f(0.02)); }
    }
    o.pos = view.view_proj * vec4f(t.foot + at * t.tall, 1.0);
    o.color = unpack4x8unorm(t.color).rgb * tint;
    o.haze = vec4f(unpack2x16float(t.haze.x), unpack2x16float(t.haze.y));
    o.light = vec3f(unpack2x16float(t.light.x), unpack2x16float(t.light.y).x);
    return o;
}

@vertex
fn tree_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> TreeV {
    let t = trees[ii];
    let up = normalize(t.foot - g.planet.xyz);
    let upper = vi >= 15u;
    let side = (vi % 15u) / 3u;
    let corner = vi % 3u;
    let top = corner == 2u;
    let sx = normalize(cross(up, vec3f(0.31, 0.77, 0.56)));
    let sy = cross(up, sx);
    let ang = (f32(side) + f32(corner) * select(1.0, 0.25, top)) / 5.0 * 6.2832 + t.turn;
    var out = sx * cos(ang) + sy * sin(ang);
    let tall = abs(t.tall);
    var height = select(select(0.06, 0.42, upper), select(0.66, 1.0, upper), top);
    var width = select(select(0.25, 0.17, upper), 0.0, top);
    var N = normalize(out + up * 0.45);
    let parasol = t.tall < 0.0;
    if (parasol) {
        // A stalk that widens into the underside, and a shallow bowl on top.
        height = select(select(0.86, 0.90, upper), select(0.0, 0.80, upper), top);
        width = select(select(0.20, 0.46, upper), 0.0, top);
        N = select(normalize(out - up * 0.5), normalize(up - out * 0.2), upper);
    }
    var at = t.foot;
    var size = tall;
    let kind = unpack2x16float(t.light.y).y;
    if (kind > 1.5) { return small_thing(t, vi, kind > 2.5); }
    if (kind > 0.5) {
        // A grove: three plain cones of different size side by side, from the same number of corners.
        let tree = min(vi / 9u, 2u);
        let a = (f32((vi % 9u) / 3u) + f32(corner)) / 3.0 * 6.2832 + t.turn * f32(tree + 1u);
        let b = t.turn + f32(tree) * 2.3;
        let round = sx * cos(a) + sy * sin(a);
        at += (sx * cos(b) + sy * sin(b)) * tall * (0.35 + 0.22 * f32(tree));
        size = tall * (1.0 - 0.2 * f32(tree)) * f32(vi < 27u);
        height = select(-0.1, 1.0, top);
        width = select(0.30, 0.0, top);
        out = round;
        N = normalize(round + up * 0.45);
    }
    var o: TreeV;
    o.pos = view.view_proj * vec4f(at + (up * height + out * width) * size, 1.0);
    o.normal = N;
    let tint = select(vec3f(select(1.1, 2.9, top)), select(mix(vec3f(1.5), vec3f(0.25, 1.5, 1.2), f32(top)), vec3f(select(2.1, 1.5, top)), upper), parasol);
    o.color = unpack4x8unorm(t.color).rgb * tint;
    o.glow = unpack4x8unorm(t.glow).rgb * select(0.25, 1.0, top);
    o.haze = vec4f(unpack2x16float(t.haze.x), unpack2x16float(t.haze.y));
    o.light = vec3f(unpack2x16float(t.light.x), unpack2x16float(t.light.y).x);
    return o;
}
@fragment
fn tree_fs(i: TreeV) -> @location(0) vec4f {
    let N = normalize(i.normal);
    let diff = max(dot(N, g.sun.xyz) * 0.75 + 0.25, 0.0);
    let c = i.color * (i.light * SUN_POWER * diff * 0.30 + skylight(dot(g.up.xyz, g.sun.xyz)) * 0.8) + i.glow;
    return vec4f(finish_color(c * i.haze.a + i.haze.rgb), 1.0);
}

// Long soft shadows on the ground, one flat strip per tree. They tie the trees to the land.
struct ShadeV { @builtin(position) pos: vec4f, @location(0) uv: vec2f, @location(1) haze: vec4f, @location(2) @interpolate(flat) dark: f32 }
fn ground_normal(e: u32) -> vec3f {
    let p = unpack2x16snorm(e);
    let z = 1.0 - abs(p.x) - abs(p.y);
    let t = max(-z, 0.0);
    return normalize(vec3f(p.x - select(-t, t, p.x >= 0.0), p.y - select(-t, t, p.y >= 0.0), z));
}
@vertex
fn shade_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> ShadeV {
    let t = trees[ii];
    let N = ground_normal(t.ground);
    let up = normalize(t.foot - g.planet.xyz);
    let mu = dot(up, g.sun.xyz);
    let tall = abs(t.tall);
    let away = normalize(up * mu - g.sun.xyz + vec3f(1e-5));
    let along = normalize(away - N * dot(away, N));
    let side = cross(N, along);
    let len = tall * min(0.9 / max(mu / sqrt(max(1.0 - mu * mu, 0.01)), 0.1), 2.6);
    let kind = unpack2x16float(t.light.y).y;
    var wide = tall * select(select(0.24, 0.44, t.tall < 0.0), 0.75, kind > 0.5);
    // Grass is too small for a shadow of its own.
    if (kind > 1.5 && kind < 2.5) { wide = 0.0; }
    let c = vec2f(f32((vi >= 1u && vi <= 2u) || vi == 4u), f32(vi == 2u || vi >= 4u));
    let p = t.foot + along * mix(-wide * 0.6, len, c.x) + side * wide * (c.y * 2.0 - 1.0);
    let dist = length(t.foot);
    var o: ShadeV;
    // Pulled a little towards the eye, so it lies on the ground without flicker.
    o.pos = view.view_proj * vec4f(p * (1.0 - 0.006) + N * 0.25, 1.0);
    o.uv = vec2f(c.x, c.y * 2.0 - 1.0);
    o.haze = vec4f(unpack2x16float(t.haze.x), unpack2x16float(t.haze.y));
    o.dark = 0.62 * smoothstep(0.0, 0.12, mu);
    return o;
}
@fragment
fn shade_fs(i: ShadeV) -> @location(0) vec4f {
    // A cone's outline that softens with distance from the trunk.
    let w = abs(i.uv.y) / max(1.0 - i.uv.x * 0.75, 0.05);
    let k = i.dark * (1.0 - smoothstep(0.55 - 0.3 * i.uv.x, 1.0, w)) * (1.0 - smoothstep(0.6, 1.0, i.uv.x)) * smoothstep(0.0, 0.08, i.uv.x);
    return vec4f(finish_color(i.haze.rgb) * k, k);
}
