// Mirrors crates/world/src/noise.rs.
struct OctaveBase { cell: vec3i, freq: f32, frac: vec3f, pad: f32 }

fn hash3(c: vec3i) -> u32 {
    let u = vec3u(c);
    var h = (u.x * 1597334677u) ^ (u.y * 3812015801u) ^ (u.z * 2798796415u);
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    return h ^ (h >> 15u);
}
fn grad3(c: vec3i) -> vec3f {
    let h = hash3(c);
    return vec3f(f32(h & 1023u), f32((h >> 10u) & 1023u), f32((h >> 20u) & 1023u)) / 511.5 - 1.0;
}
fn noised(c: vec3i, w: vec3f) -> vec4f {
    let u = w * w * w * (w * (w * 6.0 - 15.0) + 10.0);
    let du = 30.0 * w * w * (w * (w - 2.0) + 1.0);
    let ga = grad3(c);                    let gb = grad3(c + vec3i(1, 0, 0));
    let gc = grad3(c + vec3i(0, 1, 0));   let gd = grad3(c + vec3i(1, 1, 0));
    let ge = grad3(c + vec3i(0, 0, 1));   let gf = grad3(c + vec3i(1, 0, 1));
    let gg = grad3(c + vec3i(0, 1, 1));   let gh = grad3(c + vec3i(1, 1, 1));
    let va = dot(ga, w);                            let vb = dot(gb, w - vec3f(1.0, 0.0, 0.0));
    let vc = dot(gc, w - vec3f(0.0, 1.0, 0.0));     let vd = dot(gd, w - vec3f(1.0, 1.0, 0.0));
    let ve = dot(ge, w - vec3f(0.0, 0.0, 1.0));     let vf = dot(gf, w - vec3f(1.0, 0.0, 1.0));
    let vg = dot(gg, w - vec3f(0.0, 1.0, 1.0));     let vh = dot(gh, w - vec3f(1.0, 1.0, 1.0));
    let k0 = vb - va; let k1 = vc - va; let k2 = ve - va;
    let k3 = va - vb - vc + vd; let k4 = va - vc - ve + vg; let k5 = va - vb - ve + vf;
    let k6 = -va + vb + vc - vd + ve - vf - vg + vh;
    let v = va + u.x * k0 + u.y * k1 + u.z * k2 + u.x * u.y * k3 + u.y * u.z * k4 + u.z * u.x * k5 + u.x * u.y * u.z * k6;
    let gr = ga + u.x * (gb - ga) + u.y * (gc - ga) + u.z * (ge - ga)
        + u.x * u.y * (ga - gb - gc + gd) + u.y * u.z * (ga - gc - ge + gg) + u.z * u.x * (ga - gb - ge + gf)
        + u.x * u.y * u.z * (-ga + gb + gc - gd + ge - gf - gg + gh);
    let de = du * (vec3f(k0, k1, k2) + u.yzx * vec3f(k3, k4, k5) + u.zxy * vec3f(k5, k3, k4) + u.yzx * u.zxy * k6);
    return vec4f(v, gr + de);
}
