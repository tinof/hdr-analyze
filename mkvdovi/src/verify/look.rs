//! `--verify` of the look (docs/LOOK.md, ROADMAP WS4.3): every frame of a generated CM v4.0 RPU
//! carries the L3, L8 and L2 planned for its shot, and an RPU without a look carries no L8, a
//! neutral L3 and neutral L2. The extracted RPU's frames are compared with the shots of
//! `extra.json`, in RPU (stream) frames, so the undecodable leading pictures belong to the first
//! shot as they do there.

use colored::Colorize;
use dolby_vision::rpu::dovi_rpu::DoviRpu;
use dolby_vision::rpu::extension_metadata::blocks::ExtMetadataBlock;
use dovi_rpu_builder::{ExtraShots, L2Trim, L3Offsets, L8Trim, ShotTrims};

use super::MAX_LISTED_MISMATCHES;

/// The L8 length `dovi_rpu_builder` writes: no mid contrast, clip trim or vector fields.
const L8_LENGTH: u64 = 10;

/// What the look of a generated RPU must be.
#[derive(Debug, Clone, Copy, Default)]
pub enum LookExpectation<'a> {
    /// Not checked: a CM v2.9 RPU, an HLG or Dolby Vision input, L1 from HDR10+ metadata.
    #[default]
    NotApplicable,
    /// A CM v4.0 RPU from measured shots without a look: no L8, a neutral L3, neutral L2.
    Off,
    /// The shots of `extra.json` with their planned trims.
    Planned(&'a ExtraShots),
}

/// The look blocks of one frame.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FrameLook {
    l3: Option<L3Offsets>,
    /// Sorted by target display index; L8 blocks of another length than [`L8_LENGTH`] count as
    /// `None`.
    l8: Vec<Option<L8Trim>>,
    /// Sorted by target.
    l2: Vec<L2Trim>,
}

fn frame_look(rpu: &DoviRpu) -> FrameLook {
    let mut look = FrameLook {
        l3: None,
        l8: Vec::new(),
        l2: Vec::new(),
    };
    let Some(dm) = rpu.vdr_dm_data.as_ref() else {
        return look;
    };
    if let Some(ExtMetadataBlock::Level3(block)) = dm.get_block(3) {
        look.l3 = Some(L3Offsets {
            min_pq_offset: block.min_pq_offset,
            avg_pq_offset: block.avg_pq_offset,
            max_pq_offset: block.max_pq_offset,
        });
    }
    let mut l8: Vec<(u8, Option<L8Trim>)> = dm
        .level_blocks_iter(8)
        .filter_map(|block| match block {
            ExtMetadataBlock::Level8(block) => Some((
                block.target_display_index,
                (block.length == L8_LENGTH).then_some(L8Trim {
                    target_display_index: block.target_display_index,
                    trim_slope: block.trim_slope,
                    trim_offset: block.trim_offset,
                    trim_power: block.trim_power,
                    trim_chroma_weight: block.trim_chroma_weight,
                    trim_saturation_gain: block.trim_saturation_gain,
                    ms_weight: block.ms_weight,
                }),
            )),
            _ => None,
        })
        .collect();
    l8.sort_by_key(|&(index, _)| index);
    look.l8 = l8.into_iter().map(|(_, trim)| trim).collect();
    look.l2 = dm
        .level_blocks_iter(2)
        .filter_map(|block| match block {
            ExtMetadataBlock::Level2(block) => Some(L2Trim {
                target_max_pq: block.target_max_pq,
                trim_slope: block.trim_slope,
                trim_offset: block.trim_offset,
                trim_power: block.trim_power,
                trim_chroma_weight: block.trim_chroma_weight,
                trim_saturation_gain: block.trim_saturation_gain,
                ms_weight: block.ms_weight,
            }),
            _ => None,
        })
        .collect();
    look.l2.sort_by_key(|trim| trim.target_max_pq);
    look
}

