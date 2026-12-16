//! `index.html`: a static page (no script, no network) that shows the sheets and difference
//! images with their captions. Each caption names the model ("Open curve · L1 only"), the
//! simulated panel and its SDR encoding apart, and "Dolby display response unknown"; the images
//! themselves carry no text.

use std::fmt::Write as _;

use crate::preview::image::DIFF_SCALE_CODES;
use crate::preview::render::RunState;
use crate::preview::{Plan, CAVEAT, MODEL_LABEL};

/// Text for HTML content and attribute values.
pub fn escape(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '"' => "&quot;".to_owned(),
            '\'' => "&#39;".to_owned(),
            other => other.to_string(),
        })
        .collect()
}

const STYLE: &str = "body{font-family:sans-serif;background:#1e1e1e;color:#ddd;margin:1.5em;max-width:1640px}\
img{display:block;max-width:100%;height:auto}figure{margin:1em 0 2em}figcaption{font-size:0.9em;margin-top:0.4em}\
table{border-collapse:collapse}td,th{padding:0.2em 0.6em;text-align:left}a{color:#9cf}\
.legend{display:flex;justify-content:space-between;width:256px;font-size:0.8em}";

fn caption(plan: &Plan, peak: f64) -> String {
    let black = plan.displays[0].panel_black_nits;
    format!(
        "{MODEL_LABEL}. Simulated display: {peak} nits peak, {black} nits black, the {} curve of \
         libplacebo 7.387.0 from the written L1 max and avg. SDR encoding: displayed nits / {peak}, \
         BT.2020 to BT.709, clipped to 0..1, sRGB, 8-bit. {CAVEAT}.",
        plan.curve.name()
    )
}

fn variants_table(plan: &Plan, page: &mut String) {
    page.push_str("<table><tr><th>Tile</th><th>Variant</th><th>Look</th><th>Manifest</th></tr>");
    for (index, variant) in plan.variants.iter().enumerate() {
        let _ = write!(
            page,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            index + 1,
            escape(&variant.label),
            escape(variant.look()),
            escape(&variant.path.display().to_string())
        );
    }
    page.push_str("</table>");
}

fn legend(page: &mut String) {
    let scale = DIFF_SCALE_CODES;
    let _ = write!(
        page,
        "<p>Difference legend: candidate minus reference displayed luminance in 12-bit PQ codes, \
         one scale for every frame, panel and candidate.</p>\
         <img src=\"legend.png\" width=\"256\" height=\"16\" alt=\"difference scale\">\
         <div class=\"legend\"><span>-{scale} (darker)</span><span>0</span><span>+{scale} (brighter)</span></div>"
    );
}

/// The whole page.
pub fn page(plan: &Plan, state: &RunState) -> String {
    let mut page = String::new();
    let _ = write!(
        page,
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>display_preview: {MODEL_LABEL}</title><style>{STYLE}</style></head><body>\
         <h1>{MODEL_LABEL}</h1><p><strong>{CAVEAT}.</strong> These pictures show what libplacebo's \
         open {} curve predicts from the L1 a conversion writes, on simulated displays. They \
         illustrate; only a playback test can establish what a particular TV does. L3, L8 and L2 \
         are listed in run.json and shots.csv but not applied, so manifests that differ only in \
         their look show the same pictures here.</p>",
        escape(plan.curve.name())
    );
    variants_table(plan, &mut page);
    legend(&mut page);
    for sample in &state.samples {
        let frame = sample.frame;
        let _ = write!(
            page,
            "<h2>Stream frame {} (decoded frame {}, pts {}, shot {})</h2>",
            frame.stream, frame.decoded, frame.pts, frame.shot
        );
        for panel in &sample.panels {
            let caption = escape(&caption(plan, panel.peak));
            let _ = write!(
                page,
                "<figure><img src=\"{}\" alt=\"sheet, {} nits\"><figcaption>Tiles 1 to {}, as in the \
                 table above. {caption}</figcaption></figure>\
                 <figure><img src=\"{}\" alt=\"difference, {} nits\"><figcaption>Candidates minus the \
                 reference, tiles 2 to {} in order, on the legend's scale. {caption}</figcaption></figure>",
                escape(&panel.sheet),
                panel.peak,
                plan.variants.len(),
                escape(&panel.diff),
                panel.peak,
                plan.variants.len()
            );
            page.push_str("<p>Target frames (16-bit PQ BT.2020 PNG, displayed nits):");
            for (variant, target) in plan.variants.iter().zip(&panel.targets) {
                let _ = write!(
                    page,
                    " <a href=\"{}\">{}</a>",
                    escape(target),
                    escape(&variant.label)
                );
            }
            page.push_str("</p>");
        }
        let _ = write!(
            page,
            "<p><a href=\"{}\">Source frame</a> (16-bit PQ BT.2020 PNG, as decoded).</p>",
            escape(&sample.source)
        );
    }
    page.push_str(
        "<p>Exact values: frames.csv (one row per frame, variant, mode and panel), the frame map \
         frame_map.csv, the shot codes shots.csv and the run record run.json.</p></body></html>\n",
    );
    page
}
