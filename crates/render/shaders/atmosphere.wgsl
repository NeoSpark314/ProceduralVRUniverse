// Lookup tables for the atmosphere, after Hillaire 2020. Shared by both eyes.
@group(1) @binding(0) var out_trans: texture_storage_2d<rgba16float, write>;
@group(1) @binding(1) var out_sky: texture_storage_2d<rgba16float, write>;
@group(1) @binding(2) var out_air: texture_storage_3d<rgba16float, write>;

fn densities(h: f32) -> vec2f {
    return vec2f(exp(-max(h, 0.0) / g.rayleigh.w), exp(-max(h, 0.0) / g.mie.y)) * smoothstep(g.mie.z, g.mie.z * 0.8, h);
}
fn height_on_ray(alt: f32, mu: f32, t: f32) -> f32 {
    let r = g.planet.w + alt;
    let c = alt * (r + g.planet.w) + t * t + 2.0 * r * mu * t;
    return c / (sqrt(max(r * r + t * t + 2.0 * r * mu * t, 1.0)) + g.planet.w);
}

@compute @workgroup_size(8, 8)
fn transmittance(@builtin(global_invocation_id) id: vec3u) {
    let n = vec2f(textureDimensions(out_trans));
    if (any(vec2f(id.xy) >= n)) { return; }
    let uv = (vec2f(id.xy) + 0.5) / n;
    let mu = uv.x * uv.x * 1.35 - 0.35;
    let alt = uv.y * uv.y * g.mie.z;
    let R = g.planet.w; let r = R + alt;
    let b = r * mu;
    let far = -b + sqrt(max(b * b + (g.mie.z - alt) * (r + R + g.mie.z), 0.0));
    var depth = vec2f(0.0);
    let steps = 40.0;
    for (var i = 0.0; i < steps; i += 1.0) {
        let a = i / steps; let c = (i + 1.0) / steps;
        let t0 = a * a * far; let t1 = c * c * far;
        depth += densities(height_on_ray(alt, mu, (t0 + t1) * 0.5)) * (t1 - t0);
    }
    let horizon = -sqrt(max(1.0 - (R / r) * (R / r), 0.0));
    let lit = smoothstep(-0.03, 0.02, mu - horizon);
    let tau = g.rayleigh.xyz * depth.x + vec3f(g.mie.x * 1.1 * depth.y);
    textureStore(out_trans, id.xy, vec4f(exp(-tau) * lit, 1.0));
}

struct March { light: vec3f, through: vec3f }
// Thick air turns cream instead of pale blue where the style asks for it.
fn painted(m: March) -> vec3f {
    let thick = 1.0 - dot(m.through, vec3f(1.0 / 3.0));
    return m.light * mix(vec3f(1.0), vec3f(1.85, 1.30, 0.80), smoothstep(0.10, 0.70, thick) * g.sea.w);
}
fn step_air(m: March, alt: f32, mu: f32, dir2: vec3f, t0: f32, t1: f32) -> March {
    // dir2: view direction in (towards sun, up, side) axes. Planet centre below the head.
    let t = mix(t0, t1, 0.5);
    let dt = t1 - t0;
    let h = height_on_ray(alt, mu, t);
    let d = densities(h);
    let p = vec3f(0.0, g.planet.w + alt, 0.0) + dir2 * t;
    let sun_up = dot(g.sun.xyz, g.up.xyz);
    let sun2 = vec3f(sqrt(max(1.0 - sun_up * sun_up, 0.0)), sun_up, 0.0);
    let mu_s = dot(normalize(p), sun2);
    let c = dot(dir2, sun2);
    let ray = g.rayleigh.xyz * d.x;
    let mie = g.mie.x * d.y;
    let ext = ray + vec3f(mie * 1.1) + 1e-9;
    let gg = 0.76;
    let pr = 0.0597 * (1.0 + c * c);
    let pm = 0.1194 * (1.0 - gg * gg) * (1.0 + c * c) / ((2.0 + gg * gg) * pow(max(1.0 + gg * gg - 2.0 * gg * c, 1e-3), 1.5));
    // The air itself is lit by neutral light, so the warm tint of the sun does not grey the sky.
    let direct = sun_light(h, mu_s) / g.style_a.rgb;
    // Light that has bounced more than once: soft, and it reaches past the terminator.
    let bounced = sun_light(h, max(mu_s, 0.06)) / g.style_a.rgb * smoothstep(-0.22, 0.25, mu_s) * 0.095 * mix(vec3f(0.62, 0.86, 1.30), g.dusk.rgb * 1.8, duskness(mu_s));
    let src = SUN_POWER * ((ray * pr + mie * pm) * direct + (ray + mie) * bounced);
    let tr = exp(-ext * dt);
    return March(m.light + m.through * src * (1.0 - tr) / ext, m.through * tr);
}

