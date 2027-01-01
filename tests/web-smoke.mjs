// Runs the browser build in headless Chrome: the page, then a stand-in VR session.
// With --pages, the site is served the way GitHub Pages does it: in a sub-path, without cross-origin headers.
// The stand-in checks our half of WebXR (texture wrapping, poses, both eyes). It is not a headset.
import { createRequire } from 'node:module';
import { spawn, execSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
const require = createRequire(execSync('npm root -g').toString().trim() + '/');
const { chromium } = require('playwright');

const pages = process.argv.includes('--pages');
const port = pages ? 8124 : 8123;
const url = `http://localhost:${port}/${pages ? 'ProceduralVRUniverse/' : ''}`;
const out = pages ? 'out/pages' : 'out';
const server = spawn('python3', [new URL('../scripts/serve.py', import.meta.url).pathname, port, ...(pages ? ['--pages'] : [])], { stdio: 'ignore' });
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ['--enable-unsafe-webgpu', '--use-webgpu-adapter=swiftshader', '--enable-features=Vulkan', '--use-vulkan=swiftshader', '--use-angle=swiftshader', '--disable-vulkan-surface', '--ignore-gpu-blocklist', '--no-sandbox'],
});
let failed = false;
const seen = [];
const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); failed ||= !ok; };
try {
  const page = await browser.newPage({ viewport: { width: 320, height: 180 } });
  const errors = seen;
  await page.route('**/favicon.ico', (r) => r.fulfill({ status: 204 }));
  page.on('console', (m) => { if (['error', 'warning'].includes(m.type())) errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(e.message));
  await page.addInitScript(() => {
    const W = 320, H = 320;
    // Software rendering is slow: wait for each frame instead of queueing hundreds.
    const raf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (f) => { const d = window.pvu?.device(); (d ? d.queue.onSubmittedWorkDone() : Promise.resolve()).then(() => raf(f)); };
    const views = [[-1, -0.0315], [1, 0.0315]].map(([s, x]) => {
      // Left, right, down, up tangents of each eye, as a browser would encode them.
      const [l, r, b, t] = s < 0 ? [-1.3, 0.8, -1.1, 0.9] : [-0.8, 1.3, -1.1, 0.9];
      const m = new Float32Array(16);
      m[0] = 2 / (r - l); m[5] = 2 / (t - b); m[8] = (r + l) / (r - l); m[9] = (t + b) / (t - b); m[10] = -1; m[11] = -1; m[14] = -0.1;
      return { eye: s < 0 ? 'left' : 'right', projectionMatrix: m, transform: { position: { x, y: 0, z: 0 }, orientation: { x: 0, y: 0, z: 0, w: 1 } } };
    });
    class Session extends EventTarget {
      inputSources = [];
      updateRenderState() {}
      async requestReferenceSpace() { return {}; }
      requestAnimationFrame(f) { window.xrFrames = (window.xrFrames ?? 0) + 1; if (window.xrFrames < 15) pvu.device().queue.onSubmittedWorkDone().then(() => setTimeout(() => f(performance.now(), { getViewerPose: () => ({ views }) }), 1)); else window.xrDone = true; }
    }
    window.XRGPUBinding = class {
      constructor(_, device) { this.device = device; }
      createProjectionLayer({ colorFormat }) {
        window.xrFormat = colorFormat;
        window.xrTexture = this.device.createTexture({ size: [W, H, 2], format: colorFormat, usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC });
        window.xrDevice = this.device;
        return {};
      }
      getViewSubImage(_, view) { return { colorTexture: window.xrTexture, getViewDescriptor: () => ({ dimension: '2d', baseArrayLayer: view.eye === 'left' ? 0 : 1, arrayLayerCount: 1 }) }; }
    };
    Object.defineProperty(navigator, 'xr', { value: { isSessionSupported: async () => true, requestSession: async () => new Session() } });
  });
  await page.goto(`${url}?scale=1&msaa=1`);
  await page.waitForFunction(() => window.pvu, null, { timeout: 60000 });
  await page.waitForFunction(() => /patches \d\d.*late 0/.test(pvu.status()), null, { timeout: 45000 }).catch(() => {});
  mkdirSync(out, { recursive: true });
  await page.screenshot({ path: `${out}/web.png` });
  const status = await page.evaluate(() => pvu.status());
  check(/patches [1-9]/.test(status), `page draws terrain: ${status.replaceAll('\n', ' | ')}`);

  check(await page.evaluate(() => crossOriginIsolated) === !pages, pages ? 'runs without cross-origin isolation' : 'page is cross-origin isolated');

  await page.click('#vr');
  await page.waitForFunction(() => window.xrDone, null, { timeout: 60000 });
  const eyes = await page.evaluate(async () => {
    const d = window.xrDevice, row = 1280, out = [];
    for (const z of [0, 1]) {
      const b = d.createBuffer({ size: row * 320, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
      const e = d.createCommandEncoder();
      e.copyTextureToBuffer({ texture: window.xrTexture, origin: [0, 0, z] }, { buffer: b, bytesPerRow: row }, [320, 320]);
      d.queue.submit([e.finish()]);
      await b.mapAsync(GPUMapMode.READ);
      out.push([...new Uint8Array(b.getMappedRange())]);
    }
    return out;
  });
  const swap = (await page.evaluate(() => window.xrFormat)).startsWith('bgra');
  const spread = eyes.map((p) => new Set(p.filter((_, i) => i % 4 === 1)).size);
  check(spread.every((n) => n > 40), `both eyes show a picture (${spread.join(' and ')} brightness levels)`);
  check(eyes[0].some((v, i) => v !== eyes[1][i]), 'the eyes differ');
  const ppm = Buffer.concat([Buffer.from('P6 640 320 255\n'), Buffer.from(Array.from({ length: 320 }, (_, y) => eyes.flatMap((p) => Array.from({ length: 320 }, (_, x) => { const i = (y * 320 + x) * 4; return swap ? [p[i + 2], p[i + 1], p[i]] : [p[i], p[i + 1], p[i + 2]]; }).flat())).flat())]);
  writeFileSync(`${out}/web-eyes.ppm`, ppm);
  check(errors.length === 0, `no errors or warnings${errors.length ? ': ' + errors.slice(0, 4).join('\n') : ''}`);

  // Visitors who cannot run it must be told so.
  for (const [what, missing, expected] of [['no WebGPU', true, 'no WebGPU'], ['no graphics adapter', false, 'no graphics card']]) {
    const p = await browser.newPage();
    await p.addInitScript((none) => Object.defineProperty(navigator, 'gpu', { value: none ? undefined : { requestAdapter: async () => null } }), missing);
    await p.goto(url);
    const shown = await p.waitForFunction((t) => { const m = document.getElementById('message'); return !m.hidden && m.textContent.includes(t); }, expected, { timeout: 20000 }).then(() => true, () => false);
    check(shown, `${what}: the page explains it`);
    await p.screenshot({ path: `${out}/${missing ? 'no-webgpu' : 'no-adapter'}.png` });
    await p.close();
  }
} catch (e) { check(false, e.message); for (const m of seen.slice(0, 8)) console.log('    ', m.slice(0, 600)); } finally { await browser.close(); server.kill(); }
process.exit(failed ? 1 : 0);
