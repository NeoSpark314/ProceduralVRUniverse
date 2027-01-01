// Surface colour from terrain attributes. Used by the terrain and by the distant-planet bake,
// so a planet keeps its look from a dot in the sky to the ground.
fn ground_color(pal: array<vec4f, 8>, bands: f32, h: f32, slope: f32, temp: f32, moist: f32, mesa: f32, n: vec4f) -> vec3f {
    let j = (n.x - 0.5);
    let k = (n.y - 0.5);
    var c = mix(pal[1].rgb, pal[0].rgb, smoothstep(0.38, 0.60, moist + j * 0.20));
    // Woodland gathers in moist, mild places.
    let wood = smoothstep(0.42, 0.60, moist + k * 0.45) * smoothstep(0.30, 0.44, temp) * smoothstep(0.84, 0.94, slope);
    c = mix(c, pal[0].rgb * vec3f(0.42, 0.55, 0.6), wood * 0.8);
    c *= 0.72 + 0.56 * n.z;
    // Shore and lowland sand.
    c = mix(c, pal[4].rgb, smoothstep(24.0, 5.0, h + j * 24.0));
    c = mix(c, pal[4].rgb * 0.95, mesa * 0.55 * smoothstep(0.62, 0.40, moist));
    // Rock on steep ground, with coloured bands that follow height.
    let band = h / 140.0 + k * 0.5;
    let stripe = smoothstep(0.30, 0.42, abs(fract(band) - 0.5) + j * 0.12) * 0.75 + 0.25 * step(0.5, fract(band * 0.37));
    let rock = mix(pal[2].rgb, pal[3].rgb, stripe * (0.10 + bands * mesa)) * (0.8 + 0.4 * n.w);
    c = mix(c, rock, smoothstep(0.90, 0.68, slope + j * 0.12));
    // Snow settles where it is cold and not too steep.
    let cold = smoothstep(0.30, 0.20, temp + j * 0.10);
    c = mix(c, pal[5].rgb, cold * smoothstep(0.50, 0.78, slope + k * 0.1));
    return c;
}
fn water_color(pal: array<vec4f, 8>, depth: f32) -> vec3f {
    return mix(pal[7].rgb, pal[6].rgb, exp(-depth / 45.0));
}
