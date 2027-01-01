// Everything that is not terrain: sky, sun, stars, other planets, rings and clouds.
struct SkyV { @builtin(position) pos: vec4f, @location(0) dir: vec3f }

// Sky sphere: a big cube around the head, drawn at infinite depth.
fn cube_corner(i: u32) -> vec3f {
    var q = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
    let p = q[i % 6u];
    switch i / 6u {
        case 0u: { return vec3f(1.0, p); }
        case 1u: { return vec3f(-1.0, p.y, p.x); }
        case 2u: { return vec3f(p.y, 1.0, p.x); }
        case 3u: { return vec3f(p.x, -1.0, p.y); }
        case 4u: { return vec3f(p, 1.0); }
        default: { return vec3f(p.y, p.x, -1.0); }
    }
}
@vertex
fn sky_vs(@builtin(vertex_index) i: u32) -> SkyV {
    let d = cube_corner(i);
    var o: SkyV;
    let p = view.view_proj * vec4f(d, 0.0);
    o.pos = vec4f(p.xy, 0.0, p.w);
    o.dir = d;
    return o;
}
@fragment
fn sky_fs(i: SkyV) -> @location(0) vec4f {
    let dir = normalize(i.dir);
    let s = sky(dir);
    var c = pow(textureSampleLevel(t_space, lin, dir, 0.0).rgb, vec3f(1.5)) * 1.1 * s.a / (1.0 + dot(s.rgb, vec3f(9.0)));
    let m = dot(dir, g.sun.xyz);
    let disc = smoothstep(g.sun.w - 6e-6, g.sun.w + 6e-6, m);
    let a = acos(clamp(m, -1.0, 1.0));
    let glow = 0.10 / (1.0 + a * a * 2600.0) + 0.012 / (1.0 + a * a * 60.0);
    let col = mix(vec3f(1.0, 0.92, 0.78), sun_light(max(g.up.w, 0.0), dot(g.up.xyz, g.sun.xyz)), g.horizon.w);
    c += col * SUN_POWER * (disc * 3.0 + glow) * s.a;
    return vec4f(finish_color(c + s.rgb), 1.0);
}

struct StarV { @builtin(position) pos: vec4f, @location(0) uv: vec2f, @location(1) col: vec3f }
fn rnd(n: u32) -> f32 {
    var h = n * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    return f32((h >> 22u) ^ h) / 4294967295.0;
}
@vertex
fn star_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> StarV {
    var q = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
    let y0 = rnd(ii * 4u) * 2.0 - 1.0;
    // Half the stars gather along the galactic band.
    let y = select(y0, y0 * abs(y0) * 0.35, (ii & 1u) == 1u);
    let a = rnd(ii * 4u + 1u) * 2.0 * PI;
    let r = sqrt(1.0 - y * y);
    let tilt = vec3f(r * cos(a), y * 0.8 + r * sin(a) * 0.6, r * sin(a) * 0.8 - y * 0.6);
    let b = pow(rnd(ii * 4u + 2u), 9.0);
    let size = 0.0011 + 0.0020 * b;
    let sx = normalize(cross(tilt, vec3f(0.0123, 0.9, 0.43)));
    let sy = cross(tilt, sx);
    let d = tilt + (sx * q[vi].x + sy * q[vi].y) * size;
    let s = sky(tilt);
    let t = rnd(ii * 4u + 3u);
    var o: StarV;
    let p = view.view_proj * vec4f(d, 0.0);
    o.pos = vec4f(p.xy, 0.0, p.w);
    o.uv = q[vi];
    let hidden = f32(g.horizon.w > 0.5 && zenith(tilt) > g.horizon.x);
    o.col = mix(vec3f(1.0, 0.72, 0.5), vec3f(0.62, 0.78, 1.0), t) * (1.0 + 12.0 * b) * s.a / (1.0 + dot(s.rgb, vec3f(14.0))) * (1.0 - hidden);
    return o;
}
@fragment
fn star_fs(i: StarV) -> @location(0) vec4f {
    let d = dot(i.uv, i.uv);
    return vec4f(finish_color(i.col * exp(-d * 4.0) * (1.0 - smoothstep(0.7, 1.0, d))), 0.0);
}

