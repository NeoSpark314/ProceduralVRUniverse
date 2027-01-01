// Woodland without any stored trees: each instance looks up its place in the patch pool,
// decides from climate and slope whether it grows, and builds a small conifer.
const PER_PATCH = 256u;
struct TreeV { @builtin(position) pos: vec4f, @location(0) color: vec3f, @location(1) normal: vec3f, @location(2) haze: vec4f, @location(3) light: vec3f, @location(4) glow: vec3f }

fn rand2(seed: u32) -> vec2f {
    var h = seed * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    h = (h >> 22u) ^ h;
    return vec2f(f32(h & 0xffffu), f32(h >> 16u)) / 65536.0;
}

@vertex
fn tree_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> TreeV {
    let p = patches[ii / PER_PATCH];
    let k = ii % PER_PATCH;
    let seed = bitcast<u32>(p.tile_big.w) + k * 7919u;
    let r1 = rand2(seed); let r2 = rand2(seed ^ 0x5bd1e995u);
    let q = (vec2f(f32(k % 16u), f32(k / 16u)) + r1) * 2.0;
    let c = vec2u(min(q, vec2f(31.0)));
    let f = q - vec2f(c);
    let i = p.slot * 1089u + c.y * 33u + c.x;
    let a = pool[i];
    let h = mix(mix(a.height, pool[i + 1u].height, f.x), mix(pool[i + 33u].height, pool[i + 34u].height, f.x), f.y);
    let m = unpack4x8unorm(a.material);
    let dir0 = normalize(p.c0);
    let off = dir_offset(p.c0, p.half, p.u, p.au, p.v, p.av, q / 32.0);
    let up = normalize(dir0 + off);
    let foot = p.center + off * g.planet.w + (dir0 + off) * h;
    let dist = length(foot);
    let slope = dot(oct_decode(a.normal), up);
    let grove = textureSampleLevel(t_tile, rep, p.tile_big.xy + q / 32.0 * p.tile_big.z, 2.0).y;
    let chance = woodland(m.x, m.y, slope, h, grove);
    var o: TreeV;
    if (r2.x > chance * 0.9 || dist > p.morph_end) { o.pos = vec4f(0.0, 0.0, 0.0, 1.0); return o; }

    // Trees rise out of the ground near the edge of their range instead of popping in.
    let grow = smoothstep(p.morph_end, p.morph_end * 0.72, dist);
    let tall = mix(13.0, 34.0, r2.y * r2.y) * grow * g.style_b.y;
    let tier = vi / 15u;
    let side = (vi % 15u) / 3u;
    let corner = vi % 3u;
    let sx = normalize(cross(up, vec3f(0.31, 0.77, 0.56)));
    let sy = cross(up, sx);
    let turn = r1.x * 6.28;
    let ang = (f32(side) + f32(corner == 1u) - 0.5 * f32(corner == 2u) + f32(corner == 2u)) / 5.0 * 6.2832 + turn;
    let out = sx * cos(ang) + sy * sin(ang);
    let base = select(0.06, 0.42, tier == 1u);
    let tip = select(0.66, 1.0, tier == 1u);
    let wide = select(0.25, 0.17, tier == 1u);
    let top = corner == 2u;
    let rel = foot + up * tall * select(base, tip, top) + out * select(tall * wide, 0.0, top);

    o.pos = view.view_proj * vec4f(rel, 1.0);
    o.normal = normalize(out + up * 0.45);
    // A few golden trees among the dark ones, more where it is dry.
    let warm = step(0.93 - 0.3 * (1.0 - smoothstep(0.35, 0.55, m.y)), r1.y);
    let leaf = mix(leaf_color(g.pal), g.pal[1].rgb * vec3f(0.95, 0.75, 0.6), warm);
    o.color = leaf * (0.75 + 0.6 * fract(r1.y * 7.0)) * select(0.55, 1.45, top);
    // After sunset some trees glow; the golden ones turn pink.
    let mu = dot(up, g.sun.xyz);
    let lit = step(0.62, fract(r1.y * 13.0));
    o.glow = night_glow(mu) * mix(vec3f(1.0), vec3f(9.0, 0.22, 0.55), warm) * lit * select(0.25, 1.0, top) * 0.9;
    o.haze = air(rel / dist, dist);
    o.light = sun_light(h, dot(up, g.sun.xyz)) * cloud_shadow(up, h);
    return o;
}
@fragment
fn tree_fs(i: TreeV) -> @location(0) vec4f {
    let N = normalize(i.normal);
    let diff = max(dot(N, g.sun.xyz) * 0.75 + 0.25, 0.0);
    let c = i.color * (i.light * SUN_POWER * diff * 0.30 + skylight(dot(g.up.xyz, g.sun.xyz)) * 0.8) + i.glow;
    return vec4f(finish_color(c * i.haze.a + i.haze.rgb), 1.0);
}
