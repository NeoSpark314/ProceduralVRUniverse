// One grown tree, 48 bytes. `ground` is the slope it stands on, octahedral. Negative `tall`: a parasol.
struct Tree { foot: vec3f, tall: f32, haze: vec2u, light: vec2u, color: u32, glow: u32, turn: f32, ground: u32 }
