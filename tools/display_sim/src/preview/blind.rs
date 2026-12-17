//! The blind export (docs/DISPLAY_PREVIEW_PLAN.md section 4, last bullet), for `--mode proxy`
//! or `both` with `--blind`.
//!
//! The trim preview of every variant goes into the viewer folder `blind/viewer/` under a letter
//! drawn at random for the run: sheets with the tiles in letter order, the 16-bit target frames
//! under `frames/<panel>/<letter>/`, a static `index.html` that keeps the model, the mode and
//! its limitations visible, and a `responses.csv` template to fill before the key is opened.
//! The key (`blind/key.json`, with the seed) and everything that names a look (the package's
//! own `index.html`, `run.json`, the CSV tables and the identified images) stay outside the
//! viewer folder.
//!
//! The letters are a Fisher-Yates shuffle driven by SplitMix64 from `--blind-seed`, or from a
//! random seed when none is given; the key records the seed, so a run is repeatable.

use std::collections::hash_map::RandomState;
use std::fmt::Write as _;
use std::hash::BuildHasher;

use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};

use crate::preview::html::escape;
use crate::preview::output::Output;
use crate::preview::render::{panel_name, stream_name, Model, RunState};
use crate::preview::{proxy, Plan, CAVEAT};

/// The viewer folder, inside the output directory.
pub const VIEWER: &str = "blind/viewer";
/// The key, outside the viewer folder.
pub const KEY: &str = "blind/key.json";
pub const KEY_FORMAT: &str = "hdr-analyze.display-preview-blind-key";
pub const KEY_VERSION: u64 = 1;
pub const RESPONSES: &str = "blind/viewer/responses.csv";
pub const RESPONSES_HEADER: [&str; 9] = [
    "stream_frame",
    "pts",
    "panel_nits",
    "preferred",
    "ties",
    "timestamp",
    "region",
    "observed_difference",
    "confidence",
];

/// SplitMix64 (Sebastiano Vigna's `splitmix64.c`).
#[derive(Clone, Debug)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n` from one draw: the high 64 bits of `draw x n`.
    pub fn below(&mut self, n: usize) -> usize {
        ((u128::from(self.next_u64()) * n as u128) >> 64) as usize
    }
}

/// The letters of one run: `order[k]` is the variant shown as letter `k` (A, B, ...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Letters {
    pub seed: u64,
    pub order: Vec<usize>,
}

/// A seed for a run without `--blind-seed`, from the standard library's per-process random
/// hasher keys.
pub fn random_seed() -> u64 {
    RandomState::new().hash_one(std::process::id())
}

/// Fisher-Yates over `0..n`: for `i` from `n - 1` down to 1, swap `i` with a draw in `0..=i`.
pub fn shuffle(seed: u64, n: usize) -> Vec<usize> {
    let mut rng = SplitMix64::new(seed);
    let mut order: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        let j = rng.below(i + 1);
        order.swap(i, j);
    }
    order
}

impl Letters {
    pub fn new(seed: Option<u64>, variants: usize) -> Result<Self> {
        ensure!(
            variants <= 26,
            "--blind names variants by the letters A to Z, so it takes at most 26, not {variants}"
        );
        let seed = seed.unwrap_or_else(random_seed);
        Ok(Self {
            seed,
            order: shuffle(seed, variants),
        })
    }

    pub fn letter(k: usize) -> char {
        char::from(b'A' + k as u8)
    }

    /// Write in viewer order so file and directory timestamps cannot disclose input order.
    pub(super) fn write_targets(
        &self,
        peak: f64,
        stream: u64,
        mut write: impl FnMut(String, usize) -> Result<()>,
    ) -> Result<()> {
        for (index, &variant) in self.order.iter().enumerate() {
            write(target_path(peak, Self::letter(index), stream), variant)?;
        }
        Ok(())
    }

    /// The letter of variant `variant`.
    pub fn of(&self, variant: usize) -> char {
        let k = self
            .order
            .iter()
            .position(|&shown| shown == variant)
            .expect("every variant has a letter");
        Self::letter(k)
    }
}

pub fn sheet_path(peak: f64, stream: u64) -> String {
    format!(
        "{VIEWER}/sheets/{}/{}.png",
        panel_name(peak),
        stream_name(stream)
    )
}

