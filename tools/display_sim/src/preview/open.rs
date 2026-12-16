//! The open-curve control (docs/DISPLAY_PREVIEW_PLAN.md section 2): "Open curve · L1 only".
//!
//! Linear luminance `Y = 0.2627 R + 0.6780 G + 0.0593 B` (BT.2020) goes to PQ with the f64
//! inverse EOTF and through libplacebo 7.387.0's curve (`curves::Mapping`), set up as
//! display_sim sets it up from the written L1 max and avg, the source black, the panel black and
//! the panel peak; linear RGB is then scaled by `Yout / Y`. `Y = 0` maps to neutral display
//! black, the curve's output at PQ 0, on all three channels. The conversion never produces a
//! negative channel (`convert` clamps R'G'B' to [0, 1]), so no channel turns negative here
//! either; a saturated colour can carry one channel above the panel peak, which [`map_frame`]
//! counts. This is our colour reconstruction around a scalar curve: a full libplacebo render
//! can differ in exposure (its dynamic target is not modelled) and gamut mapping.

use crate::curves::{Display, Mapping};
use crate::preview::convert::{luminance, pq_inverse, LinearFrame};
use crate::preview::inputs::Crop;
use crate::preview::sdr;

/// Displayed luminance of source luminance `y` (nits): the scalar path that display_sim's
/// histogram bins take (`sim::Response`), from nits instead of a bin.
pub fn displayed_luminance(mapping: &Mapping, y: f64) -> f64 {
    let x = if y > 0.0 { pq_inverse(y) } else { 0.0 };
    mapping.displayed_nits(x)
}

/// Displayed linear RGB of source linear RGB, and its displayed luminance.
pub fn displayed_rgb(mapping: &Mapping, rgb: [f64; 3]) -> ([f64; 3], f64) {
    let y = luminance(rgb);
    let out = displayed_luminance(mapping, y);
    if y > 0.0 {
        let scale = out / y;
        (rgb.map(|channel| channel * scale), out)
    } else {
        ([out; 3], out)
    }
}

/// One variant on one panel for one frame, before any SDR encoding.
#[derive(Clone, Debug, Default)]
pub struct MappedFrame {
    /// Displayed luminance of the active pixels, row-major.
    pub active_y: Vec<f64>,
    /// Active pixels with a displayed channel above the panel peak.
    pub over_peak: u64,
    /// Active pixels the SDR sheet transform clips (a BT.709 channel outside 0..1).
    pub sdr_clipped: u64,
    /// Sum over the active pixels of their chroma, max(R, G, B) - min(R, G, B) in nits.
    pub chroma_sum: f64,
    /// Every pixel's displayed RGB and luminance, kept for target frames and sheets.
    pub rgb: Option<Vec<[f64; 3]>>,
    pub y: Option<Vec<f64>>,
}

impl MappedFrame {
    /// Room for `active` active pixels and, when kept, `all` pixels' RGB or luminance.
    pub fn with_capacity(active: usize, all: usize, keep_rgb: bool, keep_y: bool) -> Self {
        Self {
            active_y: Vec::with_capacity(active),
            rgb: keep_rgb.then(|| Vec::with_capacity(all)),
            y: keep_y.then(|| Vec::with_capacity(all)),
            ..Self::default()
        }
    }

    /// The next pixel in row-major order; `active`: inside the crop.
    pub fn push(&mut self, active: bool, rgb: [f64; 3], y: f64, peak: f64) {
        if active {
            self.active_y.push(y);
            let high = rgb[0].max(rgb[1]).max(rgb[2]);
            let low = rgb[0].min(rgb[1]).min(rgb[2]);
            self.chroma_sum += high - low;
            if rgb
                .iter()
                .any(|&channel| channel > peak * (1.0 + sdr::CLIP_TOLERANCE))
            {
                self.over_peak += 1;
            }
            if sdr::to_sdr(rgb, peak).1 {
                self.sdr_clipped += 1;
            }
        }
        if let Some(all_rgb) = self.rgb.as_mut() {
            all_rgb.push(rgb);
        }
        if let Some(all_y) = self.y.as_mut() {
            all_y.push(y);
        }
    }
}

/// Maps a frame through one curve setting; `keep` keeps the full-frame pixels.
pub fn map_frame(
    frame: &LinearFrame,
    crop: &Crop,
    mapping: &Mapping,
    display: &Display,
    keep: bool,
) -> MappedFrame {
    let peak = display.panel_peak_nits;
    let mut mapped = MappedFrame::with_capacity(crop.pixels(), frame.rgb.len(), keep, keep);
    for (index, &source) in frame.rgb.iter().enumerate() {
        let (rgb, y) = displayed_rgb(mapping, source);
        let active = crop.contains(index % frame.width, index / frame.width);
        mapped.push(active, rgb, y, peak);
    }
    mapped
}

#[cfg(test)]
#[path = "open_tests.rs"]
mod tests;
