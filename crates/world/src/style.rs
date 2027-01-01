//! The look, in one place. Planet palettes and air live in `system.rs`; what is shared by all planets lives here.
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
}

impl Default for Style {
    fn default() -> Self {
        Self { sun_tint: Vec3::new(1.06, 0.97, 0.82), saturation: 1.22, exposure: 0.24, haze: 1.0, strata: 0.9, tree_size: 1.0, ambient: 1.15 }
    }
}
