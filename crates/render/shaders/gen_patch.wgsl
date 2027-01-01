// Terrain patch generation: heights first, then normals, packing and height bounds.
struct GenPatch {
    c0: vec3f, half: f32,
    u: vec3f, au: f32,
    v: vec3f, av: f32,
    dir0: vec3f, slot: u32,
}
struct Vertex { height: f32, normal: u32, normal_coarse: u32, material: u32, river: u32 }
const SIDE = 33u;
const WIDE = 37u;
const VERTS = SIDE * SIDE;
@group(0) @binding(2) var<storage, read> patches: array<GenPatch>;
@group(0) @binding(3) var<storage, read_write> scratch: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> scratch_mat: array<vec4f>;
@group(0) @binding(5) var<storage, read_write> pool: array<Vertex>;
@group(0) @binding(6) var<storage, read_write> bounds: array<atomic<i32>>;

@compute @workgroup_size(8, 8, 1)
fn heights(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= WIDE || id.y >= WIDE) { return; }
    let p = patches[id.z];
    let st = (vec2f(id.xy) - 2.0) / 32.0;
    let off = dir_offset(p.c0, p.half, p.u, p.au, p.v, p.av, st);
    let s = shapes[0];
    let t = terrain(s, id.z * OCTAVES, off * s.radius, p.dir0 + off, 14u);
    let i = (id.z * WIDE + id.y) * WIDE + id.x;
    scratch[i] = vec4f(off * s.radius + (p.dir0 + off) * max(t.height, 0.0), t.height);
    scratch_mat[i] = vec4f(f32(pack4x8unorm(vec4f(t.temperature, t.moisture, t.mesa, 0.0)) & 0xffffffu), t.river, t.river_half, 0.0);
}

fn sgn(x: f32) -> f32 { return select(-1.0, 1.0, x >= 0.0); }
fn oct_encode(n: vec3f) -> u32 {
    let p = n / (abs(n.x) + abs(n.y) + abs(n.z));
    var e = p.xy;
    if (p.z < 0.0) { e = vec2f((1.0 - abs(p.y)) * sgn(p.x), (1.0 - abs(p.x)) * sgn(p.y)); }
    return pack2x16snorm(e);
}

@compute @workgroup_size(8, 8, 1)
fn finish(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= SIDE || id.y >= SIDE) { return; }
    let c = (id.z * WIDE + id.y + 2u) * WIDE + id.x + 2u;
    let h = scratch[c].w;
    let px = scratch[c + 2u]; let mx = scratch[c - 2u];
    let py = scratch[c + 2u * WIDE]; let my = scratch[c - 2u * WIDE];
    let fine = normalize(cross(scratch[c + 1u].xyz - scratch[c - 1u].xyz, scratch[c + WIDE].xyz - scratch[c - WIDE].xyz));
    let coarse = normalize(cross(px.xyz - mx.xyz, py.xyz - my.xyz));
    let mean = (px.w + mx.w + py.w + my.w) * 0.25;
    let run = max(length(px.xyz - mx.xyz), 1e-3);
    let ao = clamp(0.75 + (h - mean) / run * 1.6, 0.0, 1.0);
    let m = scratch_mat[c];
    pool[patches[id.z].slot * VERTS + id.y * SIDE + id.x] =
        Vertex(h, oct_encode(fine), oct_encode(coarse), u32(m.x) | (pack4x8unorm(vec4f(0.0, 0.0, 0.0, ao)) & 0xff000000u),
            pack2x16snorm(vec2f(m.y / 16000.0, m.z / 400.0)));
    let b = max(h, 0.0) * 8.0;
    atomicMin(&bounds[id.z * 2u], i32(floor(b)));
    atomicMax(&bounds[id.z * 2u + 1u], i32(ceil(b)));
}
