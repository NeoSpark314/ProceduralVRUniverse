# Working on this engine

After every change run

    python3 scripts/check.py

It builds, tests, draws twelve standard views, compares them with `main`, and prints a few lines. While you work on one part,
name it and get an answer in about ten seconds: `check.py clouds`. The parts are terrain, rocks, clouds, sky, trees, streaming,
flight, web and shared. `check.py map` lists the files, tests and views of each.

- Read the printed lines. Open `out/check/look.png` only when a view changed and you need to see how: old, new, difference.
- Compare with your previous try: `--vs last`. Compare a variant with the default: `--variant haze=pixel --views dusk,rings`.
- Need one picture of your own? `cargo run -q -p pvu-lab -- shot route=cave t=6 size=640x360`. Keep it this small.
- Full logs are in `out/check/*.log`. Search them, do not print them.
- Triangle or draw call counts may have grown? `check.py budget` flies every route in about a minute.
- Changed anything that depends on distance, speed or loading? `check.py popping` flies and reports sudden changes and their
  cause. While you fix one, name its flight: `check.py popping --route lowland`. It never fails a build.
- A changed picture is not a failure. Decide whether you meant it, and say so in the pull request.
- Times from a software renderer say nothing about a headset. Never report them as speed.

Before a pull request, run `check.py` without a name once: it looks at all views, also those you did not expect to change.

`docs/ARCHITECTURE.md` explains how the parts fit together. Read `docs/EXPERIMENTS.md` before trying an optimization.

Without a graphics card on Linux: `apt-get install mesa-vulkan-drivers`. The first run also builds `main`, so it takes longer.

## Adding a check

Give it a name in `scripts/check.py` and print at most five lines: the verdict first, then the worst cases with file and line or
view and time. Put everything else in a log, and draw at most one picture, only if something changed. Report before you forbid:
a check should fail only on what is certainly wrong. A new file belongs in the `ASPECTS` table; until then it counts as shared
and every view is checked.
