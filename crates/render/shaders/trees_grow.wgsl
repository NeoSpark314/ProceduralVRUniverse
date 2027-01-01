// Decides which trees exist and can be seen, once per frame for both eyes. Each candidate looks up
// its place in the patch pool and asks climate and slope whether it grows. Survivors go into a list
// that the GPU then draws without the CPU knowing its length.
const PER_PATCH = 256u;
struct Seen { planes: array<vec4f, 8>, eyes: u32, candidates: u32, pad0: u32, pad1: u32 }
struct Args { vertices: u32, instances: atomic<u32>, first_vertex: u32, first_instance: u32, shade_vertices: u32, shades: atomic<u32>, pad0: u32, pad1: u32 }
@group(1) @binding(0) var<storage, read_write> grown: array<Tree>;
@group(1) @binding(1) var<storage, read_write> args: Args;
@group(1) @binding(2) var<uniform> seen: Seen;

fn rand2(seed: u32) -> vec2f {
    var h = seed * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    h = (h >> 22u) ^ h;
    return vec2f(f32(h & 0xffffu), f32(h >> 16u)) / 65536.0;
}

fn visible(p: vec3f, r: f32) -> bool {
    for (var e = 0u; e < seen.eyes; e++) {
        var all_in = true;
        for (var k = 0u; k < 4u; k++) {
            let q = seen.planes[e * 4u + k];
            all_in = all_in && dot(q.xyz, p) + q.w > -r;
        }
        if (all_in) { return true; }
    }
    return false;
}

