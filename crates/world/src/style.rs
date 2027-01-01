//! The look, in one place. Planet palettes and air live in `system.rs`; what is shared by all planets lives here.
//! The target is "Painted monuments": soft painterly light, lone giant peaks, terraced rock and a glowing dusk.
use glam::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Colour of sunlight before the atmosphere.
    pub sun_tint: Vec3,
    /// 1 = as computed, higher = bolder colours.
    pub saturation: f32,
    pub exposure: f32,
    /// Thickness of the air. Higher means deeper haze and stronger sunsets.
    pub haze: f32,
    /// Strength of the coloured rock bands.
    pub strata: f32,
    pub tree_size: f32,
    /// Brightness of skylight in the shade.
    pub ambient: f32,
    /// Colour of skylight, mixed half and half with the planet's own sky.
    pub skylight: Vec3,
    /// Colour that haze and shade take on around sunset.
    pub dusk: Vec3,
    /// Light from water and some trees after sunset.
    pub glow: Vec3,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            sun_tint: Vec3::new(1.12, 0.95, 0.76),
            saturation: 1.18,
            exposure: 0.25,
            haze: 1.35,
            strata: 0.9,
            tree_size: 1.0,
            ambient: 1.15,
            skylight: Vec3::new(0.28, 0.47, 1.0),
            dusk: Vec3::new(1.50, 0.66, 2.0),
            glow: Vec3::new(0.03, 0.87, 0.69),
        }
    }
}
