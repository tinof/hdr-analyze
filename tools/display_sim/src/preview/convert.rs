//! Our conversion of decoded 10-bit 4:2:0 YCbCr to linear BT.2020 RGB in nits, in f64
//! (docs/DISPLAY_PREVIEW_PLAN.md, "Build decisions", decoder). Every choice is fixed, and
//! `report::decode_assumptions` records it in `run.json`:
//!
//! - limited range: `Y' = (Y - 64) / 876`, `Cb = (Cb - 512) / 896`, `Cr = (Cr - 512) / 896`;
//! - chroma upsampled bilinearly for left siting (type 0, the HEVC default, which an
//!   unspecified location also means): co-sited with the even luma columns, midway between luma
//!   rows `2j` and `2j + 1`; samples beyond the edge repeat the edge;
//! - the BT.2020 non-constant-luminance matrix, Kr 0.2627, Kb 0.0593;
//! - R', G' and B' outside [0, 1] are counted, then clamped before the SMPTE ST 2084 EOTF, which
//!   has no value outside [0, 1]. Linear channels therefore lie in [0, 10000] nits and are never
//!   negative.
//!
//! Code values outside the nominal range (luma 64..=940, chroma 64..=960) are counted over the
//! whole frame before any clipping; the range expansion itself does not clip them.

/// BT.2020 luma coefficients (ITU-R BT.2020, non-constant luminance).
pub const KR: f64 = 0.2627;
pub const KB: f64 = 0.0593;
pub const KG: f64 = 1.0 - KR - KB;

/// SMPTE ST 2084 constants.
const M1: f64 = 2610.0 / 16384.0;
const M2: f64 = 2523.0 / 4096.0 * 128.0;
const C1: f64 = 3424.0 / 4096.0;
const C2: f64 = 2413.0 / 4096.0 * 32.0;
const C3: f64 = 2392.0 / 4096.0 * 32.0;
pub const PQ_PEAK_NITS: f64 = 10_000.0;

/// The ST 2084 EOTF: nonlinear `e` (clamped to [0, 1]) to nits.
pub fn pq_eotf(e: f64) -> f64 {
    let p = e.clamp(0.0, 1.0).powf(1.0 / M2);
    PQ_PEAK_NITS * ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1)
}

/// The inverse ST 2084 EOTF: nits (clamped to [0, 10000]) to nonlinear [0, 1].
pub fn pq_inverse(nits: f64) -> f64 {
    let y = (nits / PQ_PEAK_NITS).clamp(0.0, 1.0).powf(M1);
    ((C1 + C2 * y) / (1.0 + C3 * y)).powf(M2)
}

/// Linear BT.2020 luminance of linear RGB.
pub fn luminance(rgb: [f64; 3]) -> f64 {
    KR * rgb[0] + KG * rgb[1] + KB * rgb[2]
}

/// Nonlinear R'G'B' of limited-range-expanded `Y'`, `Cb`, `Cr`.
pub fn rgb_prime(y: f64, cb: f64, cr: f64) -> [f64; 3] {
    let r = y + 2.0 * (1.0 - KR) * cr;
    let b = y + 2.0 * (1.0 - KB) * cb;
    let g = (y - KR * r - KB * b) / KG;
    [r, g, b]
}

/// The planes of one decoded frame, packed without padding: luma `width x height`, each chroma
/// plane `ceil(width / 2) x ceil(height / 2)`, 10-bit codes.
#[derive(Clone, Copy, Debug)]
pub struct Planes<'a> {
    pub width: usize,
    pub height: usize,
    pub y: &'a [u16],
    pub cb: &'a [u16],
    pub cr: &'a [u16],
}

impl Planes<'_> {
    pub fn chroma_width(&self) -> usize {
        self.width.div_ceil(2)
    }

    pub fn chroma_height(&self) -> usize {
        self.height.div_ceil(2)
    }
}

/// Samples outside the domain of the conversion, counted before any clipping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DomainCounts {
    /// Luma samples outside 64..=940.
    pub luma_codes: u64,
    /// Chroma samples outside 64..=960, Cb and Cr counted apart.
    pub chroma_codes: u64,
    /// Pixels with R', G' or B' outside [0, 1] (clamped before the EOTF).
    pub rgb: u64,
}

impl DomainCounts {
    pub fn add(&mut self, other: &Self) {
        self.luma_codes += other.luma_codes;
        self.chroma_codes += other.chroma_codes;
        self.rgb += other.rgb;
    }
}

/// One frame in linear BT.2020 RGB, nits, row-major.
#[derive(Clone, Debug)]
pub struct LinearFrame {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<[f64; 3]>,
    pub counts: DomainCounts,
}

/// The two chroma samples, with their weights, that interpolate luma position `pos` along one
/// axis of `len` chroma samples. `centred`: chroma sample `j` lies midway between luma
/// positions `2j` and `2j + 1` (vertical, left siting); otherwise it is co-sited with `2j`
/// (horizontal). Indices beyond the edge repeat the edge.
pub fn chroma_taps(pos: usize, len: usize, centred: bool) -> [(usize, f64); 2] {
    let last = len - 1;
    let j = (pos / 2).min(last);
    match (centred, pos % 2) {
        (false, 0) => [(j, 1.0), (j, 0.0)],
        (false, _) => [(j, 0.5), ((j + 1).min(last), 0.5)],
        (true, 0) => [(j, 0.75), (j.saturating_sub(1), 0.25)],
        (true, _) => [(j, 0.75), ((j + 1).min(last), 0.25)],
    }
}

/// Bilinear left-sited upsampling of one chroma plane (codes) to luma position `(x, y)`.
fn upsample(plane: &[u16], width: usize, height: usize, x: usize, y: usize) -> f64 {
    let columns = chroma_taps(x, width, false);
    let rows = chroma_taps(y, height, true);
    let at = |cx: usize, cy: usize| f64::from(plane[cy * width + cx]);
    let row = |cy: usize| columns[0].1 * at(columns[0].0, cy) + columns[1].1 * at(columns[1].0, cy);
    rows[0].1 * row(rows[0].0) + rows[1].1 * row(rows[1].0)
}

fn count_codes(codes: &[u16], max: u16) -> u64 {
    codes
        .iter()
        .filter(|&&code| !(64..=max).contains(&code))
        .count() as u64
}

/// The frame in linear BT.2020 RGB nits, with its out-of-domain counts.
pub fn to_linear(planes: &Planes<'_>) -> LinearFrame {
    let (width, height) = (planes.width, planes.height);
    let (chroma_width, chroma_height) = (planes.chroma_width(), planes.chroma_height());
    let mut counts = DomainCounts {
        luma_codes: count_codes(planes.y, 940),
        chroma_codes: count_codes(planes.cb, 960) + count_codes(planes.cr, 960),
        rgb: 0,
    };
    let mut rgb = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let luma = (f64::from(planes.y[y * width + x]) - 64.0) / 876.0;
            let cb = (upsample(planes.cb, chroma_width, chroma_height, x, y) - 512.0) / 896.0;
            let cr = (upsample(planes.cr, chroma_width, chroma_height, x, y) - 512.0) / 896.0;
            let prime = rgb_prime(luma, cb, cr);
            if prime.iter().any(|value| !(0.0..=1.0).contains(value)) {
                counts.rgb += 1;
            }
            rgb.push(prime.map(pq_eotf));
        }
    }
    LinearFrame {
        width,
        height,
        rgb,
        counts,
    }
}

#[cfg(test)]
#[path = "convert_tests.rs"]
mod tests;