/// Why a frame does not carry `trims`, or `None` when it does: the planned L3 (neutral when none
/// is planned), exactly the planned L8, the planned L2 for each planned target and neutral L2
/// for every other target.
fn mismatch(found: &FrameLook, trims: &ShotTrims) -> Option<String> {
    let l3 = trims.l3.unwrap_or(L3Offsets::NEUTRAL);
    if found.l3.unwrap_or(L3Offsets::NEUTRAL) != l3 {
        return Some(format!("L3 {:?}, expected {l3:?}", found.l3));
    }
    let mut l8: Vec<Option<L8Trim>> = trims.l8.iter().copied().map(Some).collect();
    l8.sort_by_key(|trim| trim.map(|trim| trim.target_display_index));
    if found.l8 != l8 {
        return Some(format!("L8 {:?}, expected {l8:?}", found.l8));
    }
    for planned in &trims.l2 {
        if !found.l2.contains(planned) {
            return Some(format!("no L2 {planned:?} (the frame has {:?})", found.l2));
        }
    }
    found
        .l2
        .iter()
        .find(|trim| {
            !trims
                .l2
                .iter()
                .any(|planned| planned.target_max_pq == trim.target_max_pq)
                && **trim != L2Trim::neutral(trim.target_max_pq)
        })
        .map(|trim| format!("L2 {trim:?} is not neutral"))
}

/// What the look check found.
#[derive(Debug, Default)]
pub(super) struct LookReport {
    failures: Vec<String>,
    /// Failures beyond [`MAX_LISTED_MISMATCHES`], counted only.
    unlisted: usize,
    summary: String,
}

impl LookReport {
    pub(super) fn passed(&self) -> bool {
        self.failures.is_empty() && self.unlisted == 0
    }

    fn fail(&mut self, message: String) {
        if self.failures.len() < MAX_LISTED_MISMATCHES {
            self.failures.push(message);
        } else {
            self.unlisted += 1;
        }
    }

    pub(super) fn print(&self) {
        if self.passed() {
            println!("{}", self.summary);
        }
        for failure in &self.failures {
            println!("{}", format!("Look FAIL: {failure}").red());
        }
        if self.unlisted > 0 {
            println!(
                "{}",
                format!("Look FAIL: {} more frame(s) not listed.", self.unlisted).red()
            );
        }
    }
}

/// Checks every frame of `rpus` against `expectation`; `None` when it is not checked.
pub(super) fn check(rpus: &[DoviRpu], expectation: LookExpectation<'_>) -> Option<LookReport> {
    let mut report = LookReport::default();
    match expectation {
        LookExpectation::NotApplicable => return None,
        LookExpectation::Off => {
            let none = ShotTrims::default();
            for (frame, rpu) in rpus.iter().enumerate() {
                if let Some(problem) = mismatch(&frame_look(rpu), &none) {
                    report.fail(format!(
                        "frame {frame} has a look under --look off: {problem}"
                    ));
                }
            }
            report.summary = format!(
                "No look: no L8, a neutral L3 and neutral L2 on all {} frames.",
                rpus.len()
            );
        }
        LookExpectation::Planned(shots) => {
            let covered: u64 = shots.shots.iter().map(|shot| shot.duration).sum();
            if shots.length != rpus.len() as u64 || covered != shots.length {
                report.fail(format!(
                    "the look was not compared: the RPU has {} frames, the plan's shots cover {covered} of {}",
                    rpus.len(),
                    shots.length
                ));
                return Some(report);
            }
            for (index, shot) in shots.shots.iter().enumerate() {
                for frame in shot.start..shot.start + shot.duration {
                    let found = rpus.get(frame as usize).map(frame_look);
                    let problem = match &found {
                        Some(found) => mismatch(found, &shot.trims),
                        None => Some("no RPU".to_owned()),
                    };
                    if let Some(problem) = problem {
                        report.fail(format!("frame {frame} (shot {index}): {problem}"));
                    }
                }
            }
            report.summary = format!(
                "Look: the planned L3, L8 and L2 on all {} frames ({} shots).",
                rpus.len(),
                shots.shots.len()
            );
        }
    }
    Some(report)
}

