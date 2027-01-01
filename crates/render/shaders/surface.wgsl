// Surface colour from terrain attributes. Used by the terrain and by the distant-planet bake,
// so a planet keeps its look from a dot in the sky to the ground.
fn leaf_color(pal: array<vec4f, 8>) -> vec3f { return pal[0].rgb * vec3f(0.32, 0.50, 0.95); }
// Share of the ground that trees cover. The trees themselves use the same rule.
fn woodland(temp: f32, moist: f32, slope: f32, h: f32, grove: f32) -> f32 {
    return smoothstep(0.38, 0.58, moist + (grove - 0.5) * 0.7) * smoothstep(0.26, 0.38, temp) * smoothstep(0.80, 0.93, slope) * smoothstep(6.0, 16.0, h);
}
fn layer_tone(i: f32) -> f32 {
    let x = fract(i * 0.6180340);
    return fract(x * 7.31 + x * x * 3.7);
}
// Layers of rock with uneven thickness: each has its own tone.
fn rock_color(pal: array<vec4f, 8>, bands: f32, h: f32) -> vec3f {
    let f = h / 170.0;
    // Triangle waves stretch some layers and squeeze others.
    let g1 = f + 0.9 * abs(fract(f * 0.23) - 0.5) + 0.5 * abs(fract(f * 0.61 + 0.2) - 0.5);
    let i = floor(g1);
    let t = mix(layer_tone(i), layer_tone(i + 1.0), smoothstep(0.72, 1.0, g1 - i));
    let light = pal[2].rgb;
    let dark = mix(pal[2].rgb, pal[3].rgb, 0.55) * 0.85;
    var c = mix(light, dark, smoothstep(0.30, 0.75, t) * bands);
    return mix(c, mix(dark, pal[3].rgb, 0.7), smoothstep(0.80, 0.90, t) * bands);
}
// `wood`: how strongly woodland tints the ground. 1 where no single trees are drawn.
fn ground_color(pal: array<vec4f, 8>, bands: f32, h: f32, slope: f32, temp: f32, moist: f32, mesa: f32, n: vec4f, grove: f32, wood: f32) -> vec3f {
    let j = (n.x - 0.5);
    let k = (n.y - 0.5);
    var c = mix(pal[1].rgb, pal[0].rgb, smoothstep(0.34, 0.62, moist + j * 0.5));
    // Broad brush strokes: a few soft steps of brightness.
    c *= 0.80 + 0.40 * smoothstep(0.35, 0.65, n.z);
    c = mix(c, leaf_color(pal) * (0.85 + 0.5 * n.x), woodland(temp, moist, slope, h, grove) * wood);
    // Shore and lowland sand.
    c = mix(c, pal[4].rgb, smoothstep(26.0, 8.0, h + j * 20.0));
    // Rock on steep ground and on high ground.
    let rock = rock_color(pal, bands, h + k * 60.0) * (0.85 + 0.3 * n.w);
    let bare = max(1.0 - smoothstep(0.72, 0.90, slope + j * 0.12), smoothstep(1100.0, 2000.0, h + k * 900.0));
    c = mix(c, rock, bare);
    // Snow settles where it is cold and not too steep.
    let cold = 1.0 - smoothstep(0.26, 0.40, temp + j * 0.16);
    c = mix(c, pal[5].rgb, cold * smoothstep(0.62, 0.86, slope + k * 0.3));
    return c;
}
fn water_color(pal: array<vec4f, 8>, depth: f32) -> vec3f {
    return mix(pal[7].rgb, pal[6].rgb, exp(-depth / 30.0));
}