fn grid_dir(vi: u32, n: u32) -> vec3f {
    // Sphere as six n x n grids, no vertex buffer.
    var q = array<vec2u, 6>(vec2u(0u, 0u), vec2u(1u, 0u), vec2u(1u, 1u), vec2u(0u, 0u), vec2u(1u, 1u), vec2u(0u, 1u));
    let cell = vi / 6u;
    let f = cell / (n * n);
    let c = cell % (n * n);
    let p = (vec2f(vec2u(c % n, c / n) + q[vi % 6u]) / f32(n)) * 2.0 - 1.0;
    let t = vec2f(psin(p.x * PI / 4.0) / pcos(p.x * PI / 4.0), psin(p.y * PI / 4.0) / pcos(p.y * PI / 4.0));
    switch f {
        case 0u: { return normalize(vec3f(1.0, t)); }
        case 1u: { return normalize(vec3f(-1.0, t.y, t.x)); }
        case 2u: { return normalize(vec3f(t.y, 1.0, t.x)); }
        case 3u: { return normalize(vec3f(t.x, -1.0, t.y)); }
        case 4u: { return normalize(vec3f(t, 1.0)); }
        default: { return normalize(vec3f(t.y, t.x, -1.0)); }
    }
}

struct BodyV { @builtin(position) pos: vec4f, @location(0) n: vec3f, @location(1) rel: vec3f, @location(2) @interpolate(flat) id: u32, @location(3) @interpolate(flat) dim: f32 }
@vertex
fn body_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> BodyV {
    let b = bodies[ii];
    let n = grid_dir(vi, b.grid);
    let d = length(b.center);
    // Far planets never shrink below a visible point.
    let r = max(b.radius, d * g.opts.w);
    var o: BodyV;
    o.rel = b.center + n * r;
    o.pos = view.view_proj * vec4f(o.rel, 1.0);
    o.n = n;
    o.id = ii;
    o.dim = mix(0.5, 1.0, b.radius / r);
    return o;
}
@fragment
fn body_fs(i: BodyV) -> @location(0) vec4f {
    let b = bodies[i.id];
    let N = normalize(i.n);
    let dir = normalize(i.rel);
    let sun = sun_at(b.center);
    let tex = textureSample(t_bodies, lin, N, b.albedo_index);
    let mu = dot(N, sun);
    var lit = smoothstep(-0.06, 0.12, mu) * max(mu, 0.0) + 0.02 * smoothstep(-0.3, 0.1, mu);
    // Shadow of the rings on the planet.
    if (b.ring_out > 0.0) {
        let t = -dot(N * b.radius, b.axis) / select(dot(sun, b.axis), 1e-4, abs(dot(sun, b.axis)) < 1e-4);
        if (t > 0.0) {
            let x = (length(N * b.radius + sun * t) - b.ring_in) / (b.ring_out - b.ring_in);
            if (x > 0.0 && x < 1.0) { lit *= 1.0 - 0.75 * ring_band(x, 3.0).y; }
        }
    }
    let rim = pow(1.0 - max(dot(N, -dir), 0.0), 3.0) * smoothstep(-0.2, 0.3, mu);
    let c = (pow(tex.rgb, vec3f(1.35)) * vec3f(1.05, 0.95, 0.9) * lit + b.rim * rim * 0.5) * SUN_POWER * 0.30 * i.dim;
    let s = sky(dir);
    return vec4f(finish_color(c * s.a + s.rgb), 1.0);
}

