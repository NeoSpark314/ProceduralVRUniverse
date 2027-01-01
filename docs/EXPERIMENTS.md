# Experiments

1. State the guess, with a number.
2. Add a variant next to the current code: a field in `Variants` (`crates/render/src/lib.rs`) and its `key=value` name.
3. Check that it is right: `python3 scripts/check.py`, then `python3 scripts/check.py --variant key=value` to compare the pictures.
4. Measure old and new alternately, five times each. On a headset, open `?lab&variants=...` and enter VR.
5. Keep it if the gain exceeds the run-to-run noise and no other flight gets worse.
6. Add a line below, also when it failed.

Replays are repeatable: the lab waits for generated patches, and the image hash it prints must match between runs of the
same code on the same device.

## Baseline, 2027-01-01

Budgets are for a Quest 3: 8.5 ms of GPU time, 3 ms of main-thread CPU, 1.2 million triangles, 200 draw calls, both eyes together.

| Measure | Now | Notes |
| --- | --- | --- |
| Triangles, lowland flight, two eyes | 1.40 million median, 1.49 million worst | over budget; includes about 0.33 million for tree candidates, many of which do not grow |
| Draw calls, two eyes | 24 | |
| Patch selection, CPU | 0.23 ms average, 0.30 ms worst | native, desktop CPU, 432 patches drawn |
| Patch generation, CPU reference | 1.8 ms per patch | the GPU version is the default |
| GPU against CPU terrain | see `pvu-lab parity` | the test allows 0.5 m and 3 degrees |
| Frame time on a Quest 3 | not measured | |

## After "Painted monuments", 2027-01-01

Two eyes, worst frame of each flight on the default system (seed 39), 150 frames:

| Flight | Triangles | Patches drawn |
| --- | --- | --- |
| lowland | 1.29 million | 210 |
| ascent | 1.14 million | 188 |
| descent | 0.53 million | 96 |
| transfer | 1.29 million | 212 |
| hover | 1.33 million | 226 |
| dusk | 1.55 million | 264 |

CPU patch generation rose from 1.8 to 2.3 ms because of the lone peaks. These flights differ from the baseline's, so the two
tables do not compare directly. Cloud banks (`banks=off`) have not been timed on real hardware.

## First run on a real graphics card, 2027-01-01

NVIDIA RTX 6000 Ada, native, 1680 x 1760 per eye, commit a0b80fa. All stages, both eyes: median 0.52 to 0.63 ms, 95th percentile
0.66 to 0.92 ms. The card idled at about a third of its clock, and medians moved by up to 20% between runs, so these
times say little about a Quest 3. Without trees the lowland 95th percentile fell by 17%. Haze per pixel raised it by 10%.
Cloud banks showed no clear cost.

## Log

