//! How visible is the difference between two pictures of the same view?
//!
//! A deliberately small model of contrast sensitivity: the signed difference is averaged over squares from
//! two pixels to about ten degrees, divided by the local brightness, and compared with the contrast a
//! person can just see at that size. 1 means just visible. It is meant for ranking and for comparing
//! builds; docs/CONTINUITY.md says how it was checked.

/// Contrast that is just visible on a large even area.
const THRESHOLD: f32 = 0.01;
/// Below this size in degrees, smaller spots need more contrast.
const SPOT: f32 = 1.0;
/// Share of the local texture contrast that a change can hide behind.
const MASKING: f32 = 0.1;
/// Light that reaches the eye from a black pixel, relative to white.
const BLACK: f32 = 0.005;
/// Weight of red-green and blue-yellow changes against brightness.
const COLOUR: [f32; 2] = [0.5, 0.15];

/// Visibility per square, for each square size. Maps of equal shape can be compared one by one.
#[derive(Clone)]
pub struct Map {
    levels: Vec<(usize, usize)>,
    pub v: Vec<f32>,
}

/// A square of the picture, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: usize,
    pub y: usize,
    pub size: usize,
}

impl Map {
    /// Edge length of square `i` in pixels.
    pub fn size(&self, mut i: usize) -> usize {
        for (l, &(w, h)) in self.levels.iter().enumerate() {
            if i < w * h {
                return 2 << l;
            }
            i -= w * h;
        }
        unreachable!("index outside the map")
    }
    pub fn spot(&self, mut i: usize) -> Spot {
        for (l, &(w, h)) in self.levels.iter().enumerate() {
            if i < w * h {
                let l = l + 1;
                return Spot { x: (i % w) << l, y: (i / w) << l, size: 1 << l };
            }
            i -= w * h;
        }
        unreachable!("index outside the map")
    }
    /// Visibility of one square; it must be one of this map's.
    pub fn at(&self, s: Spot) -> f32 {
        let l = s.size.trailing_zeros() as usize - 1;
        let first: usize = self.levels[..l].iter().map(|(w, h)| w * h).sum();
        self.v[first + (s.y / s.size) * self.levels[l].0 + s.x / s.size]
    }
    #[cfg(test)]
    pub fn worst(&self) -> (usize, f32) {
        self.v.iter().copied().enumerate().fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a })
    }
}

fn linear() -> &'static [f32; 256] {
    static T: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        std::array::from_fn(|i| {
            let c = i as f32 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        })
    })
}

