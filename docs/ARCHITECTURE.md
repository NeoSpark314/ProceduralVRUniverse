# Architecture

## Mission

We build a procedural universe you can fly through in VR, from a cave floor to another planet, without a cut, a pop or a
dropped frame. It runs in the browser on a Quest 3. Every part that costs time sits behind a small contract, can be
replaced on its own, and is kept only if it measures better.

When two goals conflict, the lower number wins.

1. The frame is sacred. Late data lowers detail; it never delays a frame.
2. The headset decides. A speed claim counts once it is measured on a Quest 3.
3. Every hot path is replaceable: a contract, a simple reference version, and any number of faster variants.
4. The seed is the truth. Same seed and generator version, same universe.
5. One world, many representations, all from the same planet definition.
6. Spend where the eye can see it.

## Crates

| Crate | Job | Knows about |
| --- | --- | --- |
| `world` | Seeds, star system, terrain maths, CPU reference generator | nothing else |
| `stream` | Which patches to draw and which to generate | `world` |
| `render` | All GPU memory, shaders, drawing for any number of eyes | `world`, `stream` data |
| `app` | Flight, recorded routes, telemetry, the frame loop | all of the above |
| `web` | Browser entry points. WebXR itself is in `web/main.js` | `app` |
| `lab` | Pictures, replays, parity check, benchmarks | `app` |

## One frame

1. The pilot or a recorded route gives the head position, in metres from the sun, in 64-bit.
2. `Streamer::update` walks six quadtrees, one per cube face. It fills a list of patches to draw and a list to generate.
3. The renderer generates up to 16 new patches in a compute pass. Their height bounds arrive a few frames later, and only then
   can the patches be used.
4. Two small lookup tables are refreshed for the atmosphere and shared by both eyes.
5. Each eye is one render pass: terrain, trees, planets, sky, stars, rings, clouds. Tone mapping is in the materials.

## Decisions worth knowing

- **Precision.** A vertex is an offset from its patch centre, computed without subtracting large numbers. Noise uses an
  integer lattice plus a fraction. WGSL's `sin` and `cos` are too coarse, so `cube.rs` and `cube.wgsl` have their own.
- **No cracks or pops.** Each vertex slides onto its parent's grid before the patch is swapped, and every level evaluates the
  same height function. Late children start in the parent's shape and blend in over 0.4 s. Skirts hide what rounding leaves.
- **16 bytes per vertex**: height, two normals, and packed climate. Positions are rebuilt in the vertex shader.
- **Water is terrain.** Ground below sea level is flattened and shaded as water, so there is no blending and no overdraw.
- **Trees are not stored.** A tree instance looks up its ground in the patch pool and decides from climate and slope
  whether it exists. They always come from one patch level, so they never move.
- **Haze** comes from a volume laid out by horizon, sun direction and distance. It works from the ground and from space,
  and does not change when the head turns.
- **Depth** is reversed 32-bit float with no far plane, so a cockpit and a planet fit in one range.

- **The look is data.** Shared values are in `world/src/style.rs`, planet palettes and air in `world/src/system.rs`. The target is
  "Painted monuments": lone peaks of up to 9 km, layered rock, deep haze and a violet dusk with glowing water.
- **Distance is painted.** Single trees end at 2.2 km, where the same woodland rule tints the ground instead. Cloud banks are
  pre-shaped cards (`render/src/banks.rs`) that fade out before they come close enough to look flat.

## Known limits

- Rivers, caves and overhangs are not built yet. Canyons are noise, not water.
- Clouds are a single curved layer. You pass through mist, not volume.
- Planets do not turn or move along their orbits yet.
- Mountains do not cast shadows.
- There is no cockpit, which matters for comfort in VR.
- Shaders compile at start-up, so the first load takes a moment.