| Date | Idea | Result | Kept |
| --- | --- | --- | --- |
| 2027-01-01 | Cull with boxes instead of spheres, and keep the bounds in the node | Selection 0.39 to 0.23 ms; patches drawn in the benchmark 569 to 432 | yes |
| 2027-01-01 | Haze per vertex instead of per pixel | Picture differs by 0.01 of 255 on average; speed to be measured on a headset | yes |
| 2027-01-01 | Skirts off | 32 of 129,600 pixels change clearly: hairline gaps do exist | skirts stay on |
| 2027-01-01 | List the trees that grow and are in view in a compute pass, then draw them indirectly | Same picture (1 of 518,400 pixels differs clearly). Worst frame, two eyes: lowland 1.31 to 1.19 million triangles, dusk 1.53 to 1.42. Haze and light once per tree instead of per vertex. GPU time to be measured | yes |
| 2027-01-01 | Terrain `range` 4.5 to 3.6, morphing from 0.9 of a level's range instead of 0.85 | RTX 6000 Ada at 3360 x 3520 per eye: range 3.5 was 12% faster in hover, unclear elsewhere. Worst triangles, two eyes: dusk 1.45 to 1.15 million, lowland 1.20 to 1.00, hover 0.96, transfer 1.06. Fine ledges on distant rock get smoother | yes |
| 2027-01-01 | Trees borrow coarser ground where the terrain is coarse | Trees no longer vanish in patches when terrain detail drops | yes |
| 2027-01-01 | "Cloud pillars": giant rocks, cloud sea, cached rock shadows | Worst triangles, two eyes, 50 frames, software run: lowland 1.20 million (tree range cut from 1900 to 1750 m, sea disc from 128 x 96 to 112 x 64 to stay within 1.2), transfer about 1.11, pillars 0.49, cave 0.53. RTX 6000 Ada at 3360 x 3520 per eye, median: hover 1.66 ms, pillars 1.71, above 2.01, cave 1.57, lowland 1.40. Without the sea 39 to 42% less in hover, pillars and above, 11% less in lowland. Cost of the rocks is within the noise | yes |
| 2027-01-01 | Skip ground and trees whose lines of sight enter a closed cloud sea (`under=on` draws them) | Six views identical to the last pixel. Hover 0.54 to 0.36 million triangles; software frame time 109 to 63 ms, which includes the next row. RTX 6000 Ada, 3360 x 3520: 23% faster in hover (1.44 to 1.11 ms), 17% in pillars, no clear change elsewhere | yes |
| 2027-01-01 | Cloud sea reads one texture projection where one is enough, and only the scales in use | Same look. Together with the row above, medians went from 1.66 to 1.11 ms in hover, 1.71 to 1.16 in pillars and 2.01 to 1.60 in above; viewpoints moved slightly in between | yes |
| 2027-01-01 | Layered rock with two levels of blocks, taller clouds, sea disc of 160 x 88 | Worst triangles, two eyes, 50 frames: transfer 1.12 million, lowland 0.78. RTX 6000 Ada, 3360 x 3520, interleaved builds: 16 to 34% slower than the second pass | yes |
| 2027-01-01 | Cloud piles per vertex instead of per pixel, and open places skipped before any texture read | Same picture. Same card, interleaved: 8 to 20% faster. Medians: hover 1.36 ms, pillars 1.41, above 1.72, dusk 1.42, lowland 1.32. Against the second pass that is 9 to 12% slower in hover, pillars and dusk, level elsewhere | yes |
| 2027-01-01 | Against the flat look: cloud sea shaded by its thickness, its shadow on the ground (one cube lookup), relief that leans more with distance, mountains of up to about 4 km, layered cliffs, a shadow strip per tree | Worst triangles, two eyes, 50 frames: transfer 1.18 million, lowland 0.97. RTX 6000 Ada, 3360 x 3520, interleaved, idle card: 8 to 25% slower, transfer level. Medians: hover 1.73 ms, pillars 1.77, above 2.04, dusk 1.55, lowland 1.67, orbit 1.32, ascent 1.51 | yes |
| 2027-01-01 | Ground hidden by clouds tested with the same cloud shapes as the picture, so the safety margins shrink; light and dark crowns in the forest beyond the last trees | Same picture with and without the skipping in 11 views. Worst triangles in 30 to 50 frames: hover 660 to 536 thousand; over 600 frames pillars 684 to 625, ascent 564 to 510; transfer stays at 1.18 million, so the limit there is no further away. Same card: hover 7% and pillars 6% faster, lowland and orbit perhaps 5% slower, the rest within noise. The crowns were removed again with the groves below | yes |
| 2027-01-01 | Groves: one instance draws three cones, from the end of the single trees to 6 km. Each tree has its own range, so there is no line where they end | Forests cover distant hills. Worst triangles in 50 frames: transfer 1.19 million, lowland 0.98. RTX 6000 Ada, 3360 x 3520, interleaved, together with the row below: lowland level at 1.73 ms | yes |
| 2027-01-01 | Ground pixels that mist hides completely return before any lighting; seen from above, mist under closed cloud is now dense enough for that | Same picture with and without the early return in 9 views, apart from single pixels. Same card, both rows against the version before: above 24% faster, pillars and ascent 10%, hover 7%, dusk 6%; lowland, orbit and transfer within noise. Medians: hover 1.58 ms, pillars 1.50, above 1.58, dusk 1.50, lowland 1.73, orbit 1.27, ascent 1.40 | yes |
| 2027-01-01 | Patches are drawn in quarters: a quarter out of view is skipped, and one that still has its parent's shape as a whole uses every second vertex | Every picture bit for bit the same. Worst triangles in 50 frames: transfer 1.19 to 0.86 million, lowland 0.98 to 0.68, dusk 0.60 to 0.43, hover 0.54 to 0.42, ascent 0.44 to 0.36, orbit 0.36 to 0.29. Up to 8 draw calls for the ground instead of 1. On the desktop card (limited by pixels) GPU medians moved -5 to +6%, mostly noise; the processor spends 0.03 to 0.10 ms more. Quest to be measured | yes |
| 2027-01-01 | Rivers along the zero line of one noise octave: gorges, wide valleys and winding water, drawn per pixel from a distance stored in each vertex | Rivers from the ground up to orbit, no extra draw calls. Vertex 16 to 20 bytes. Worst triangles on the river flight: 0.86 million. Desktop GPU median: lowland 0.66 to 0.72 ms, above 0.49 to 0.52, other flights within 0.02 ms (2064x2208 per eye). Quest to be measured | yes |
| 2027-01-01 | Trees load ground of their own level even where the terrain is drawn coarser | The one clear pop on the river flight (trees on far slopes, strength 62) is gone | yes |
| 2027-01-01 | Grass, flowers and stones within 420 m, grown by the tree pass from cells 75 m wide and drawn in the same call. Grass wears the colour of the ground and shrinks with distance | No pops on the meadow, lowland and river flights. No extra draw calls. Worst triangles on the low meadow flight: 0.97 of 1.2 million. Desktop GPU medians within 2% on the five flights measured before and after; on the meadow, trees and ground cover together take 0.12 of 0.68 ms. Quest to be measured | yes |
| 2027-01-01 | Near trees are drawn in detail from several 30-corner entries of the same list: conifers of 130 triangles within 300 m, parasols of 160 within 750 m. Every corner starts on the simple tree and moves to its place as you come closer | No pops on six flights. No extra draw calls. Worst triangles: meadow 0.97 to 1.03 of 1.2 million. GPU to be measured | yes |
| 2027-01-01 | Found with `check.py popping` and fixed: a planet fades in over its picture from afar; tree cells are culled with room for the trees; haze tables and lookup agree on which side of the horizon a line of sight is; cloud piles and rock shadows fade before they run out; no ground is skipped under clouds that are see-through at night | Strongest pops before: transfer 177, lowland 138, ascent 77, descent 74. After: no clear pop in six flights | yes |

## Worth trying next

- Draw the closed part of the cloud sea before the terrain, so depth testing rejects what it hides.
- Patches of 16 or 64 quads per side.
- A smaller `range` in `stream::Config`: fewer triangles, until neighbouring levels start to show.
- 16-bit maths in fragment shaders (`shader-f16`).
- Refresh the atmosphere tables every second frame, or half of them per frame.
- Generate patches in a fragment shader instead of a compute shader.
