//! The experimental trim preview, `proxy-v1` (docs/DISPLAY_PREVIEW_PLAN.md section 3), labelled
//! "Experimental trim preview". It is our visualisation hypothesis, not Dolby behaviour: no open
//! renderer applies L3 or a trim, and nothing here was fitted to a licensed tool's output.
//!
//! For one variant's shot on one panel, in this order ([`OPERATION_ORDER`], published in
//! `run.json`):
//!
//! 1. The proxy L1 ([`ProxyL1`]): the signed L3 max and avg added to the **written** L1 max and
//!    avg. L3 min is reported, not applied (no curve reads L1 min). A reconstructed code outside
//!    0..=4095, or an order other than min <= avg <= max, is refused.
//! 2. libplacebo's curve set up from the proxy L1 as the open control sets it up from the
//!    written L1, and the same luminance-ratio RGB (`open::displayed_rgb`).
//! 3. The L8 of the panel's exact target index ([`L8_TARGETS`]: 1 for 100 nits, 27 for 600 nits,
//!    as `ExtMetadataBlockLevel8::trim_target_nits` names them). Any other panel gets
//!    [`NO_MATCHING_L8`]: a neighbouring trim is never borrowed and L2 is never applied. An
//!    applied L8 with a non-neutral slope, offset, chroma weight or ms weight is refused.
//! 4. Tone, when power is not 2048: gamma = 4 / (1 + power / 2048) - 2, the inverse of the
//!    look's code mapping (docs/LOOK.md). Displayed Y is normalised between panel black and
//!    panel peak to x; x outside [0, 1] is counted and clipped; Y' = black + x^(1 / (1 + gamma))
//!    (peak - black); RGB is rescaled to Y'.
//! 5. Saturation, when saturation_gain is not 2048: gain = saturation_gain / 2048, and each
//!    channel's difference from Y' is scaled by gain, which keeps Y'. A channel below 0 is
//!    counted and kept: the statistics see the pre-clip values, and only the image writers clip.
//!
//! A neutral code skips its step, so neutral controls leave every value bit-identical.

use dovi_rpu_builder::{L2Trim, L8Trim, L1};

use crate::curves::{Display, Mapping, Metadata};
use crate::preview::convert::LinearFrame;
use crate::preview::inputs::{Crop, L3Signed, Trims};
use crate::preview::open::{displayed_rgb, MappedFrame};
use crate::preview::stats::AT_LIMIT;

pub const FORMULA: &str = "proxy-v1";
pub const LABEL: &str = "Experimental trim preview";
pub const NO_MATCHING_L8: &str = "no matching L8";
/// The status every proxy output states.
pub const HYPOTHESIS: &str = "proxy-v1 is our visualisation hypothesis, not Dolby behaviour";

/// The L8 target display indices proxy-v1 applies, with the panel peak each names.
pub const L8_TARGETS: [(u8, f64); 2] = [(1, 100.0), (27, 600.0)];

/// The code of a neutral trim field.
pub const NEUTRAL: u16 = 2048;

/// The operation order, as `run.json` publishes it.
pub const OPERATION_ORDER: [&str; 7] = [
    "1. proxy L1: written L1 max + signed L3 max and written L1 avg + signed L3 avg, in 12-bit PQ \
     codes; L3 min is reported, not applied; a code outside 0..4095 or an order other than \
     min <= avg <= max (written L1 + L3 for all three) is refused",
    "2. curve: libplacebo 7.387.0's curve set up from the proxy L1 max and avg exactly as the \
     open control is set up from the written L1; Y = 0.2627 R + 0.6780 G + 0.0593 B through it \
     and linear RGB scaled by Yout / Y",
    "3. L8: the trim whose target_display_index is the panel's exact index (1 for 100 nits, 27 \
     for 600 nits); any other panel: no matching L8, so steps 4 and 5 are skipped; a \
     neighbouring trim is never borrowed and L2 is never applied; an applied L8 with a \
     non-neutral slope, offset, chroma_weight or ms_weight is refused",
    "4. tone (power != 2048): gamma = 4 / (1 + power / 2048) - 2; x = (Y - panel black) / \
     (panel peak - panel black), counted and clipped to [0, 1] when outside; \
     Y' = panel black + x^(1 / (1 + gamma)) x (panel peak - panel black); RGB scaled by Y' / Y \
     (Y = 0: every channel Y')",
    "5. saturation (saturation_gain != 2048): gain = saturation_gain / 2048; every channel \
     C' = Y' + gain x (C - Y'); a channel below 0 is counted and kept for the statistics, and \
     clipped to 0 only by the image writers",
    "6. a neutral code (2048) skips its step, so neutral controls leave every value bit-identical",
    "7. the L3 effect is the L3 stage (steps 1 and 2) minus the open control; the L8 effect is \
     the trim preview (steps 1 to 5) minus the L3 stage",
];