pub fn target_path(peak: f64, letter: char, stream: u64) -> String {
    format!(
        "{VIEWER}/frames/{}/{letter}/{}.png",
        panel_name(peak),
        stream_name(stream)
    )
}

/// A path inside the viewer folder, relative to it.
fn inside(path: &str) -> &str {
    path.strip_prefix(VIEWER)
        .and_then(|rest| rest.strip_prefix('/'))
        .expect("a viewer path")
}

/// The template: one row per sample frame and panel, the answers empty.
pub fn responses(plan: &Plan, state: &RunState) -> String {
    let mut text = RESPONSES_HEADER.join(",") + "\n";
    for sample in &state.samples {
        for display in &plan.displays {
            let blanks = ",".repeat(RESPONSES_HEADER.len() - 3);
            let _ = writeln!(
                text,
                "{},{},{}{blanks}",
                sample.frame.stream, sample.frame.pts, display.panel_peak_nits
            );
        }
    }
    text
}

/// `blind/key.json`: each letter's variant, look and manifest, and the seed.
pub fn key(plan: &Plan, letters: &Letters) -> Value {
    let entries: Vec<Value> = letters
        .order
        .iter()
        .enumerate()
        .map(|(k, &variant)| {
            let entry = &plan.variants[variant];
            json!({
                "letter": Letters::letter(k).to_string(),
                "variant": entry.label,
                "look": entry.look(),
                "manifest": entry.path.display().to_string(),
                "manifest_sha256": entry.sha256,
            })
        })
        .collect();
    json!({
        "format": KEY_FORMAT,
        "version": KEY_VERSION,
        "seed": letters.seed,
        "shuffle": "Fisher-Yates over the variants in order (reference, candidate-1, ...), driven by SplitMix64 from the seed; a draw in 0..n is the high 64 bits of draw x n",
        "formula": proxy::FORMULA,
        "viewer": format!("{VIEWER}/index.html"),
        "letters": entries,
        "note": "Fill blind/viewer/responses.csv before opening this key.",
    })
}

/// The page's style. Its images carry no size attributes, so they keep their aspect ratio
/// without a height rule, and the page holds no look name, not even as a CSS keyword.
const STYLE: &str = "body{font-family:sans-serif;background:#1e1e1e;color:#ddd;margin:1.5em;max-width:1640px}\
img{display:block;max-width:100%}figure{margin:1em 0 2em}figcaption{font-size:0.9em;margin-top:0.4em}";

fn panel_note(peak: f64) -> String {
    match proxy::l8_index(peak) {
        Some(index) => format!(
            "At {peak} nits proxy-v1 applies the L8 trim of target index {index} where a look \
             carries one"
        ),
        None => format!("At {peak} nits there is no matching L8: L1 + L3 only"),
    }
}

/// The viewer's `index.html`: letters only, the model and its limitations in view.
pub fn page(plan: &Plan, state: &RunState, letters: &Letters) -> String {
    let count = letters.order.len();
    let last = Letters::letter(count - 1);
    let mut page = String::new();
    let _ = write!(
        page,
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>Blind viewer: {label}</title><style>{STYLE}</style></head><body>\
         <h1>Blind viewer: {label} ({formula})</h1>\
         <p><strong>{CAVEAT}.</strong> {hypothesis}. Each lettered tile is one look under a \
         letter drawn at random for this run. Its pictures went through libplacebo's open {curve} \
         curve, set up from the shot's L1 + L3 max and avg, and then at 100 and 600 nits through \
         a gamma and saturation proxy of that panel's L8 trim; L2 is never applied. These \
         simulated displays illustrate a hypothesis: only a playback test establishes what a \
         particular TV does.</p>\
         <p>Fill responses.csv (one row per frame and panel) before you open ../key.json, and do \
         not open anything outside this folder before then: it names the looks. preferred: one \
         letter; ties: letters you cannot tell apart, such as A=B; timestamp: when you write the \
         row (ISO 8601); region: where in the picture you looked; observed_difference: what \
         differs; confidence: low, medium or high.</p>",
        label = proxy::LABEL,
        formula = proxy::FORMULA,
        hypothesis = proxy::HYPOTHESIS,
        curve = escape(plan.curve.name()),
    );
    let black = plan.displays[0].panel_black_nits;
    for sample in &state.samples {
        let frame = sample.frame;
        let _ = write!(
            page,
            "<h2>Stream frame {} (pts {}, shot {})</h2>",
            frame.stream, frame.pts, frame.shot
        );
        for panel in sample
            .panels
            .iter()
            .filter(|panel| panel.model == Model::Proxy)
        {
            let peak = panel.peak;
            let _ = write!(
                page,
                "<figure><img src=\"{}\" alt=\"tiles A to {last}, {peak} nits\"><figcaption>Tiles \
                 A to {last}, left to right. {label}. Simulated display: {peak} nits peak, {black} \
                 nits black. {note}. SDR encoding: displayed nits / {peak}, BT.2020 to BT.709, \
                 clipped to 0..1, sRGB, 8-bit. {CAVEAT}.</figcaption></figure>\
                 <p>Target frames (16-bit PQ BT.2020 PNG, displayed nits):",
                escape(inside(&sheet_path(peak, frame.stream))),
                label = proxy::LABEL,
                note = escape(&panel_note(peak)),
            );
            for k in 0..count {
                let letter = Letters::letter(k);
                let _ = write!(
                    page,
                    " <a href=\"{}\">{letter}</a>",
                    escape(inside(&target_path(peak, letter, frame.stream)))
                );
            }
            page.push_str("</p>");
        }
    }
    page.push_str("</body></html>\n");
    page
}

