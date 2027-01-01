// Patches as the frame draws them, and the pool their vertices live in.
struct Patch {
    center: vec3f, slot: u32,
    c0: vec3f, half: f32,
    u: vec3f, au: f32,
    v: vec3f, av: f32,
    morph_end: f32, fade: f32, edge: f32, level: f32,
    tile_big: vec4f,   // offset, scale
    tile_small: vec4f,
}
struct Vertex { height: f32, normal: u32, normal_coarse: u32, material: u32, river: u32 }
@group(2) @binding(0) var<storage, read> patches: array<Patch>;
@group(2) @binding(1) var<storage, read> pool: array<Vertex>;
fn oct_decode(e: u32) -> vec3f {
    let p = unpack2x16snorm(e);
    let z = 1.0 - abs(p.x) - abs(p.y);
    let t = max(-z, 0.0);
    return normalize(vec3f(p.x - select(-t, t, p.x >= 0.0), p.y - select(-t, t, p.y >= 0.0), z));
}