/// Light of an sRGB picture, linear RGB.
pub fn light(rgba: &[u8]) -> Vec<[f32; 3]> {
    let t = linear();
    rgba.chunks_exact(4).map(|p| [0, 1, 2].map(|k| t[p[k] as usize])).collect()
}
pub fn luma(p: [f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

/// Averages 2 x 2 squares; an odd last row or column is dropped.
fn halve<const N: usize>(v: &[[f32; N]], w: usize, h: usize) -> Vec<[f32; N]> {
    let (w2, h2) = (w / 2, h / 2);
    let mut out = Vec::with_capacity(w2 * h2);
    for y in 0..h2 {
        for x in 0..w2 {
            let i = y * 2 * w + x * 2;
            out.push(std::array::from_fn(|k| (v[i][k] + v[i + 1][k] + v[i + w][k] + v[i + w + 1][k]) * 0.25));
        }
    }
    out
}

/// Takes lone flashing pixels out of the difference. They are aliasing or hairline gaps, not pops, and would drown them.
fn drop_specks(v: &mut [[f32; 5]], w: usize, h: usize) {
    let strong = |d: &[f32; 5]| d[0].abs() > 0.1 * (d[3] + BLACK);
    let mut found = Vec::new();
    for i in (0..v.len()).filter(|i| strong(&v[*i])) {
        let (x, y, d) = (i % w, i / w, v[i][0]);
        let like = (y.max(1) - 1..(y + 2).min(h)).flat_map(|b| (x.max(1) - 1..(x + 2).min(w)).map(move |a| b * w + a)).filter(|j| v[*j][0] * d.signum() > d.abs() * 0.3).count();
        // The pixel itself and at most one neighbour.
        if like <= 2 {
            found.push(i);
        }
    }
    for i in found {
        v[i][..3].fill(0.0);
    }
}

/// Visibility of the change from `a` to `b`.
/// `degrees`: size of one pixel.
pub fn compare(a: &[[f32; 3]], b: &[[f32; 3]], (mut w, mut h): (usize, usize), degrees: f32) -> Map {
    // Difference in brightness and two colour directions, then brightness and its square.
    let mut v: Vec<[f32; 5]> = a
        .iter()
        .zip(b)
        .map(|(a, b)| {
            let (ya, yb) = (luma(*a), luma(*b));
            let y = (ya + yb) * 0.5;
            [yb - ya, (b[0] - b[1]) - (a[0] - a[1]), (b[2] - yb) - (a[2] - ya), y, y * y]
        })
        .collect();
    drop_specks(&mut v, w, h);
    // A single pixel of an edge flips with the smallest change, so the smallest square is 2 x 2.
    v = halve(&v, w, h);
    (w, h) = (w / 2, h / 2);
    let (mut levels, mut out, mut size) = (Vec::new(), Vec::new(), degrees * 2.0);
    while w > 0 && h > 0 && size < 12.0 {
        let need = THRESHOLD * (1.0 + (SPOT / size).powi(2)).sqrt();
        levels.push((w, h));
        out.extend(v.iter().map(|d| {
            let y = d[3] + BLACK;
            let change = d[0].abs().max(d[1].abs() * COLOUR[0]).max(d[2].abs() * COLOUR[1]) / y;
            let texture = (d[4] - d[3] * d[3]).max(0.0).sqrt() / y;
            change / need.hypot(texture * MASKING)
        }));
        v = halve(&v, w, h);
        (w, h, size) = (w / 2, h / 2, size * 2.0);
    }
    Map { levels, v: out }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: usize = 128;

    fn grey(f: impl Fn(usize, usize) -> f32) -> Vec<[f32; 3]> {
        (0..W * W).map(|i| [f(i % W, i / W); 3]).collect()
    }
    fn worst(a: &[[f32; 3]], b: &[[f32; 3]]) -> (Spot, f32) {
        let m = compare(a, b, (W, W), 0.15);
        let (i, v) = m.worst();
        (m.spot(i), v)
    }
    fn square(at: usize, size: usize, contrast: f32) -> impl Fn(usize, usize) -> f32 {
        move |x, y| if (at..at + size).contains(&x) && (at..at + size).contains(&y) { 0.3 * (1.0 + contrast) } else { 0.3 }
    }

    #[test]
    fn finds_a_planted_change_where_it_is() {
        let (s, v) = worst(&grey(|_, _| 0.3), &grey(square(64, 16, 0.1)));
        assert!(v > 3.0, "{v}");
        assert_eq!(compare(&grey(|_, _| 0.3), &grey(square(64, 16, 0.1)), (W, W), 0.15).at(s), v);
        assert!(s.x >= 64 && s.y >= 64 && s.x + s.size <= 80, "{s:?}");
    }

    #[test]
    fn bigger_and_stronger_is_more_visible_and_texture_hides() {
        let flat = grey(|_, _| 0.3);
        let small = worst(&flat, &grey(square(64, 2, 0.1))).1;
        let big = worst(&flat, &grey(square(64, 16, 0.1))).1;
        let strong = worst(&flat, &grey(square(64, 16, 0.3))).1;
        assert!(small < big && big < strong, "{small} {big} {strong}");
        let rough = |x: usize, y: usize| if (x + y) % 2 == 0 { 0.5 } else { 1.5 };
        let hidden = worst(&grey(rough), &grey(|x, y| rough(x, y) * square(64, 16, 0.1)(x, y) / 0.3)).1;
        assert!(hidden < big * 0.5, "{hidden} {big}");
    }

    #[test]
    fn a_lone_pixel_is_a_speck_not_a_pop() {
        let m = compare(&grey(|_, _| 0.3), &grey(square(64, 1, 2.0)), (W, W), 0.15);
        assert_eq!(m.worst().1, 0.0);
    }

    #[test]
    fn equal_pictures_show_nothing() {
        let a = grey(|x, y| ((x * 7 + y * 13) % 17) as f32 / 17.0);
        assert_eq!(worst(&a, &a).1, 0.0);
    }
}