/// The viewer page, the responses template and the key.
pub fn write(out: &mut Output, plan: &Plan, state: &RunState, letters: &Letters) -> Result<()> {
    out.write(
        &format!("{VIEWER}/index.html"),
        page(plan, state, letters).as_bytes(),
    )?;
    out.write(RESPONSES, responses(plan, state).as_bytes())?;
    let text = serde_json::to_string_pretty(&key(plan, letters))
        .context("serializing the blind key")?
        + "\n";
    out.write(KEY, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published SplitMix64 outputs for seed 0 (splitmix64.c).
    #[test]
    fn splitmix64_matches_its_reference_outputs() {
        let mut rng = SplitMix64::new(0);
        assert_eq!(rng.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(rng.next_u64(), 0x6E78_9E6A_A1B9_65F4);
        assert_eq!(rng.next_u64(), 0x06C4_5D18_8009_454F);
    }

    /// Seed 0, three variants, by hand from those outputs: i = 2 draws 0xE220... x 3 >> 64 =
    /// 2 (0.8833 x 3 = 2.65), no swap; i = 1 draws 0x6E78... x 2 >> 64 = 0 (0.4315 x 2 = 0.86),
    /// swap 1 and 0. So A is variant 1, B variant 0, C variant 2.
    #[test]
    fn the_shuffle_follows_fisher_yates_by_hand() {
        assert_eq!(shuffle(0, 3), [1, 0, 2]);
        let letters = Letters {
            seed: 0,
            order: shuffle(0, 3),
        };
        assert_eq!(
            (letters.of(0), letters.of(1), letters.of(2)),
            ('B', 'A', 'C')
        );
        assert_eq!(shuffle(0, 1), [0]);
    }

    /// Every variant lands on every letter over enough seeds, and a seed repeats its letters.
    #[test]
    fn letters_are_random_per_seed_and_repeatable() {
        let mut seen = [[false; 3]; 3];
        for seed in 0..200 {
            let order = shuffle(seed, 3);
            let mut sorted = order.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, [0, 1, 2], "seed {seed}: {order:?}");
            for (letter, &variant) in order.iter().enumerate() {
                seen[variant][letter] = true;
            }
            assert_eq!(shuffle(seed, 3), order);
        }
        assert_eq!(seen, [[true; 3]; 3]);
        assert_eq!(Letters::new(Some(9), 3).unwrap().seed, 9);
        assert!(Letters::new(Some(9), 27).is_err());
        Letters::new(Some(9), 26).unwrap();
    }

    #[test]
    fn blind_writes_follow_letters_even_when_the_key_changes() {
        for order in [vec![2, 1, 0], vec![1, 0, 2]] {
            let letters = Letters { seed: 0, order };
            let mut writes = Vec::new();
            letters
                .write_targets(100.0, 17, |path, variant| {
                    writes.push((path, variant));
                    Ok(())
                })
                .unwrap();
            for (i, (path, variant)) in writes.iter().enumerate() {
                assert_eq!(path, &target_path(100.0, Letters::letter(i), 17));
                assert_eq!(*variant, letters.order[i]);
            }
            assert_eq!(writes.len(), 3);
        }
    }
}