#[cfg(test)]
mod tests {
    use dolby_vision::rpu::extension_metadata::blocks::{
        ExtMetadataBlockLevel1, ExtMetadataBlockLevel11, ExtMetadataBlockLevel2,
        ExtMetadataBlockLevel3, ExtMetadataBlockLevel8, ExtMetadataBlockLevel9,
    };
    use dolby_vision::rpu::generate::{GenerateConfig, VideoShot};
    use dolby_vision::rpu::vdr_dm_data::CmVersion;
    use dovi_rpu_builder::{ExtraShot, L1};

    use super::*;

    /// The default L2 targets of mkvdovi's `extra.json` (100, 600 and 1000 nits).
    const DEFAULT_L2: [u16; 3] = [2081, 2851, 3079];

    fn neutral_l2(target: u16) -> ExtMetadataBlock {
        ExtMetadataBlock::Level2(ExtMetadataBlockLevel2 {
            target_max_pq: target,
            trim_slope: 2048,
            trim_offset: 2048,
            trim_power: 2048,
            trim_chroma_weight: 2048,
            trim_saturation_gain: 2048,
            ms_weight: 2048,
        })
    }

    /// A shot's look as the blocks of a `dovi_tool generate` shot.
    fn blocks(trims: &ShotTrims) -> Vec<ExtMetadataBlock> {
        let mut blocks = Vec::new();
        for trim in &trims.l2 {
            blocks.push(ExtMetadataBlock::Level2(ExtMetadataBlockLevel2 {
                target_max_pq: trim.target_max_pq,
                trim_slope: trim.trim_slope,
                trim_offset: trim.trim_offset,
                trim_power: trim.trim_power,
                trim_chroma_weight: trim.trim_chroma_weight,
                trim_saturation_gain: trim.trim_saturation_gain,
                ms_weight: trim.ms_weight,
            }));
        }
        if let Some(l3) = trims.l3 {
            blocks.push(ExtMetadataBlock::Level3(ExtMetadataBlockLevel3 {
                min_pq_offset: l3.min_pq_offset,
                max_pq_offset: l3.max_pq_offset,
                avg_pq_offset: l3.avg_pq_offset,
            }));
        }
        for trim in &trims.l8 {
            blocks.push(ExtMetadataBlock::Level8(ExtMetadataBlockLevel8 {
                length: L8_LENGTH,
                target_display_index: trim.target_display_index,
                trim_slope: trim.trim_slope,
                trim_offset: trim.trim_offset,
                trim_power: trim.trim_power,
                trim_chroma_weight: trim.trim_chroma_weight,
                trim_saturation_gain: trim.trim_saturation_gain,
                ms_weight: trim.ms_weight,
                ..Default::default()
            }));
        }
        blocks
    }

    /// The RPUs `dovi_tool generate` writes for `shots`, each shot's blocks from `written` (by
    /// default its planned trims), with mkvdovi's CM v4.0 default blocks.
    fn generated(shots: &ExtraShots, written: &[ShotTrims]) -> Vec<DoviRpu> {
        let mut default_metadata_blocks: Vec<ExtMetadataBlock> = DEFAULT_L2
            .iter()
            .map(|&target| neutral_l2(target))
            .collect();
        default_metadata_blocks.push(ExtMetadataBlock::Level9(ExtMetadataBlockLevel9 {
            length: 1,
            source_primary_index: 0,
            ..Default::default()
        }));
        default_metadata_blocks.push(ExtMetadataBlock::Level11(ExtMetadataBlockLevel11 {
            content_type: 1,
            whitepoint: 0,
            reference_mode_flag: false,
            ..Default::default()
        }));
        let config = GenerateConfig {
            cm_version: CmVersion::V40,
            length: shots.length as usize,
            l1_avg_pq_cm_version: Some(CmVersion::V29),
            default_metadata_blocks,
            shots: shots
                .shots
                .iter()
                .zip(written)
                .map(|(shot, trims)| {
                    let mut metadata_blocks = vec![ExtMetadataBlock::Level1(
                        ExtMetadataBlockLevel1::new(shot.l1.min_pq, shot.l1.max_pq, shot.l1.avg_pq),
                    )];
                    metadata_blocks.extend(blocks(trims));
                    VideoShot {
                        start: shot.start as usize,
                        duration: shot.duration as usize,
                        metadata_blocks,
                        ..Default::default()
                    }
                })
                .collect(),
            ..Default::default()
        };
        config.generate_rpu_list().unwrap()
    }

