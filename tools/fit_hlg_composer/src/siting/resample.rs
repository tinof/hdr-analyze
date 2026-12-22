//! Chroma upsampling and spec luma down-sampling helpers for 4:2:0 Profile 8.4 frames.

use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Upsample {
    /// The chroma sample replicated over its 2×2 quad (what the analyzer does).
    Nearest,
    /// Bilinear, chroma location type 0: co-sited horizontally, between the two rows vertically.
    Left,
    /// Bilinear, chroma location type 2: co-sited horizontally and vertically.
    TopLeft,
}

/// The two chroma samples and weights that interpolate luma position `pos` along one axis.
/// `centred` places chroma sample `j` between luma positions `2j` and `2j + 1`; otherwise it is
/// co-sited with `2j`. Edges replicate.
pub fn taps(pos: usize, len: usize, centred: bool) -> [(usize, f32); 2] {
    let j = pos / 2;
    let last = len - 1;
    match (centred, pos % 2) {
        (false, 0) => [(j, 1.0), (j, 0.0)],
        (false, _) => [(j, 0.5), ((j + 1).min(last), 0.5)],
        (true, 0) => [(j, 0.75), (j.saturating_sub(1), 0.25)],
        (true, _) => [(j, 0.75), ((j + 1).min(last), 0.25)],
    }
}

/// One plane at chroma resolution, `width_c` samples per row.
pub(super) struct Plane<'a, T> {
    pub(super) data: &'a [T],
    pub(super) width_c: usize,
    pub(super) height_c: usize,
}

impl<'a, T: Copy + Into<f32>> Plane<'a, T> {
    pub(super) fn new(data: &'a [T], width_c: usize, height_c: usize) -> Self {
        Self {
            data,
            width_c,
            height_c,
        }
    }

    pub(super) fn sample(&self, mode: Upsample, x: usize, y: usize) -> f32 {
        let at = |cx: usize, cy: usize| -> f32 { self.data[cy * self.width_c + cx].into() };
        if mode == Upsample::Nearest {
            return at(x / 2, y / 2);
        }
        let columns = taps(x, self.width_c, false);
        let rows = taps(y, self.height_c, mode == Upsample::Left);
        let row =
            |cy: usize| columns[0].1 * at(columns[0].0, cy) + columns[1].1 * at(columns[1].0, cy);
        rows[0].1 * row(rows[0].0) + rows[1].1 * row(rows[1].0)
    }
}

/// The spec's luma down-sampling for the MMR (§5.4.2.3.3): `[1 2 1]` horizontally around the
/// co-sited column, the mean of the two rows vertically, integer rounding as specified.
pub fn downsample_luma(luma: &[u16], width: usize, height: usize) -> Vec<u16> {
    let (width_c, height_c) = (width / 2, height / 2);
    let at = |x: isize, y: usize| -> u32 {
        let x = x.clamp(0, width as isize - 1) as usize;
        u32::from(luma[y.min(height - 1) * width + x])
    };
    (0..height_c)
        .into_par_iter()
        .flat_map_iter(|j| {
            (0..width_c).map(move |i| {
                let x = 2 * i as isize;
                let row = |y: usize| (at(x - 1, y) + 2 * at(x, y) + at(x + 1, y) + 2) >> 2;
                ((row(2 * j) + row(2 * j + 1) + 1) >> 1) as u16
            })
        })
        .collect()
}
