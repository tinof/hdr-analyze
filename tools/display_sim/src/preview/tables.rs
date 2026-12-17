//! The two tables written before any rendering (docs/DISPLAY_PREVIEW_PLAN.md, checkpoint 1):
//!
//! - `frame_map.csv`: every picture of the stream in presentation order with its pts, decode
//!   index, decoded index (empty for a leading picture the decoder never outputs), shot,
//!   whether it starts the shot, the coverage class of its L1, and whether the run evaluates it
//!   and draws it. The decode pass then checks each decoded frame's pts against this table.
//! - `shots.csv`: one row per shot and variant with named codes: the measured L1, the written
//!   L1 (`L1::clamped`), the signed L3 offsets (empty when the look writes no L3 block, unlike a
//!   neutral 0), the L8 target display indices and the L2 targets. Field order is min, avg,
//!   max throughout, as the look record names them (WS7's L1 CSV orders min, max, avg). With
//!   the trim preview it adds the curve's input change: the proxy L1 (written L1 + L3; min
//!   reported, not applied), the L8 each panel applies or "no matching L8", and whether
//!   proxy-v1 can render the shot. The pixel change is in `frames.csv`.

use anyhow::{Context, Result};
use dovi_rpu_builder::manifest::QualityClass;

use crate::preview::cli::Mode;
use crate::preview::matching::PacketRow;
use crate::preview::output::{csv_line, Output};
use crate::preview::proxy::{self, ProxyShot};
use crate::preview::Plan;

pub const FRAME_MAP_HEADER: [&str; 10] = [
    "stream_frame",
    "pts",
    "decode_index",
    "decoded_frame",
    "shot",
    "shot_start",
    "scene_refresh",
    "coverage",
    "selected",
    "sample",
];

pub const SHOTS_HEADER: [&str; 22] = [
    "shot",
    "start",
    "end",
    "variant",
    "look",
    "measured_l1_min",
    "measured_l1_avg",
    "measured_l1_max",
    "written_l1_min",
    "written_l1_avg",
    "written_l1_max",
    "l3_min",
    "l3_avg",
    "l3_max",
    "l8_targets",
    "l2_targets",
    "trims_applied",
    "proxy_l1_min",
    "proxy_l1_avg",
    "proxy_l1_max",
    "proxy_l8",
    "proxy_status",
];

/// What the run applies of a variant's trims.
pub fn trims_applied(mode: Mode) -> &'static str {
    match mode {
        Mode::Open => "none (open mode)",
        Mode::Proxy => "proxy-v1: L3 avg and max; L8 power and saturation_gain of the panel's exact target",
        Mode::Both => "open: none; proxy-v1: L3 avg and max; L8 power and saturation_gain of the panel's exact target",
    }
}

/// The applied L8 per panel, `100: L8 index 1 power 1853 saturation_gain 2171; 1000: no
/// matching L8` style.
fn proxy_l8(plan: &Plan, setting: &ProxyShot) -> String {
    plan.displays
        .iter()
        .zip(&setting.steps)
        .map(|(display, step)| {
            let applied = step.map_or_else(
                || proxy::NO_MATCHING_L8.to_owned(),
                |step| {
                    format!(
                        "{} power {} saturation_gain {}",
                        step.label(),
                        step.power,
                        step.saturation_gain
                    )
                },
            );
            format!("{}: {applied}", display.panel_peak_nits)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The proxy columns of one shot and variant: empty in open mode.
fn proxy_cells(plan: &Plan, shot: usize, variant: usize) -> Vec<String> {
    if !plan.mode.proxy() {
        return vec![String::new(); 5];
    }
    let setting = plan.proxy_setting(variant, shot);
    let status = match &setting.problem {
        None => "ok".to_owned(),
        // A selected shot with a problem stops the run in `prepare`.
        Some(problem) => format!("not renderable (not selected): {problem}"),
    };
    let l1 = setting.l1;
    vec![
        l1.min.to_string(),
        l1.avg.to_string(),
        l1.max.to_string(),
        proxy_l8(plan, setting),
        status.replace(',', ";"),
    ]
}

fn class_name(class: QualityClass) -> &'static str {
    match class {
        QualityClass::Full => "full",
        QualityClass::Approximate => "approximate",
    }
}

fn flag(value: bool) -> String {
    u8::from(value).to_string()
}

/// `frame_map.csv` from the verified packets.
pub fn write_frame_map(out: &mut Output, plan: &Plan, packets: &[PacketRow]) -> Result<()> {
    let map = &plan.map;
    let mut by_stream = vec![None; map.pictures() as usize];
    for row in packets {
        if let Some((stream, class)) = row.picture {
            by_stream[stream as usize] = Some((row.decode_index, class));
        }
    }
    let mut csv = out.writer("frame_map.csv")?;
    csv_line(&mut csv, &FRAME_MAP_HEADER.map(str::to_owned))?;
    for (stream, entry) in by_stream.iter().enumerate() {
        let stream = stream as u64;
        let (decode_index, class) = entry
            .with_context(|| format!("stream frame {stream} was not among the verified packets"))?;
        let shot = map.shot_of(stream);
        let decoded = stream
            .checked_sub(map.leading())
            .map_or_else(String::new, |decoded| decoded.to_string());
        csv_line(
            &mut csv,
            &[
                stream.to_string(),
                map.pts(stream)
                    .expect("a stream frame has a pts")
                    .to_string(),
                decode_index.to_string(),
                decoded,
                shot.to_string(),
                map.shot_range(shot).0.to_string(),
                flag(map.shot_range(shot).0 == stream),
                class_name(class).to_owned(),
                flag(plan.selection.contains(stream)),
                flag(plan.samples.binary_search(&stream).is_ok()),
            ],
        )?;
    }
    std::io::Write::flush(&mut csv).context("writing frame_map.csv")
}

fn targets(values: impl Iterator<Item = String>) -> String {
    values.collect::<Vec<_>>().join(" ")
}

/// `shots.csv` from the shot codes.
pub fn write_shots(out: &mut Output, plan: &Plan) -> Result<()> {
    let mut csv = out.writer("shots.csv")?;
    csv_line(&mut csv, &SHOTS_HEADER.map(str::to_owned))?;
    for (index, shot) in plan.shots.iter().enumerate() {
        for (number, (variant, trims)) in plan.variants.iter().zip(&shot.trims).enumerate() {
            let l3 = trims.l3.map_or_else(
                || [String::new(), String::new(), String::new()],
                |l3| [l3.min, l3.avg, l3.max].map(|value| value.to_string()),
            );
            let mut cells = vec![
                index.to_string(),
                shot.start.to_string(),
                shot.end.to_string(),
                variant.label.clone(),
                variant.look().to_owned(),
            ];
            for l1 in [shot.measured, shot.written] {
                cells.extend([l1.min_pq, l1.avg_pq, l1.max_pq].map(|code| code.to_string()));
            }
            cells.extend(l3);
            cells.push(targets(
                trims
                    .l8
                    .iter()
                    .map(|trim| trim.target_display_index.to_string()),
            ));
            cells.push(targets(
                trims.l2.iter().map(|trim| trim.target_max_pq.to_string()),
            ));
            cells.push(trims_applied(plan.mode).to_owned());
            cells.extend(proxy_cells(plan, index, number));
            csv_line(&mut csv, &cells)?;
        }
    }
    std::io::Write::flush(&mut csv).context("writing shots.csv")
}
