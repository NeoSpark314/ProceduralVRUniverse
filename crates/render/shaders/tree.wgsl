// Within this distance a tree starts to grow from its simple shape into a detailed one, made of several entries of 30 corners.
// There are few parasols and they stand out, so they get more room.
fn fine_from(parasol: bool) -> f32 { return select(300.0, 750.0, parasol); }
// One grown tree, 48 bytes. `ground` is the slope it stands on, octahedral. Negative `tall`: a parasol.
struct Tree { foot: vec3f, tall: f32, haze: vec2u, light: vec2u, color: u32, glow: u32, turn: f32, ground: u32 }
