//! `index.html`: a static page (no script, no network) that shows the sheets and difference
//! images with their captions. Each caption names the model ("Open curve · L1 only" or
//! "Experimental trim preview"), the simulated panel and its SDR encoding apart, and "Dolby
//! display response unknown"; the images themselves carry no text. It names the looks: the
//! blind viewer (`blind`) has its own page.

use std::fmt::Write as _;

use crate::preview::image::DIFF_SCALE_CODES;
use crate::preview::proxy;
use crate::preview::render::{Model, PanelImages, RunState};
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

fn caption(plan: &Plan, model: Model, peak: f64) -> String {
    let black = plan.displays[0].panel_black_nits;
    let curve = plan.curve.name();
    let setup = match model {
        Model::Open => {
            format!("the {curve} curve of libplacebo 7.387.0 from the written L1 max and avg")
        }
        Model::Proxy => {
            let l8 = proxy::l8_index(peak).map_or_else(
                || format!("{}: L1 + L3 only", proxy::NO_MATCHING_L8),
                |index| format!("then the gamma and saturation proxy of the L8 of target index {index} where a look carries one"),
            );
            format!(
                "the {curve} curve of libplacebo 7.387.0 from the written L1 + L3 max and avg, {l8} ({})",
                proxy::FORMULA
            )
        }
    };
    format!(
        "{}. Simulated display: {peak} nits peak, {black} nits black, {setup}. SDR encoding: \
         displayed nits / {peak}, BT.2020 to BT.709, clipped to 0..1, sRGB, 8-bit. {CAVEAT}.",
        model.label()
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

fn intro(plan: &Plan, page: &mut String) {
    let curve = escape(plan.curve.name());
    if plan.mode.open() {
        let _ = write!(
            page,
            "<p><strong>{MODEL_LABEL}.</strong> These pictures show what libplacebo's open {curve} \
             curve predicts from the L1 a conversion writes, on simulated displays. L3, L8 and L2 \
             are listed in run.json and shots.csv but not applied, so manifests that differ only \
             in their look show the same pictures here.</p>"
        );
    }
    if plan.mode.proxy() {
        let _ = write!(
            page,
            "<p><strong>{}.</strong> {}. The same {curve} curve is set up from the written L1 \
             plus L3 max and avg (L3 min is reported, not applied); then, at 100 nits (L8 target \
             index 1) and 600 nits (index 27) only, the L8 power becomes a gamma on the displayed \
             luminance between panel black and peak, and the L8 saturation gain scales each \
             channel's difference from it. Other panels show {}; L2 is never applied. run.json \
             publishes the operation order ({}). The L3 effect (L3 stage minus open control) and \
             the L8 effect (trim preview minus L3 stage) are shown apart.</p>",
            proxy::LABEL,
            proxy::HYPOTHESIS,
            proxy::NO_MATCHING_L8,
            proxy::FORMULA
        );
    }
    let _ = write!(
        page,
        "<p><strong>{CAVEAT}.</strong> These simulated displays illustrate; only a playback test \
         can establish what a particular TV does.</p>"
    );
}

fn figures(plan: &Plan, panel: &PanelImages, page: &mut String) {
    let caption = escape(&caption(plan, panel.model, panel.peak));
    let (count, peak, name) = (plan.variants.len(), panel.peak, panel.model.name());
    let _ = write!(
        page,
        "<figure><img src=\"{}\" alt=\"{name} sheet, {peak} nits\"><figcaption>Tiles 1 to {count}, \
         as in the table above. {caption}</figcaption></figure>\
         <figure><img src=\"{}\" alt=\"{name} difference, {peak} nits\"><figcaption>Candidates \
         minus the reference, tiles 2 to {count} in order, on the legend's scale. {caption}\
         </figcaption></figure>",
        escape(&panel.sheet),
        escape(&panel.diff),
    );
    if let Some((l3, l8)) = &panel.effects {
        let _ = write!(
            page,
            "<figure><img src=\"{}\" alt=\"L3 effect, {peak} nits\"><figcaption>L3 effect: the L3 \
             stage minus the open control, tiles 1 to {count}, on the legend's scale. {caption}\
             </figcaption></figure>\
             <figure><img src=\"{}\" alt=\"L8 effect, {peak} nits\"><figcaption>L8 effect: the trim \
             preview minus the L3 stage, tiles 1 to {count}, on the legend's scale. {caption}\
             </figcaption></figure>",
            escape(l3),
            escape(l8),
        );
    }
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

/// The whole page.
pub fn page(plan: &Plan, state: &RunState) -> String {
    let label = escape(&plan.model_label());
    let mut page = String::new();
    let _ = write!(
        page,
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>display_preview: {label}</title><style>{STYLE}</style></head><body>\
         <h1>{label}</h1>"
    );
    intro(plan, &mut page);
    variants_table(plan, &mut page);
    legend(&mut page);
    if plan.blind.is_some() {
        page.push_str(
            "<p>Blind viewer: blind/viewer/index.html. This page, run.json, the CSV tables and \
             blind/key.json name the looks; fill blind/viewer/responses.csv before opening them.</p>",
        );
    }
    for sample in &state.samples {
        let frame = sample.frame;
        let _ = write!(
            page,
            "<h2>Stream frame {} (decoded frame {}, pts {}, shot {})</h2>",
            frame.stream, frame.decoded, frame.pts, frame.shot
        );
        for panel in &sample.panels {
            figures(plan, panel, &mut page);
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
