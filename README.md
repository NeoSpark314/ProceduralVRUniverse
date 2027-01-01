# Procedural VR Universe

A procedural universe you fly through in VR, from the ground to another planet, without a cut.
Written in Rust on WebGPU. It runs in the browser, and natively for testing and measuring.

**State:** baseline. It runs in Chrome's WebGPU and natively on a software renderer. It has not been tried on a
real graphics card or a headset yet, so every speed on real hardware is still to be measured.

## Run it

You need Rust, and once:

    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --version 0.2.132 --locked

Then:

    scripts/build-web.sh
    python3 scripts/serve.py        # http://localhost:8080

**On a Quest 3** (Browser 156 or later, which adds WebGPU in WebXR): connect it by USB with developer mode on, run
`adb reverse tcp:8080 tcp:8080`, open `http://localhost:8080` in the headset's browser and press *Enter VR*.
WebXR only works on `localhost` or over HTTPS.

| Input | Fly | Turn | Up, down | Faster |
| --- | --- | --- | --- | --- |
| Keyboard | W S A D | arrows or drag, Q E roll | R F | Shift |
| VR controllers | left stick | right stick | right grip, left grip | trigger |
| Gamepad | left stick | right stick, bumpers roll | triggers | A |

Speed follows height: the same stick takes you through a canyon or out to the next planet.

Page options: `?seed=7`, `?route=lowland`, `?lab` (measure all flights and save the results), `?variants=haze=pixel,trees=off`,
`?scale=1`, `?xrscale=0.8`, `?msaa=1`, `?hz=72`.

## Measure it

    cargo run --release -p pvu-lab -- replay route=all
    cargo run --release -p pvu-lab -- shot route=ascent "t=0;12;30" size=1280x720
    cargo run --release -p pvu-lab -- bench

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how it fits together and
[docs/EXPERIMENTS.md](docs/EXPERIMENTS.md) for how to try an optimization and what has been tried.

## Test it

    cargo test
    node tests/web-smoke.mjs        # needs Playwright; uses a simulated headset

MIT license.
