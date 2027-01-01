// Draws the trees that `trees_grow.wgsl` listed: small conifers of two cones.
@group(2) @binding(0) var<storage, read> trees: array<Tree>;
struct TreeV { @builtin(position) pos: vec4f, @location(0) color: vec3f, @location(1) normal: vec3f, @location(2) haze: vec4f, @location(3) light: vec3f, @location(4) glow: vec3f }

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
    let out = sx * cos(ang) + sy * sin(ang);
    let height = select(select(0.06, 0.42, upper), select(0.66, 1.0, upper), top);
    let width = select(select(0.25, 0.17, upper), 0.0, top);
    var o: TreeV;
    o.pos = view.view_proj * vec4f(t.foot + (up * height + out * width) * t.tall, 1.0);
    o.normal = normalize(out + up * 0.45);
    o.color = unpack4x8unorm(t.color).rgb * select(1.1, 2.9, top);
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
