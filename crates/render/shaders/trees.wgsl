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

/// A corner of a detailed tree: where it is there, where the same corner sits on the simple tree, and its colour.
struct Knot { fine: vec3f, plain: vec3f, plain_n: vec3f, tint: vec3f, lit: f32 }

fn around(a: f32) -> vec3f { return vec3f(cos(a), sin(a), 0.0); }
/// The same angle on the five-sided outline of the simple tree. `s` counts from 0 to 1.
fn five(s: f32, turn: f32) -> vec3f {
    let i = floor(s * 5.0);
    return mix(around(i / 5.0 * 6.2832 + turn), around((i + 1.0) / 5.0 * 6.2832 + turn), s * 5.0 - i);
}

// Conifer: four drooping skirts of branches, each over the next, on a short trunk.
fn conifer_knot(tier: u32, s: f32, odd: bool, ring: u32, turn: f32) -> Knot {
    var k: Knot;
    let f = f32(tier);
    let low = 0.14 + 0.175 * f;
    let top = 0.50 + 0.1667 * f;
    let wide = (0.285 - 0.055 * f) * (0.92 + 0.16 * hash1(turn + f));
    let v = f32(ring) * 0.5;
    var r = select(select(0.40, 0.0, ring == 2u), select(1.0, 0.72, odd), ring == 0u);
    var h = mix(low, top, select(v, 0.46, ring == 1u));
    if (ring == 0u) { h += select(-0.025, 0.030, odd) + 0.02 * (hash1(turn + s * 7.0 + f) - 0.5); }
    k.fine = around(s * 6.2832 + turn + f * 0.9) * wide * r + vec3f(0.0, 0.0, h);
    // The simple tree has two cones. The other two skirts hide just inside them.
    let upper = tier >= 2u;
    let inside = select(1.0, 0.88, (tier & 1u) == 1u);
    let out = five(s, turn);
    k.plain = out * select(0.25, 0.17, upper) * (1.0 - v) * inside + vec3f(0.0, 0.0, mix(select(0.06, 0.42, upper), select(0.66, 1.0, upper), v));
    k.plain_n = normalize(out + vec3f(0.0, 0.0, 0.45));
    k.lit = v;
    // Light tips, dark under the skirt above.
    let deep = select(0.60, 2.6, tier == 3u);
    k.tint = vec3f(select(select(1.30, deep, ring == 2u), select(3.1, 2.1, odd), ring == 0u));
    return k;
}

// Parasol: a round cap with ribs, over a fan that spreads from a slim stalk.
fn parasol_knot(under: bool, s: f32, odd: bool, ring: u32, turn: f32) -> Knot {
    var k: Knot;
    let dir = around(s * 6.2832 + turn);
    let out = five(s, turn);
    let teal = vec3f(0.25, 1.5, 1.2);
    if (under) {
        let r = array<f32, 4>(0.060, 0.038, 0.115, 0.455)[ring];
        let h = array<f32, 4>(-0.03, 0.46, 0.72, 0.845)[ring];
        let rib = select(1.0, 0.72, odd && ring == 2u);
        k.fine = dir * r * rib + vec3f(0.0, 0.0, h + select(0.0, 0.022, odd && ring == 3u));
        let v = f32(ring) / 3.0;
        k.plain = out * 0.20 * v + vec3f(0.0, 0.0, 0.86 * v);
        k.plain_n = normalize(out - vec3f(0.0, 0.0, 0.5));
        k.tint = mix(teal * select(1.0, 1.25, ring == 2u), vec3f(1.5), select(0.0, select(0.10, 1.0, odd), ring == 3u));
        k.lit = 1.0 - v;
    } else {
        let wave = 0.012 * (hash1(turn + floor(s * 10.0)) - 0.5);
        k.fine = dir * array<f32, 3>(0.50, 0.29, 0.0)[ring] + vec3f(0.0, 0.0, array<f32, 3>(0.865, 0.925, 0.945)[ring] + select(0.0, wave - select(0.0, 0.008, odd), ring == 0u));
        let v = f32(ring) * 0.5;
        k.plain = out * 0.46 * (1.0 - v) + vec3f(0.0, 0.0, 0.90 - 0.10 * v);
        k.plain_n = normalize(vec3f(0.0, 0.0, 1.0) - out * 0.2);
        k.tint = vec3f(array<f32, 3>(2.35, 1.95, 1.45)[ring]) * select(1.0, 0.84, odd && ring < 2u);
        k.lit = v;
    }
    return k;
}