struct RingV { @builtin(position) pos: vec4f, @location(0) p: vec3f, @location(1) @interpolate(flat) id: u32 }
@vertex
fn ring_vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> RingV {
    let b = bodies[ii];
    var q = array<vec2u, 6>(vec2u(0u, 0u), vec2u(1u, 0u), vec2u(1u, 1u), vec2u(0u, 0u), vec2u(1u, 1u), vec2u(0u, 1u));
    let c = q[vi % 6u];
    let a = f32(vi / 6u + c.x) / 128.0 * 2.0 * PI;
    // Push the outer edge out so the straight segments still contain the true circle.
    let r = select(b.ring_in * 0.99, b.ring_out * 1.01, c.y == 1u);
    let sx = normalize(cross(b.axis, vec3f(0.3, 0.1, 0.9)));
    let p = (sx * cos(a) + cross(b.axis, sx) * sin(a)) * r;
    var o: RingV;
    o.p = p;
    o.id = ii;
    o.pos = view.view_proj * vec4f(b.center + p, 1.0);
    return o;
}
@fragment
fn ring_fs(i: RingV) -> @location(0) vec4f {
    let b = bodies[i.id];
    let x = (length(i.p) - b.ring_in) / (b.ring_out - b.ring_in);
    let band = ring_band(x, log2(max(fwidth(x), 1e-5) * 256.0));
    if (x < 0.0 || x > 1.0) { discard; }
    let sun = sun_at(b.center);
    // Shadow of the planet on its rings.
    let along = dot(i.p, sun);
    let miss = length(i.p - sun * along);
    let shade = select(1.0, smoothstep(b.radius * 0.97, b.radius * 1.03, miss), along < 0.0);
    let dir = normalize(b.center + i.p);
    let forward = 0.75 + 0.9 * pow(max(dot(dir, sun), 0.0), 6.0);
    let c = vec3f(0.80, 0.68, 0.54) * band.x * (0.03 + shade * forward) * SUN_POWER * 0.24;
    let s = sky(dir);
    let alpha = band.y * 0.88;
    return vec4f(finish_color(c * s.a + s.rgb) * alpha, alpha);
}

struct CloudV { @builtin(position) pos: vec4f, @location(0) n: vec3f, @location(1) rel: vec3f }
@vertex
fn cloud_vs(@builtin(vertex_index) vi: u32) -> CloudV {
    let n = grid_dir(vi, 48u);
    var o: CloudV;
    o.n = n;
    o.rel = g.planet.xyz + n * (g.planet.w + g.mie.w);
    o.pos = view.view_proj * vec4f(o.rel, 1.0);
    return o;
}
fn tri_tile(p: vec3f, n: vec3f) -> vec4f {
    let w = abs(n) / (abs(n.x) + abs(n.y) + abs(n.z));
    return textureSample(t_tile, rep, p.yz) * w.x + textureSample(t_tile, rep, p.zx) * w.y + textureSample(t_tile, rep, p.xy) * w.z;
}
@fragment
fn cloud_fs(i: CloudV) -> @location(0) vec4f {
    let n = normalize(i.n);
    let dist = length(i.rel);
    let dir = i.rel / dist;
    let fine = tri_tile(n * (g.planet.w / 17000.0), n);
    let wisps = tri_tile(n * (g.planet.w / 3100.0), n);
    let detail = (fine.x - 0.5) * 0.30 + (wisps.y - 0.5) * 0.12 * smoothstep(60000.0, 8000.0, dist);
    let cover = cloud_cover(n) + detail;
    let dens = cloud_density(cover);
    if (dens < 0.004) { discard; }
    let sun = g.sun.xyz;
    let mu = dot(n, sun);
    // Thickness towards the sun gives the billows a lit and a shaded side.
    let flat_sun = normalize(sun - n * mu + n * 1e-3);
    let toward = cloud_density(cloud_cover(normalize(n + flat_sun * 0.012)) + detail * 0.6);
    let thick = clamp(dens * 0.45 + toward * 0.55, 0.0, 1.0);
    let light = sun_light(g.mie.w, mu) * SUN_POWER;
    let above = dot(n, -dir) > 0.0;
    let silver = pow(max(dot(dir, sun), 0.0), 12.0) * (1.0 - dens) * 1.3;
    let body = select(mix(0.30, 0.10, thick), mix(0.34, 0.19, thick), above);
    let day = smoothstep(-0.18, 0.25, mu);
    var c = light * (body * smoothstep(-0.05, 0.25, mu) + silver * 0.25) + g.ambient.rgb * day * 0.9 + vec3f(0.003, 0.004, 0.007);
    let haze = air(dir, dist);
    c = c * haze.a + haze.rgb;
    // Fade close to the head, so crossing the layer feels like passing through mist.
    let alpha = dens * mix(0.93, 0.80, wisps.x) * smoothstep(150.0, 2600.0, dist);
    return vec4f(finish_color(c) * alpha, alpha);
}