/// The panel's exact L8 target index, if proxy-v1 has one.
pub fn l8_index(panel_peak_nits: f64) -> Option<u8> {
    L8_TARGETS
        .iter()
        .find(|&&(_, nits)| nits == panel_peak_nits)
        .map(|&(index, _)| index)
}

/// The written L1 plus the signed L3, as codes; a variant without L3 keeps the written L1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProxyL1 {
    pub min: i32,
    pub avg: i32,
    pub max: i32,
}

impl ProxyL1 {
    pub fn new(written: L1, l3: Option<L3Signed>) -> Self {
        let l3 = l3.unwrap_or(L3Signed {
            min: 0,
            avg: 0,
            max: 0,
        });
        Self {
            min: i32::from(written.min_pq) + l3.min,
            avg: i32::from(written.avg_pq) + l3.avg,
            max: i32::from(written.max_pq) + l3.max,
        }
    }

    /// Why the reconstruction cannot drive a curve, if it cannot. The text has no comma.
    pub fn problem(&self) -> Option<String> {
        for (name, code) in [("min", self.min), ("avg", self.avg), ("max", self.max)] {
            if !(0..=4095).contains(&code) {
                return Some(format!(
                    "L1 {name} + L3 {name} is {code}: not a 12-bit PQ code (0 to 4095)"
                ));
            }
        }
        if !(self.min <= self.avg && self.avg <= self.max) {
            return Some(format!(
                "L1 + L3 is min {} avg {} max {}: an inverted range (needs min <= avg <= max)",
                self.min, self.avg, self.max
            ));
        }
        None
    }

    /// The curve's input: max and avg (min is reported, not applied).
    pub fn metadata(&self) -> Metadata {
        Metadata {
            max_code: f64::from(self.max),
            avg_code: f64::from(self.avg),
        }
    }
}

/// The L8 step on one panel: the applied trim's codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrimStep {
    pub index: u8,
    pub power: u16,
    pub saturation_gain: u16,
}

impl TrimStep {
    /// gamma = 4 / (1 + power / 2048) - 2, the look's mapping inverted (0 at 2048).
    pub fn gamma(&self) -> f64 {
        4.0 / (1.0 + f64::from(self.power) / 2048.0) - 2.0
    }

    /// gain = saturation_gain / 2048 (1 at 2048).
    pub fn gain(&self) -> f64 {
        f64::from(self.saturation_gain) / 2048.0
    }

    pub fn tones(&self) -> bool {
        self.power != NEUTRAL
    }

    pub fn saturates(&self) -> bool {
        self.saturation_gain != NEUTRAL
    }

    /// "L8 index 1" style.
    pub fn label(&self) -> String {
        format!("L8 index {}", self.index)
    }
}

/// One variant's proxy-v1 setting on one shot.
#[derive(Clone, Debug, PartialEq)]
pub struct ProxyShot {
    pub l1: ProxyL1,
    /// Per panel of the run, in `--panels` order: the applied L8, `None` for no matching L8.
    pub steps: Vec<Option<TrimStep>>,
    /// The shot's trim fields this model does not apply.
    pub ignored: Vec<String>,
    /// Why proxy-v1 cannot render the shot. The run refuses it when it selects one of the
    /// shot's frames. The text has no comma.
    pub problem: Option<String>,
}

fn non_neutral(fields: &[(&str, i32)]) -> Vec<String> {
    fields
        .iter()
        .filter(|&&(_, code)| code != i32::from(NEUTRAL))
        .map(|&(name, code)| format!("{name} {code}"))
        .collect()
}

