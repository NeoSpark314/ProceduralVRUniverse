// Page, input and WebXR session. The engine itself is Rust; see crates/web.
import init, { App } from './pkg/pvu_web.js';

const $ = (id) => document.getElementById(id);
const params = new URLSearchParams(location.search);
const canvas = $('view');
const controls = new Float32Array(7); // right, up, forward, pitch, yaw, roll, boost
let app, last = 0, xr = null, measuring = false;

// ---- input -------------------------------------------------------------------
const keys = new Set();
const drag = { on: false, x: 0, y: 0, dx: 0, dy: 0 };
addEventListener('keydown', (e) => {
  if (e.target.tagName === 'SELECT') return;
  keys.add(e.code);
  if (e.code === 'KeyH') for (const id of ['hud', 'help', 'bar']) $(id).hidden = !$(id).hidden;
  if (e.code.startsWith('Arrow')) e.preventDefault();
});
addEventListener('keyup', (e) => keys.delete(e.code));
addEventListener('blur', () => keys.clear());
canvas.addEventListener('pointerdown', (e) => { drag.on = true; drag.x = e.clientX; drag.y = e.clientY; canvas.setPointerCapture(e.pointerId); });
canvas.addEventListener('pointerup', () => { drag.on = false; drag.dx = drag.dy = 0; });
canvas.addEventListener('pointermove', (e) => {
  if (!drag.on) return;
  // Distance from where the drag began steers, like a stick.
  drag.dx = (e.clientX - drag.x) / 200;
  drag.dy = (e.clientY - drag.y) / 200;
});
const axis = (v) => (Math.abs(v) < 0.12 ? 0 : v);
const key = (a, b) => (keys.has(a) ? 1 : 0) - (keys.has(b) ? 1 : 0);

function readControls(pads) {
  controls[0] = key('KeyD', 'KeyA');
  controls[1] = key('KeyR', 'KeyF');
  controls[2] = key('KeyW', 'KeyS');
  controls[3] = key('ArrowUp', 'ArrowDown') - drag.dy;
  controls[4] = key('ArrowLeft', 'ArrowRight') - drag.dx;
  controls[5] = key('KeyQ', 'KeyE');
  controls[6] = keys.has('ShiftLeft') || keys.has('ShiftRight') ? 1 : 0;
  for (const { pad, hand } of pads) {
    const b = (i) => pad.buttons[i]?.value ?? 0;
    if (hand) {
      // XR controllers: the stick is on axes 2 and 3.
      const x = axis(pad.axes[2] ?? 0), y = axis(pad.axes[3] ?? 0);
      if (hand === 'left') { controls[0] += x; controls[2] -= y; controls[1] -= b(1); }
      else { controls[4] -= x; controls[3] -= y; controls[1] += b(1); }
      if (b(0) > 0.5) controls[6] = 1;
    } else {
      controls[0] += axis(pad.axes[0] ?? 0); controls[2] -= axis(pad.axes[1] ?? 0);
      controls[4] -= axis(pad.axes[2] ?? 0); controls[3] -= axis(pad.axes[3] ?? 0);
      controls[1] += b(7) - b(6); controls[5] += b(4) - b(5);
      if (b(0) > 0.5) controls[6] = 1;
    }
  }
}

// ---- frames ------------------------------------------------------------------
function step(time) {
  const dt = last ? (time - last) / 1000 : 0;
  last = time;
  return dt;
}
function tick(time) {
  if (xr) return;
  requestAnimationFrame(tick);
  const scale = Number(params.get('scale') ?? Math.min(devicePixelRatio, 1.5));
  const w = Math.round(canvas.clientWidth * scale), h = Math.round(canvas.clientHeight * scale);
  readControls([...navigator.getGamepads()].filter(Boolean).map((pad) => ({ pad })));
  app.frame(step(time), controls, w, h);
  if (app.status && !$('hud').hidden) $('hud').textContent = app.status();
}