@compute @workgroup_size(8, 8)
fn sky_view(@builtin(global_invocation_id) id: vec3u) {
    let n = vec2f(textureDimensions(out_sky));
    if (any(vec2f(id.xy) >= n)) { return; }
    let uv = vec2f(id.xy) / (n - 1.0);
    let th = g.horizon.x - uv.y * uv.y * (g.horizon.x - g.horizon.y);
    let mu = cos(th); let st = sin(th);
    let az = uv.x * PI;
    let dir2 = vec3f(st * cos(az), mu, st * sin(az));
    let b = (g.planet.w + g.up.w) * mu;
    let ca = (g.up.w - g.mie.z) * (2.0 * g.planet.w + g.up.w + g.mie.z);
    let da = sqrt(max(b * b - ca, 0.0));
    let near = select(0.0, max(-b - da, 0.0), g.up.w > g.mie.z);
    let far = max(-b + da, near + 1.0);
    var m = March(vec3f(0.0), vec3f(1.0));
    let steps = 32.0;
    for (var i = 0.0; i < steps; i += 1.0) {
        var a = i / steps; var c = (i + 1.0) / steps;
        // Denser steps near the head; even steps when looking in from space.
        if (g.up.w < g.mie.z) { a = a * a; c = c * c; }
        m = step_air(m, g.up.w, mu, dir2, mix(near, far, a), mix(near, far, c));
    }
    textureStore(out_sky, id.xy, vec4f(painted(m), dot(m.through, vec3f(1.0 / 3.0))));
}

@compute @workgroup_size(8, 8)
fn air_volume(@builtin(global_invocation_id) id: vec3u) {
    let n = textureDimensions(out_air);
    if (any(id.xy >= n.xy)) { return; }
    let half = f32(n.y / 2u);
    let row = f32(id.y);
    var th: f32;
    if (row < half) {
        let x = (half - 1.0 - row) / (half - 1.0);
        th = g.horizon.x - max(x * x, 1e-5) * (g.horizon.x - g.horizon.y);
    } else {
        let x = (row - half) / (half - 1.0);
        th = g.horizon.x + max(x * x, 1e-5) * (PI - g.horizon.x);
    }
    let mu = cos(th); let st = sin(th);
    let az = f32(id.x) / f32(n.x - 1u) * PI;
    let dir2 = vec3f(st * cos(az), mu, st * sin(az));
    let s = air_span(mu, row >= half);
    var m = March(vec3f(0.0), vec3f(1.0));
    textureStore(out_air, vec3u(id.xy, 0u), vec4f(0.0, 0.0, 0.0, 1.0));
    var prev = s.near;
    for (var k = 1u; k < n.z; k++) {
        let w = f32(k) / f32(n.z - 1u);
        let t = mix(s.near, s.far, w * w);
        m = step_air(m, g.up.w, mu, dir2, prev, t);
        prev = t;
        textureStore(out_air, vec3u(id.xy, k), vec4f(painted(m), dot(m.through, vec3f(1.0 / 3.0))));
    }
}
