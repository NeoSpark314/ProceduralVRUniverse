# Popping and visual continuity

    python3 scripts/check.py popping                      # six flights, a verdict and the worst cases
    python3 scripts/check.py popping --route lowland      # one flight, while you fix it
    cargo run --release -p pvu-lab -- continuity route=ascent from=20 to=25      # everything, also swimming, shimmer and the eyes

It reports and never fails a build. Gradual simplification is free; only sudden change is counted.

## What the numbers mean

| Column | Meaning |
| --- | --- |
| pops, worst | Changes that come all at once, and the strength of the strongest. `+` means more places were suspicious than were looked at (`events=`) |
| swim | Strongest change that shrinks when time slows down: something slides while the head moves |
| shimmer | How much brightness flickers when the head moves by parts of a pixel, at a Quest 3's sharpness. A `?` means the supersampled picture was not steady enough itself |
| eyes | Part of the picture where the eyes see things that no stereo depth can match |

**Strength** is contrast divided by what is just visible at that size, in a simple model. Treat it as a ranking: from about 15 on,
ColorVideoVDP sees the change too. Each case has a picture: before, after, and the difference four times stronger.

## How it works

**Pops.** Each moment is drawn twice from the same pose: with the detail chosen one step earlier (`Engine::hold`) and with the
detail chosen now. Camera and pixel grid are the same, so neither camera motion nor aliasing differs between the two, and no
full-detail reference is needed. Suspicious steps are narrowed down to one frame at 90 Hz, then repeated as a supersampled
close-up with time slowed down five times. A blend or slide shrinks with the step; a pop does not. Leaving out trees, rocks,
sea and cloud banks in turn names the cause; `ground/sky` is the rest, `loading` means that a repeat did not show it.

**Shimmer** compares the normal picture with one of 8 x 8 times the pixels, at four shifts of less than a pixel. A steady error is
not shimmer, only one that varies. The supersampled picture is held against one of 4 x 4 to see that it is steady itself.

**Eyes** looks for every 8 x 8 square of the left eye in the right eye, over all depths beyond 4 m.

## How it was checked, 2027-01-01

- Standing still or only turning gives exactly 0.
- Planted changes at 4.03 s in `dusk` were found at 4.03 s with the right cause: rocks off 128, sea off 78. Haze per pixel, which
  nobody should see, gave 2. Repeat with `plant=4.03:rocks=off`.
- On 21 real events the ranking agrees with [ColorVideoVDP](https://github.com/gfxdisp/ColorVideoVDP) (rank correlation 0.83). That
  metric gave at most 0.02 of its quality points to events of 9 to 13 in `above` and `cave`, and 0.14 to 10.7 to all above 15.

## Limits

- Replays wait for generated ground, so they do not show what late data does on a slow headset.
- A coarse pass over a whole flight can miss a weak pop behind a stronger change in the same step. Use `from`, `to` and a higher `hz`.
- The view is about 5 pixels per degree (`width=512`), so very small pops are missed. Lone flashing pixels are left out on purpose.
- Neither this model nor ColorVideoVDP knows about eye movement, binocular vision or comfort. Only a headset can judge those.
- Flat-looking or wrong depth is not measured yet.

## Why not an existing metric

| Metric | Licence | Why it is not the daily check |
| --- | --- | --- |
| ColorVideoVDP | MIT | Models contrast, colour and flicker for a given display. Needs PyTorch and a reference video; no stereo. Used here to check the ranking |
| [CGVQM](https://github.com/IntelLabs/CGVQM) | Apache 2.0 | A neural network tuned to upscaling, denoising and frame interpolation. Scores blocks of 30 frames, ignores viewing distance, and its error maps smear over time, which is the wrong way round for finding one frame |

## First findings, 2027-01-01

| Flight | Pop | Cause |
| --- | --- | --- |
| transfer 26.14 s | 177 | The moon turns into a blank ball when its terrain takes over from the distant planet |
| lowland, several | 105 to 138 | Tall trees vanish at the lower edge of the view while still in it: trees only |
| ascent 22.40 s, descent 7.61 s | 77 | A giant rock's surroundings in the cloud sea switch |
| ascent 24.58 s, descent 5.49 s | 74, 27 | A strip of ground at the planet's dark edge switches |
| transfer 29.50 s | 44 | A slit opens in a mountain and the sky shows through |
| pillars, throughout | swim 24 | The cloud sea's mesh moves with the head, so its edges wander |

All of these except the wandering cloud edges were fixed the same day: `check.py popping` then found no clear pop in any of the
six flights. The slit was not a hole but wrong haze on a single vertex in front of the horizon.

Shimmer is highest in lowland, ascent and descent (about 8%), against 0.2% in hover. No flight has an eye mismatch.
