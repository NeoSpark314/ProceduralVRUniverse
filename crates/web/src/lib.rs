//! Browser entry points. Everything that touches WebXR lives in web/main.js; this file
//! only receives textures and poses.
#![cfg(target_arch = "wasm32")]
use glam::{DVec3, Quat, Vec3};
use pvu_app::{pilot::Input, routes, Engine, EyePose, Settings};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct App {
    engine: Engine,
    device: wgpu::Device,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

fn input(v: &[f32]) -> Input {
    let d = |i: usize| DVec3::new(v[i] as f64, v[i + 1] as f64, v[i + 2] as f64);
    Input { thrust: d(0), turn: d(3), boost: v[6] > 0.5 }
}
fn err(e: impl std::fmt::Display) -> JsValue {
    JsError::new(&e.to_string()).into()
}

#[wasm_bindgen]
impl App {
    pub async fn create(canvas: web_sys::HtmlCanvasElement, seed: u32, variants: String, samples: u32) -> Result<App, JsValue> {
        console_error_panic_hook::set_once();
        let (width, height) = (canvas.width().max(1), canvas.height().max(1));
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::BROWSER_WEBGPU;
        let instance = wgpu::Instance::new(desc);
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas)).map_err(err)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, compatible_surface: Some(&surface), ..Default::default() })
            .await
            .map_err(err)?;
        let (device, queue) = adapter.request_device(&pvu_render::device_descriptor(&adapter)).await.map_err(err)?;
        let config = surface.get_default_config(&adapter, width, height).ok_or_else(|| err("canvas not supported"))?;
        surface.configure(&device, &config);
        let mut settings = Settings { seed: seed as u64, samples, ..Default::default() };
        let bad = settings.variants.apply(&variants);
        if !bad.is_empty() {
            web_sys::console::warn_1(&format!("unknown variants: {bad:?}").into());
        }
        let engine = Engine::new(&device, &queue, config.format, settings);
        Ok(App { engine, device, surface, config })
    }

    /// Format of the canvas, which XR layers must share.
    pub fn format(&self) -> String {
        match self.config.format {
            wgpu::TextureFormat::Bgra8Unorm => "bgra8unorm",
            wgpu::TextureFormat::Bgra8UnormSrgb => "bgra8unorm-srgb",
            wgpu::TextureFormat::Rgba8UnormSrgb => "rgba8unorm-srgb",
            _ => "rgba8unorm",
        }
        .into()
    }

    /// The browser's own device object, for XRGPUBinding.
    pub fn device(&self) -> JsValue {
        self.device.as_webgpu().map_or(JsValue::NULL, |d| d.clone().into())
    }

    /// Draws one frame to the canvas.
    pub fn frame(&mut self, dt: f64, controls: &[f32], width: u32, height: u32) {
        if (width, height) != (self.config.width, self.config.height) {
            self.config.width = width.max(1);
            self.config.height = height.max(1);
            self.surface.configure(&self.device, &self.config);
        }
        let tex = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            _ => return,
        };
        let view = tex.texture.create_view(&Default::default());
        let size = (self.config.width, self.config.height);
        let eye = EyePose::mono(1.08, size.0 as f32 / size.1 as f32);
        self.engine.frame(dt, &input(controls), size, &[(&view, eye)]);
        self.device.queue().present(tex);
    }

    /// Draws one XR frame. `poses` holds 11 numbers per eye: position (3), rotation (4),
    /// and the tangents left, right, down, up. `layers` is each eye's layer in its texture.
    pub fn frame_xr(&mut self, dt: f64, controls: &[f32], textures: Vec<JsValue>, layers: &[u32], poses: &[f32]) {
        let mut views = Vec::with_capacity(2);
        let mut size = (1, 1);
        for (t, &layer) in textures.into_iter().zip(layers) {
            let t: wgpu::webgpu::GpuTexture = t.unchecked_into();
            let get = |k: &str| js_sys::Reflect::get(&t, &k.into()).ok().and_then(|v| v.as_f64()).unwrap_or(1.0) as u32;
            size = (get("width"), get("height"));
            let desc = wgpu::TextureDescriptor {
                label: Some("xr eye"),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: get("depthOrArrayLayers") },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.config.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            };
            let tex = self.device.create_texture_from_webgpu_handle(t, &desc, None);
            views.push(tex.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            }));
        }
        let eyes: Vec<_> = views
            .iter()
            .zip(poses.chunks_exact(11))
            .map(|(v, p)| {
                let pose = EyePose {
                    position: Vec3::new(p[0], p[1], p[2]),
                    rotation: Quat::from_xyzw(p[3], p[4], p[5], p[6]),
                    tan: [p[7], p[8], p[9], p[10]],
                };
                (v, pose)
            })
            .collect();
        self.engine.frame(dt, &input(controls), size, &eyes);
    }

    /// Starts a recorded flight and clears the measurements. An empty name returns to free flight.
    pub fn play(&mut self, route: &str) -> f64 {
        let r = routes::by_name(route);
        self.engine.play(r.map(|r| r.0));
        self.engine.telemetry.clear();
        r.map_or(0.0, |r| r.1)
    }
    pub fn routes(&self) -> String {
        routes::ALL.map(|r| r.0).join(",")
    }
    pub fn set_variants(&mut self, text: &str) {
        self.engine.renderer.variants.apply(text);
    }
    pub fn results(&self, label: &str) -> String {
        self.engine.telemetry.json(label)
    }
    /// A short status line.
    pub fn status(&self) -> String {
        let (name, alt) = self.engine.whereabouts();
        let speed = self.engine.pilot.velocity.length();
        let km = |m: f64| if m < 2000.0 { format!("{m:.0} m") } else if m < 1e6 { format!("{:.1} km", m / 1e3) } else { format!("{:.2e} km", m / 1e3) };
        let mut s = format!("{name}  {} up  {}/s", km(alt), km(speed));
        if let Some(t) = self.engine.telemetry.last() {
            s += &format!("\ncpu {:.1} + {:.1} ms  patches {}  tris {}k  new {}  late {}", t.stream, t.encode, t.patches, t.triangles / 1000, t.generated, t.late);
            if let Some(g) = self.engine.telemetry.last_gpu() {
                s += &format!("\ngpu {:.1} ms  (gen {:.1}  air {:.1}  eyes {:.1} {:.1})", g.iter().sum::<f32>(), g[0], g[1], g[2], g[3]);
            }
        }
        s
    }
}