fn l8_fields(trim: &L8Trim) -> [(&'static str, i32); 6] {
    [
        ("slope", i32::from(trim.trim_slope)),
        ("offset", i32::from(trim.trim_offset)),
        ("power", i32::from(trim.trim_power)),
        ("chroma_weight", i32::from(trim.trim_chroma_weight)),
        ("saturation_gain", i32::from(trim.trim_saturation_gain)),
        ("ms_weight", i32::from(trim.ms_weight)),
    ]
}

fn l2_fields(trim: &L2Trim) -> [(&'static str, i32); 6] {
    [
        ("slope", i32::from(trim.trim_slope)),
        ("offset", i32::from(trim.trim_offset)),
        ("power", i32::from(trim.trim_power)),
        ("chroma_weight", i32::from(trim.trim_chroma_weight)),
        ("saturation_gain", i32::from(trim.trim_saturation_gain)),
        ("ms_weight", i32::from(trim.ms_weight)),
    ]
}

fn describe(fields: Vec<String>) -> String {
    if fields.is_empty() {
        "neutral".to_owned()
    } else {
        fields.join(" ")
    }
}

/// The setting of one variant's shot on the run's panels.
pub fn setting(written: L1, trims: &Trims, displays: &[Display]) -> ProxyShot {
    let l1 = ProxyL1::new(written, trims.l3);
    let mut problems: Vec<String> = l1.problem().into_iter().collect();
    let mut applied = Vec::new();
    let steps = displays
        .iter()
        .map(|display| {
            let index = l8_index(display.panel_peak_nits)?;
            let trim = trims
                .l8
                .iter()
                .find(|trim| trim.target_display_index == index)?;
            applied.push(index);
            let fields = l8_fields(trim);
            let unsupported = non_neutral(&[fields[0], fields[1], fields[3], fields[5]]);
            if !unsupported.is_empty() {
                problems.push(format!(
                    "L8 index {index} has a non-neutral {}: proxy-v1 models power and \
                     saturation_gain only",
                    unsupported.join(" and ")
                ));
            }
            Some(TrimStep {
                index,
                power: trim.trim_power,
                saturation_gain: trim.trim_saturation_gain,
            })
        })
        .collect();
    let mut ignored = Vec::new();
    if let Some(l3) = trims.l3 {
        ignored.push(format!("L3 min {:+} (reported, not applied)", l3.min));
    }
    for trim in &trims.l8 {
        let index = trim.target_display_index;
        if applied.contains(&index) {
            continue;
        }
        let reason = match L8_TARGETS.iter().find(|&&(target, _)| target == index) {
            Some((_, nits)) => format!("its {nits}-nit panel is not in --panels"),
            None => "proxy-v1 applies indices 1 and 27 only and never borrows a trim".to_owned(),
        };
        ignored.push(format!(
            "L8 index {index} ({}): {reason}",
            describe(non_neutral(&l8_fields(trim)))
        ));
    }
    for trim in &trims.l2 {
        ignored.push(format!(
            "L2 target {} ({}): L2 is never applied",
            trim.target_max_pq,
            describe(non_neutral(&l2_fields(trim)))
        ));
    }
    ProxyShot {
        l1,
        steps,
        ignored,
        problem: (!problems.is_empty()).then(|| problems.join("; ")),
    }
}

/// One pixel after the L8 step, and its x before the clip (when the tone step ran).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trimmed {
    pub rgb: [f64; 3],
    pub y: f64,
    pub x: Option<f64>,
}

/// Steps 4 and 5 on one displayed pixel (`rgb`, luminance `y`) of `display`.
pub fn trim_pixel(rgb: [f64; 3], y: f64, display: &Display, step: &TrimStep) -> Trimmed {
    let (black, peak) = (display.panel_black_nits, display.panel_peak_nits);
    let mut out = Trimmed { rgb, y, x: None };
    if step.tones() {
        let raw = (y - black) / (peak - black);
        // The open curve's own black and peak come back through libplacebo's f32 PQ a hair off
        // the panel limits. Within the band the statistics count as at black or at peak
        // (`AT_LIMIT`), that rounding reads as x = 0 or 1, not as an excursion.
        let at_limit = (black * (1.0 - AT_LIMIT)..=peak * (1.0 + AT_LIMIT)).contains(&y);
        let x = if at_limit { raw.clamp(0.0, 1.0) } else { raw };
        let lifted = x.clamp(0.0, 1.0).powf(1.0 / (1.0 + step.gamma()));
        let toned = black + lifted * (peak - black);
        out.rgb = if y > 0.0 {
            let scale = toned / y;
            rgb.map(|channel| channel * scale)
        } else {
            [toned; 3]
        };
        out.y = toned;
        out.x = Some(x);
    }
    if step.saturates() {
        let gain = step.gain();
        let toned = out.y;
        out.rgb = out.rgb.map(|channel| toned + gain * (channel - toned));
    }
    out
}

/// Boundary excursions over the active pixels, before any clip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Excursions {
    /// Pixels whose x lay outside [0, 1] before the clip.
    pub x_outside: u64,
    /// The lowest and highest x before the clip; `None` when no tone step ran.
    pub x_range: Option<(f64, f64)>,
    /// Pixels with a channel below 0 after the saturation step (kept unclipped).
    pub negative: u64,
    /// The lowest channel after the saturation step, nits; `None` when none ran.
    pub channel_min: Option<f64>,
}

