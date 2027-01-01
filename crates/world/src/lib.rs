//! The world: everything that follows from a seed. No graphics API here.
pub mod cube;
pub mod landmark;
pub mod noise;
pub mod style;
pub mod system;
pub mod terrain;

/// Raise this whenever terrain output changes, so saved places and benchmarks never shift silently.
pub const GENERATOR_VERSION: u32 = 6;