    fn l8(index: u8, power: u16, saturation: u16) -> L8Trim {
        L8Trim {
            trim_power: power,
            trim_saturation_gain: saturation,
            ..L8Trim::neutral(index)
        }
    }

    fn l2(target: u16, saturation: u16) -> L2Trim {
        L2Trim {
            trim_saturation_gain: saturation,
            ..L2Trim::neutral(target)
        }
    }

    /// Two shots of a graded look over 5 frames; the first covers one leading picture.
    fn graded_shots() -> ExtraShots {
        let trims = |l3: (i16, i16, i16), power: u16, saturation: u16| ShotTrims {
            l3: Some(L3Offsets::from_signed(l3.0, l3.1, l3.2).unwrap()),
            l8: vec![
                l8(1, power, saturation),
                l8(27, power + 100, saturation - 20),
            ],
            l2: vec![l2(2081, saturation), l2(2851, saturation - 20)],
        };
        ExtraShots {
            length: 5,
            shots: vec![
                ExtraShot {
                    start: 0,
                    duration: 3,
                    l1: L1::new(0, 300, 2600),
                    trims: trims((0, -150, 0), 1710, 2171),
                },
                ExtraShot {
                    start: 3,
                    duration: 2,
                    l1: L1::new(40, 1500, 3000),
                    trims: trims((28, 0, 0), 1853, 2171),
                },
            ],
        }
    }

    fn planned_trims(shots: &ExtraShots) -> Vec<ShotTrims> {
        shots.shots.iter().map(|shot| shot.trims.clone()).collect()
    }

    fn failures(rpus: &[DoviRpu], expectation: LookExpectation<'_>) -> Vec<String> {
        let report = check(rpus, expectation).expect("checked");
        report.failures
    }

    #[test]
    fn the_planned_look_passes_on_the_rpus_written_from_it() {
        let shots = graded_shots();
        let rpus = generated(&shots, &planned_trims(&shots));
        let report = check(&rpus, LookExpectation::Planned(&shots)).unwrap();
        assert!(report.passed(), "{:?}", report.failures);
        assert_eq!(
            report.summary,
            "Look: the planned L3, L8 and L2 on all 5 frames (2 shots)."
        );
        // An L3-only plan too.
        let mut l3_only = shots.clone();
        for shot in &mut l3_only.shots {
            shot.trims.l8.clear();
            shot.trims.l2.clear();
        }
        let rpus = generated(&l3_only, &planned_trims(&l3_only));
        assert!(failures(&rpus, LookExpectation::Planned(&l3_only)).is_empty());
    }

    #[test]
    fn a_changed_l8_power_fails_on_every_frame_of_its_shot() {
        let shots = graded_shots();
        let mut written = planned_trims(&shots);
        written[1].l8[0].trim_power += 1;
        let failures = failures(
            &generated(&shots, &written),
            LookExpectation::Planned(&shots),
        );
        assert_eq!(failures.len(), 2, "{failures:?}");
        assert!(
            failures[0].starts_with("frame 3 (shot 1): L8"),
            "{failures:?}"
        );
        assert!(
            failures[1].starts_with("frame 4 (shot 1): L8"),
            "{failures:?}"
        );
    }