fn fine_tree(t: Tree, index: u32, parasol: bool) -> TreeV {
    let up = normalize(t.foot - g.planet.xyz);
    let sx = normalize(cross(up, vec3f(0.31, 0.77, 0.56)));
    let sy = cross(up, sx);
    let T = index / 3u;
    let corner = index % 3u;
    // Three corners of a strip between two rings, or of a fan to the middle.
    let first = (T & 1u) == 0u;
    let strip_s = array<u32, 3>(select(1u, 0u, first), 1u, 0u);
    let strip_r = array<u32, 3>(0u, select(1u, 0u, first), 1u);
    var p: array<Knot, 3>;
    var wood = false;
    for (var j = 0u; j < 3u; j++) {
        if (!parasol && T < 120u) {
            let q = T % 30u;
            let fan = q >= 20u;
            let seg = select(q / 2u, q - 20u, fan) + select(strip_s[j], j & 1u, fan);
            let ring = select(strip_r[j], select(1u, 2u, j == 2u), fan);
            p[j] = conifer_knot(T / 30u, (f32(seg) + select(0.0, 0.5, fan && j == 2u)) / 10.0, (seg & 1u) == 1u, ring, t.turn);
        } else if (parasol && T < 60u) {
            let fan = T >= 40u;
            let seg = select(T / 2u, T - 40u, fan) + select(strip_s[j], j & 1u, fan);
            let ring = select(strip_r[j], select(1u, 2u, j == 2u), fan);
            p[j] = parasol_knot(false, (f32(seg) + select(0.0, 0.5, fan && j == 2u)) / 20.0, (seg & 1u) == 1u, ring, t.turn);
        } else if (parasol && T < 120u) {
            let q = (T - 60u) / 2u;
            let seg = q % 10u + strip_s[j];
            p[j] = parasol_knot(true, f32(seg) / 10.0, (seg & 1u) == 1u, q / 10u + strip_r[j], t.turn);
        } else if (parasol) {
            // Two small shelves on the stalk.
            let q = (T - 120u) % 20u;
            let shelf = f32((T - 120u) / 20u);
            let size = 0.13 + 0.07 * hash1(t.turn + shelf * 3.0);
            let at = around(t.turn * 3.0 + shelf * 2.6) * size * 0.72;
            let seg = q % 10u + (j & 1u);
            let h = 0.36 + 0.17 * shelf;
            var k: Knot;
            k.fine = at + around(f32(seg) / 10.0 * 6.2832) * size + vec3f(0.0, 0.0, h);
            k.tint = vec3f(select(2.3, 1.95, (seg & 1u) == 1u));
            if (j == 2u) {
                k.fine = select(at * 0.05 + vec3f(0.0, 0.0, h - 0.11), at + vec3f(0.0, 0.0, h + 0.022), q < 10u);
                k.tint = select(vec3f(0.25, 1.5, 1.2), vec3f(1.5), q < 10u);
            } else if (q >= 10u) { k.tint *= vec3f(0.45, 0.8, 0.7); }
            k.plain = vec3f(0.0, 0.0, 0.5);
            k.plain_n = vec3f(0.0, 0.0, 1.0);
            p[j] = k;
        } else {
            wood = true;
            let seg = ((T - 120u) / 2u + strip_s[j]) % 5u;
            var k: Knot;
            k.fine = around(f32(seg) / 5.0 * 6.2832 + t.turn) * select(0.045, 0.030, strip_r[j] == 1u) + vec3f(0.0, 0.0, select(-0.05, 0.26, strip_r[j] == 1u));
            k.plain = vec3f(0.0, 0.0, 0.3);
            k.plain_n = vec3f(0.0, 0.0, 1.0);
            k.tint = vec3f(1.0);
            p[j] = k;
        }
    }
    let w = 1.0 - smoothstep(fine_from(parasol) * 0.45, fine_from(parasol), length(t.foot));
    let me = p[corner];
    let at = mix(me.plain, me.fine, w);
    let c = cross(p[1].fine - p[0].fine, p[2].fine - p[0].fine);
    // Facets face away from the stem; caps face up and their undersides down.
    let middle = (p[0].fine + p[1].fine + p[2].fine) / 3.0;
    var away = vec3f(middle.xy, 0.05);
    if (parasol) {
        away = select(vec3f(middle.xy, -0.2), vec3f(0.0, 0.0, 1.0), T < 60u);
        if (T >= 120u) { away = vec3f(0.0, 0.0, select(-1.0, 1.0, (T - 120u) % 20u < 10u)); }
    }
    let facet = normalize(c * select(-1.0, 1.0, dot(c, away) >= 0.0) + away * 1e-6);
    let N = normalize(mix(me.plain_n, facet, w));
    let tall = abs(t.tall);
    var o: TreeV;
    o.pos = view.view_proj * vec4f(t.foot + (sx * at.x + sy * at.y + up * at.z) * tall, 1.0);
    o.normal = sx * N.x + sy * N.y + up * N.z;
    var plain_tint = vec3f(mix(1.1, 2.9, me.lit));
    if (parasol) { plain_tint = select(mix(vec3f(1.5), vec3f(0.25, 1.5, 1.2), me.lit), vec3f(mix(2.1, 1.5, me.lit)), T < 60u); }
    o.color = unpack4x8unorm(t.color).rgb * mix(plain_tint, me.tint, w);
    if (wood) { o.color = vec3f(0.17, 0.095, 0.075); }
    o.glow = unpack4x8unorm(t.glow).rgb * mix(0.25, 1.0, me.lit) * f32(!wood);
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
    if (kind > 9.5) { return fine_tree(t, vi + 30u * u32(kind - 9.5), parasol); }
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
    // The first part of a detailed tree casts the shadow for all.
    if (kind > 9.5) { wide = tall * select(0.24, 0.44, t.tall < 0.0) * f32(kind < 10.5); }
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