// ---- WebXR -------------------------------------------------------------------
async function enterVr() {
  const session = await navigator.xr.requestSession('immersive-vr', { requiredFeatures: ['webgpu'], optionalFeatures: ['layers', 'local'] });
  const binding = new XRGPUBinding(session, app.device());
  const scaleFactor = Number(params.get('xrscale') ?? 1);
  const layer = binding.createProjectionLayer({ colorFormat: app.format(), scaleFactor });
  session.updateRenderState({ layers: [layer], depthNear: 0.1, depthFar: 1e9 });
  const rates = session.supportedFrameRates;
  if (rates?.length && session.updateTargetFrameRate) {
    const want = Number(params.get('hz') ?? 90);
    const best = [...rates].sort((a, b) => Math.abs(a - want) - Math.abs(b - want))[0];
    session.updateTargetFrameRate(best).catch(() => {});
  }
  const space = await session.requestReferenceSpace('local');
  const poses = new Float32Array(22), layers = new Uint32Array(2);
  xr = session;
  last = 0;
  session.addEventListener('end', () => { xr = null; last = 0; requestAnimationFrame(tick); });
  session.requestAnimationFrame(function draw(time, frame) {
    session.requestAnimationFrame(draw);
    const pads = [];
    for (const s of session.inputSources) if (s.gamepad) pads.push({ pad: s.gamepad, hand: s.handedness });
    readControls(pads);
    const pose = frame.getViewerPose(space);
    if (!pose) return;
    const textures = [];
    pose.views.forEach((view, i) => {
      if (i > 1) return;
      const sub = binding.getViewSubImage(layer, view);
      textures.push(sub.colorTexture);
      layers[i] = sub.getViewDescriptor().baseArrayLayer ?? 0;
      const { position: p, orientation: q } = view.transform;
      const m = view.projectionMatrix;
      // The engine builds its own reversed, infinite projection from the field of view.
      poses.set([p.x, p.y, p.z, q.x, q.y, q.z, q.w, (m[8] - 1) / m[0], (m[8] + 1) / m[0], (m[9] - 1) / m[5], (m[9] + 1) / m[5]], i * 11);
    });
    app.frame_xr(step(time), controls, textures, layers.subarray(0, textures.length), poses);
  });
}

// ---- measuring ---------------------------------------------------------------
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function measure(names) {
  if (measuring) return;
  measuring = true;
  const results = [];
  for (const name of names) {
    $('route').value = name;
    const seconds = app.play(name);
    await sleep(seconds * 1000);
    results.push(JSON.parse(app.results(name)));
  }
  app.play('');
  $('route').value = '';
  measuring = false;
  const report = { date: new Date().toISOString(), agent: navigator.userAgent, query: location.search, xr: !!xr, results };
  window.pvuReport = report;
  console.log(JSON.stringify(report));
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([JSON.stringify(report, null, 1)], { type: 'application/json' }));
  a.download = `pvu-${Date.now()}.json`;
  if (!params.has('quiet')) a.click();
}

// ---- start -------------------------------------------------------------------
async function start() {
  const advice = 'Try an up-to-date Chrome or Edge on Windows, Mac or Android, or Safari 26 or later.\nOn a Quest, update to Browser 156 or later.';
  if (!navigator.gpu) throw new Error(`This browser has no WebGPU, which this page needs to draw.\n\n${advice}`);
  // The adapter must be able to serve a headset. wgpu cannot ask for that itself.
  const request = navigator.gpu.requestAdapter.bind(navigator.gpu);
  navigator.gpu.requestAdapter = async (o) => (await request({ ...o, xrCompatible: true })) ?? request(o);
  if (!(await navigator.gpu.requestAdapter())) {
    throw new Error(`This browser has WebGPU, but found no graphics card it can use.\nCheck that hardware acceleration is on in the browser settings.\n\n${advice}`);
  }

  await init();
  canvas.width = canvas.clientWidth;
  canvas.height = canvas.clientHeight;
  app = await App.create(canvas, Number(params.get('seed') ?? 39), params.get('variants') ?? '', Number(params.get('msaa') ?? 4));
  for (const r of app.routes().split(',')) $('route').add(new Option(`Flight: ${r}`, r));
  $('route').onchange = (e) => { app.play(e.target.value); e.target.blur(); };
  $('lab').onclick = () => measure(app.routes().split(','));
  if (params.has('route')) app.play($('route').value = params.get('route'));
  $('message').hidden = true;
  $('bar').hidden = false;
  requestAnimationFrame(tick);
  if (params.has('lab')) measure(params.get('lab') ? params.get('lab').split(',') : app.routes().split(','));

  if (await navigator.xr?.isSessionSupported('immersive-vr').catch(() => false)) {
    const b = $('vr');
    b.hidden = false;
    if (!('XRGPUBinding' in window)) {
      b.disabled = true;
      b.textContent = 'VR needs WebGPU in WebXR';
    } else {
      b.onclick = () => enterVr().catch((e) => { xr = null; requestAnimationFrame(tick); alert(`VR did not start: ${e.message}`); });
    }
  }
  window.pvu = app;
}
start().catch((e) => {
  console.error(e);
  $('message').hidden = false;
  $('message').textContent = e.message ?? String(e);
});
