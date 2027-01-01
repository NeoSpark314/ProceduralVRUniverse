//! Per-frame measurements and their summary. Worst frames matter more than averages.

#[derive(Clone, Copy, Default, Debug)]
pub struct Sample {
    /// Simulated or displayed frame length, ms.
    pub dt: f32,
    /// CPU: flight, selection and streaming, ms.
    pub stream: f32,
    /// CPU: uploads and command recording, ms.
    pub encode: f32,
    pub gpu: Option<[f32; 4]>,
    pub patches: u32,
    pub triangles: u32,
    pub draw_calls: u32,
    pub generated: u32,
    pub late: u32,
    pub resident: u32,
}

#[derive(Default)]
pub struct Telemetry {
    samples: Vec<Sample>,
    next: usize,
    total: u64,
}
const KEEP: usize = 8192;

#[derive(Clone, Copy, Debug, Default)]
pub struct Spread {
    pub median: f32,
    pub p99: f32,
    pub max: f32,
}
fn spread(mut v: Vec<f32>) -> Spread {
    if v.is_empty() {
        return Spread::default();
    }
    v.sort_unstable_by(f32::total_cmp);
    let at = |q: f32| v[((v.len() - 1) as f32 * q).round() as usize];
    Spread { median: at(0.5), p99: at(0.99), max: at(1.0) }
}

impl Telemetry {
    pub fn push(&mut self, s: Sample) {
        if self.samples.len() < KEEP {
            self.samples.push(s);
        } else {
            self.samples[self.next] = s;
        }
        self.next = (self.next + 1) % KEEP;
        self.total += 1;
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn last(&self) -> Option<&Sample> {
        if self.samples.is_empty() { None } else { Some(&self.samples[(self.next + KEEP - 1) % KEEP.min(self.samples.len().max(1))]) }
    }
    pub fn spread(&self, f: impl Fn(&Sample) -> f32) -> Spread {
        spread(self.samples.iter().map(f).collect())
    }

    /// One JSON object, for the experiment log and for comparisons between runs.
    pub fn json(&self, label: &str) -> String {
        let mut out = format!("{{\"label\":\"{label}\",\"frames\":{}", self.samples.len());
        let mut add = |k: &str, s: Spread| out += &format!(",\"{k}\":{{\"median\":{:.3},\"p99\":{:.3},\"max\":{:.3}}}", s.median, s.p99, s.max);
        add("frame_ms", self.spread(|s| s.dt));
        add("stream_ms", self.spread(|s| s.stream));
        add("encode_ms", self.spread(|s| s.encode));
        if self.samples.iter().any(|s| s.gpu.is_some()) {
            for (i, name) in pvu_render::STAGES.iter().enumerate() {
                add(&format!("gpu_{}_ms", name.replace(' ', "_")), self.spread(|s| s.gpu.map_or(0.0, |g| g[i])));
            }
        }
        add("patches", self.spread(|s| s.patches as f32));
        add("triangles", self.spread(|s| s.triangles as f32));
        add("draw_calls", self.spread(|s| s.draw_calls as f32));
        add("generated", self.spread(|s| s.generated as f32));
        add("late", self.spread(|s| s.late as f32));
        add("resident", self.spread(|s| s.resident as f32));
        out + "}"
    }
}
