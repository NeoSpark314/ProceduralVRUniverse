// Mirrors crates/world/src/cube.rs. WGSL's sin/cos are only good to about 2^-11.
fn psin(x: f32) -> f32 {
    let y = x * x;
    return x * (1.0 + y * (-1.0 / 6.0 + y * (1.0 / 120.0 + y * (-1.0 / 5040.0 + y * (1.0 / 362880.0)))));
}
fn pcos(x: f32) -> f32 {
    let y = x * x;
    return 1.0 + y * (-0.5 + y * (1.0 / 24.0 + y * (-1.0 / 720.0 + y * (1.0 / 40320.0))));
}
// Direction at (s,t) minus direction at the patch centre, without cancellation.
fn dir_offset(c0: vec3f, half: f32, u: vec3f, au: f32, v: vec3f, av: f32, st: vec2f) -> vec3f {
    let b = (st * 2.0 - 1.0) * half;
    let du = psin(b.x) / (pcos(au) * pcos(au + b.x));
    let dv = psin(b.y) / (pcos(av) * pcos(av + b.y));
    let d = u * du + v * dv;
    let l0 = length(c0);
    let l = length(c0 + d);
    let dl = (2.0 * dot(c0, d) + dot(d, d)) / (l + l0);
    return (d - c0 * (dl / l0)) / l;
}
fn face_dir(face: u32, st: vec2f) -> vec3f {
    // Standard cube map texel directions.
    let p = st * 2.0 - 1.0;
    switch face {
        case 0u: { return normalize(vec3f(1.0, -p.y, -p.x)); }
        case 1u: { return normalize(vec3f(-1.0, -p.y, p.x)); }
        case 2u: { return normalize(vec3f(p.x, 1.0, p.y)); }
        case 3u: { return normalize(vec3f(p.x, -1.0, -p.y)); }
        case 4u: { return normalize(vec3f(p.x, -p.y, 1.0)); }
        default: { return normalize(vec3f(-p.x, -p.y, -1.0)); }
    }
}