fn widen(range: Option<(f64, f64)>, low: f64, high: f64) -> (f64, f64) {
    range.map_or((low, high), |(min, max)| (min.min(low), max.max(high)))
}

impl Excursions {
    fn add(&mut self, trimmed: &Trimmed, step: &TrimStep) {
        if let Some(x) = trimmed.x {
            self.x_outside += u64::from(!(0.0..=1.0).contains(&x));
            self.x_range = Some(widen(self.x_range, x, x));
        }
        if step.saturates() {
            let low = trimmed.rgb.iter().copied().fold(f64::INFINITY, f64::min);
            self.negative += u64::from(low < 0.0);
            self.channel_min = Some(self.channel_min.map_or(low, |min| min.min(low)));
        }
    }

    /// Adds another frame's excursions.
    pub fn merge(&mut self, other: &Self) {
        self.x_outside += other.x_outside;
        self.negative += other.negative;
        if let Some((low, high)) = other.x_range {
            self.x_range = Some(widen(self.x_range, low, high));
        }
        if let Some(low) = other.channel_min {
            self.channel_min = Some(self.channel_min.map_or(low, |min| min.min(low)));
        }
    }
}

/// The curves of one variant's shot on one panel.
pub struct Stages<'a> {
    /// The open control's curve, from the written L1.
    pub open: &'a Mapping,
    /// The curve from the proxy L1; `None` when it equals the written L1, so the L3 stage is the
    /// open stage.
    pub l3: Option<&'a Mapping>,
    pub step: Option<TrimStep>,
}

/// What a sample frame keeps of each stage, beyond the active statistics.
#[derive(Clone, Copy, Debug, Default)]
pub struct Keep {
    pub open_rgb: bool,
    pub y: bool,
    pub full_rgb: bool,
}

/// One frame through the open control, the L3 stage and the whole trim preview.
#[derive(Debug)]
pub struct StagedFrame {
    pub open: MappedFrame,
    pub l3: MappedFrame,
    pub full: MappedFrame,
    pub excursions: Excursions,
}

/// Maps every pixel through the three stages.
pub fn map_staged(
    frame: &LinearFrame,
    crop: &Crop,
    stages: &Stages<'_>,
    display: &Display,
    keep: Keep,
) -> StagedFrame {
    let peak = display.panel_peak_nits;
    let (active, all) = (crop.pixels(), frame.rgb.len());
    let mut staged = StagedFrame {
        open: MappedFrame::with_capacity(active, all, keep.open_rgb, keep.y),
        l3: MappedFrame::with_capacity(active, all, false, keep.y),
        full: MappedFrame::with_capacity(active, all, keep.full_rgb, keep.y),
        excursions: Excursions::default(),
    };
    for (index, &source) in frame.rgb.iter().enumerate() {
        let inside = crop.contains(index % frame.width, index / frame.width);
        let (open_rgb, open_y) = displayed_rgb(stages.open, source);
        let (l3_rgb, l3_y) = match stages.l3 {
            Some(mapping) => displayed_rgb(mapping, source),
            None => (open_rgb, open_y),
        };
        let (rgb, y) = match &stages.step {
            Some(step) => {
                let trimmed = trim_pixel(l3_rgb, l3_y, display, step);
                if inside {
                    staged.excursions.add(&trimmed, step);
                }
                (trimmed.rgb, trimmed.y)
            }
            None => (l3_rgb, l3_y),
        };
        staged.open.push(inside, open_rgb, open_y, peak);
        staged.l3.push(inside, l3_rgb, l3_y, peak);
        staged.full.push(inside, rgb, y, peak);
    }
    staged
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