@compute @workgroup_size(64)
fn grow_trees(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= seen.candidates) { return; }
    let p = patches[id.x / PER_PATCH];
    let k = id.x % PER_PATCH;
    let seed = bitcast<u32>(p.tile_big.w) + k * 7919u;
    let r1 = rand2(seed); let r2 = rand2(seed ^ 0x5bd1e995u);
    let q = (vec2f(f32(k % 16u), f32(k / 16u)) + r1) * 2.0;
    // Where that is in the patch that holds the ground.
    let at = p.tile_small.xy * 32.0 + q * p.tile_small.z;
    let c = vec2u(min(at, vec2f(31.0)));
    let f = at - vec2f(c);
    let i = p.slot * 1089u + c.y * 33u + c.x;
    let a = pool[i];
    let h = mix(mix(a.height, pool[i + 1u].height, f.x), mix(pool[i + 33u].height, pool[i + 34u].height, f.x), f.y);
    let dir0 = normalize(p.c0);
    let off = dir_offset(p.c0, p.half, p.u, p.au, p.v, p.av, q / 32.0);
    let foot = p.center + off * g.planet.w + (dir0 + off) * h;
    let dist = length(foot);
    // Cells further out carry groves: one entry stands for the trees of a wider place.
    let start = p.tile_small.w;
    let grove_of = start > 0.0;
    let small = start < 0.0;
    let tallest = select(select(60.0, 110.0, grove_of) * g.style_b.y, 8.0, small);
    // Each has its own range, so the forest thins out instead of ending on a line.
    let own = fract(r1.x * 31.0 + r2.y * 17.0);
    let end = p.morph_end * mix(select(0.62, 0.30, small), 1.0, own);
    let begin = start * mix(0.50, 0.86, own);
    if (dist > end || dist < begin || !visible(foot, tallest)) { return; }
    // Nothing grows in rivers.
    let water = mix(mix(unpack2x16snorm(a.river), unpack2x16snorm(pool[i + 1u].river), f.x), mix(unpack2x16snorm(pool[i + 33u].river), unpack2x16snorm(pool[i + 34u].river), f.x), f.y) * vec2f(16000.0, 400.0);
    if (water.y > 4.0 && abs(water.x) < water.y + select(12.0, 1.0, small)) { return; }
    let m = unpack4x8unorm(a.material);
    let up = normalize(dir0 + off);
    let slope = dot(oct_decode(a.normal), up);
    let tile = p.tile_big.xy + q / 32.0 * p.tile_big.z;
    let grove = textureSampleLevel(t_tile, rep, tile, 2.0).y;
    if (small) {
        // Grass wears the colour of the ground below it, so it can shrink away unseen. Stones lie anywhere.
        let noise = mix(textureSampleLevel(t_tile, rep, tile, 2.0), textureSampleLevel(t_tile, rep, tile * 32.0, 3.0), 0.45);
        let ground = ground_color(g.pal, g.style_b.x, h, slope, m.x, m.y, m.z, noise, grove, 0.25);
        let shore = select(0.0, 0.10, water.y > 4.0 && abs(water.x) < water.y + 40.0);
        let stone = r2.x < (0.035 + shore) * smoothstep(0.70, 0.85, slope);
        let green = smoothstep(0.30, 0.52, m.y + noise.x * 0.5 - 0.25) * smoothstep(0.84, 0.93, slope) * smoothstep(16.0, 26.0, h) * smoothstep(0.30, 0.42, m.x) * (1.0 - smoothstep(900.0, 1400.0, h));
        if (!stone && fract(r2.x * 9.0) > green * 0.92) { return; }
        let fade = 1.0 - smoothstep(end * 0.70, end, dist);
        let mu = dot(up, g.sun.xyz);
        let haze = veil(foot, h);
        let light = sun_light(h, mu) * cloud_shadow(up, h) * landmark_shadow(foot);
        // Patches of flowers.
        let bloom = !stone && grove > 0.52 && r1.y > 0.72;
        var t: Tree;
        t.foot = foot;
        t.tall = select(mix(1.3, 2.8, r2.y), mix(0.9, 5.5, pow(r2.y, 4.0)), stone) * fade;
        t.turn = r1.x * 6.28;
        t.ground = a.normal;
        let c = select(ground, rock_color(g.pal, g.style_b.x, h) * 0.8, stone);
        t.color = pack4x8unorm(vec4f(c * 0.5, 0.0));
        let petal = select(vec3f(0.95, 0.36, 0.24), vec3f(0.95, 0.75, 0.30), fract(r2.y * 5.0) > 0.6);
        t.glow = pack4x8unorm(vec4f(petal * 0.5, select(0.0, 1.0, bloom)));
        t.haze = vec2u(pack2x16float(haze.xy), pack2x16float(haze.zw));
        t.light = vec2u(pack2x16float(light.xy), pack2x16float(vec2f(light.z, select(2.0, 3.0, stone))));
        let n = atomicAdd(&args.instances, 1u);
        atomicAdd(&args.shades, 1u);
        if (n < arrayLength(&grown)) { grown[n] = t; }
        return;
    }
    if (r2.x > woodland(m.x, m.y, slope, h, grove) * 0.9) { return; }

    var t: Tree;
    t.foot = foot;
    // They rise out of the ground near the edge of their range instead of popping in.
    t.tall = mix(16.0, 42.0, r2.y * r2.y) * (1.0 - smoothstep(end * 0.84, end, dist)) * g.style_b.y;
    // Groves rise over the same stretch where single trees shrink.
    if (grove_of) { t.tall *= 1.35 * smoothstep(begin, begin * 1.2, dist); }
    t.turn = r1.x * 6.28;
    // Coral parasols among the dark conifers, more where it is dry.
    let warm = step(select(0.970, 0.90, grove_of) - 0.10 * (1.0 - smoothstep(0.35, 0.55, m.y)), r1.y);
    let leaf = mix(leaf_color(g.pal), vec3f(0.80, 0.27, 0.19), warm);
    if (warm > 0.5) { t.tall *= -1.35; }
    t.ground = a.normal;
    t.color = pack4x8unorm(vec4f(leaf * (0.75 + 0.6 * fract(r1.y * 7.0)) * 0.5, 0.0));
    // After sunset some trees glow; the golden ones turn pink.
    let mu = dot(up, g.sun.xyz);
    t.glow = pack4x8unorm(vec4f(night_glow(mu) * mix(vec3f(1.0), vec3f(9.0, 0.22, 0.55), warm) * step(0.62, fract(r1.y * 13.0)) * 0.9, 0.0));
    // One haze and light value serves the whole tree.
    let haze = veil(foot, h);
    let light = sun_light(h, mu) * cloud_shadow(up, h) * landmark_shadow(foot);
    t.haze = vec2u(pack2x16float(haze.xy), pack2x16float(haze.zw));
    t.light = vec2u(pack2x16float(light.xy), pack2x16float(vec2f(light.z, select(0.0, 1.0, grove_of && warm < 0.5))));
    // Near ones are made of several parts, and each part is one entry of the list.
    let fine = !grove_of && dist < fine_from(warm > 0.5);
    let parts = select(1u, select(13u, 16u, warm > 0.5), fine);
    let n = atomicAdd(&args.instances, parts);
    atomicAdd(&args.shades, parts);
    for (var k = 0u; k < parts; k++) {
        if (fine) { t.light.y = pack2x16float(vec2f(light.z, 10.0 + f32(k))); }
        if (n + k < arrayLength(&grown)) { grown[n + k] = t; }
    }
}