    #[test]
    fn a_missing_planned_block_fails() {
        let shots = graded_shots();
        // No L3: the generator's own L3 is neutral, the plan's is not.
        let mut written = planned_trims(&shots);
        written[0].l3 = None;
        let found = failures(
            &generated(&shots, &written),
            LookExpectation::Planned(&shots),
        );
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found[0].contains("frame 0 (shot 0): L3"), "{found:?}");
        // No 600-nit L8.
        let mut written = planned_trims(&shots);
        written[1].l8.pop();
        let found = failures(
            &generated(&shots, &written),
            LookExpectation::Planned(&shots),
        );
        assert_eq!(found.len(), 2, "{found:?}");
        // The 100-nit L2 left at the default.
        let mut written = planned_trims(&shots);
        written[0].l2.remove(0);
        let found = failures(
            &generated(&shots, &written),
            LookExpectation::Planned(&shots),
        );
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found[0].contains("no L2"), "{found:?}");
    }

    #[test]
    fn a_non_neutral_l2_outside_the_plan_fails() {
        let shots = graded_shots();
        let mut written = planned_trims(&shots);
        written[0].l2.push(l2(3079, 2100));
        let found = failures(
            &generated(&shots, &written),
            LookExpectation::Planned(&shots),
        );
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found[0].contains("is not neutral"), "{found:?}");
    }

    #[test]
    fn without_a_look_any_l8_or_non_neutral_l3_or_l2_fails() {
        let mut plain = graded_shots();
        for shot in &mut plain.shots {
            shot.trims = ShotTrims::default();
        }
        let none = vec![ShotTrims::default(); 2];
        let rpus = generated(&plain, &none);
        let report = check(&rpus, LookExpectation::Off).unwrap();
        assert!(report.passed(), "{:?}", report.failures);
        assert_eq!(
            report.summary,
            "No look: no L8, a neutral L3 and neutral L2 on all 5 frames."
        );
        // A neutral L3 written explicitly is still no look.
        let neutral_l3 = vec![
            ShotTrims {
                l3: Some(L3Offsets::NEUTRAL),
                ..ShotTrims::default()
            };
            2
        ];
        assert!(failures(&generated(&plain, &neutral_l3), LookExpectation::Off).is_empty());
        // Each block of a look fails it.
        let graded = graded_shots();
        let written = planned_trims(&graded);
        for (name, trims) in [
            (
                "L8",
                ShotTrims {
                    l8: written[0].l8.clone(),
                    ..ShotTrims::default()
                },
            ),
            (
                "L3",
                ShotTrims {
                    l3: written[0].l3,
                    ..ShotTrims::default()
                },
            ),
            (
                "L2",
                ShotTrims {
                    l2: written[0].l2.clone(),
                    ..ShotTrims::default()
                },
            ),
        ] {
            let found = failures(
                &generated(&plain, &[trims, ShotTrims::default()]),
                LookExpectation::Off,
            );
            assert_eq!(found.len(), 3, "{name}: {found:?}");
            assert!(found[0].contains("under --look off"), "{name}: {found:?}");
        }
    }

    #[test]
    fn a_frame_count_that_differs_from_the_plan_fails_without_a_comparison() {
        let shots = graded_shots();
        let rpus = generated(&shots, &planned_trims(&shots));
        let found = failures(&rpus[..4], LookExpectation::Planned(&shots));
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("the RPU has 4 frames"), "{found:?}");
        assert!(check(&rpus, LookExpectation::NotApplicable).is_none());
    }

    #[test]
    fn the_listed_failures_are_capped() {
        let mut shots = graded_shots();
        shots.length = 30;
        shots.shots[1].duration = 27;
        let mut written = planned_trims(&shots);
        written[1].l8[1].trim_saturation_gain += 1;
        let report = check(
            &generated(&shots, &written),
            LookExpectation::Planned(&shots),
        )
        .unwrap();
        assert_eq!(report.failures.len(), MAX_LISTED_MISMATCHES);
        assert_eq!(report.unlisted, 27 - MAX_LISTED_MISMATCHES);
        assert!(!report.passed());
    }
}
