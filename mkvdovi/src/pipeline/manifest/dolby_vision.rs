//! The manifest of a Dolby Vision MKV (ROADMAP WS4.9, docs/PLAYBACK_MANIFEST.md). A labelled
//! Profile 8.1 or Profile 7 file whose RPUs are CM v2.9 gets the ordinary `--look auto` manifest
//! of its HDR10 base layer: the NuvioTV fork keeps the colorist's RPUs and adds the look to them
//! (fork DV8.5 to DV8.7). The player keys on the Matroska configuration record, so the record
//! decides what is admitted; the RPU sample decides the CM version and refuses RPUs of another
//! profile. Every other Dolby Vision input is refused before any analysis.
//!
//! A refusal for what the file is, or for flags that leave its manifest without a look, is final
//! ([`Outcome::Final`], exit status 65): asking again gives the same answer. A refusal because a
//! tool could not read the file stays [`Outcome::Refused`] (exit status 1).

use std::path::Path;

use super::Outcome;
use crate::cli::{Args, CmVersion, LookChoice};
use crate::metadata::{self, HdrFormat, RpuSample};
use crate::verify::dv_record::{self, Probe};

/// The reason line for RPUs that already carry CM v4.0, in the owner's words (2026-12-09).
pub(super) const CM_V40_REFUSAL: &str =
    "This release already carries CM v4.0 metadata; the player keeps it.";

/// What the manifest covers, for the refusal lines.
const COVERED: &str = "the look manifest covers Dolby Vision Profile 8.1 and Profile 7";

/// What [`admit`] decided.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    /// A labelled Profile 8.1 or Profile 7 file with CM v2.9 RPUs: its base layer is measured.
    Admitted,
    /// No Dolby Vision file: the caller's own refusal applies.
    NotDolbyVision,
    /// Refused with this one reason line.
    Refused(Outcome, String),
}

/// The admission of an input that [`metadata::check_hdr_format`] detected as `detected`. Dolby
/// Vision formats go through the configuration record and the RPU sample; an unsupported format
/// does when it has a record (Profile 5 arrives this way, through its RPU's profile), or when it
/// has readable RPUs and no record, which is final like any Dolby Vision file without one.
pub(super) fn admit(input_file: &str, detected: HdrFormat) -> Verdict {
    let unsupported = match detected {
        HdrFormat::DolbyVisionP8 | HdrFormat::DolbyVisionMel | HdrFormat::DolbyVisionFel => false,
        HdrFormat::Unsupported => true,
        _ => return Verdict::NotDolbyVision,
    };
    let record = match dv_record::probe_input(Path::new(input_file)) {
        Probe::Record(record) => record,
        Probe::NoRecord if unsupported => {
            if metadata::sample_rpus(input_file).is_none() {
                return Verdict::NotDolbyVision;
            }
            return no_record(metadata::mediainfo_names_dolby_vision(input_file));
        }
        Probe::Unreadable if unsupported => return Verdict::NotDolbyVision,
        Probe::NoRecord => return no_record(metadata::mediainfo_names_dolby_vision(input_file)),
        Probe::Unreadable => {
            return Verdict::Refused(
                Outcome::Refused,
                "ffprobe could not read the video stream, so its Dolby Vision configuration record is unknown.".to_owned(),
            )
        }
    };
    if let Some(refusal) = judge_record(record.profile(), record.compatibility_id()) {
        return refusal;
    }
    judge_sample(record.profile(), metadata::sample_rpus(input_file))
}

/// ffprobe read the stream and no configuration record. Final only when MediaInfo names no Dolby
/// Vision either: an older ffprobe does not read the record from Matroska, and a labelled file
/// must not get a final answer from it.
pub(super) fn no_record(mediainfo_names_dolby_vision: bool) -> Verdict {
    if mediainfo_names_dolby_vision {
        return Verdict::Refused(
            Outcome::Refused,
            "MediaInfo names Dolby Vision, but ffprobe reads no Dolby Vision configuration record from this file; update FFmpeg (an older ffprobe does not read it from Matroska).".to_owned(),
        );
    }
    Verdict::Refused(
        Outcome::Final,
        "This file carries Dolby Vision RPUs but no Dolby Vision configuration record, so a player takes it for HDR10; it gets no manifest.".to_owned(),
    )
}

/// The record's verdict, `None` for a record the manifest covers: Profile 8 with compatibility
/// ID 1 (an HDR10 base layer), or Profile 7. Any other profile or base layer is final.
pub(super) fn judge_record(profile: Option<u8>, compatibility_id: Option<u8>) -> Option<Verdict> {
    let reason = match (profile, compatibility_id) {
        (Some(7), _) | (Some(8), Some(1)) => return None,
        (Some(5), _) => format!(
            "Dolby Vision Profile 5 has no HDR10 base layer to measure; {COVERED}."
        ),
        (Some(8), Some(id)) => format!(
            "Dolby Vision Profile 8 with compatibility ID {id} is not covered: {COVERED} (compatibility ID 1, an HDR10 base layer)."
        ),
        (Some(8), None) => format!(
            "The Dolby Vision configuration record states Profile 8 without a compatibility ID; {COVERED} (compatibility ID 1)."
        ),
        (Some(other), _) => format!("Dolby Vision Profile {other} is not covered: {COVERED}."),
        (None, _) => {
            format!("The Dolby Vision configuration record states no profile; {COVERED}.")
        }
    };
    Some(Verdict::Refused(Outcome::Final, reason))
}

/// The RPU sample's verdict for a record that [`judge_record`] admitted. No RPU read means an
/// unknown CM version, which is not admitted, and not final either.
pub(super) fn judge_sample(record_profile: Option<u8>, sample: Option<RpuSample>) -> Verdict {
    let Some(sample) = sample else {
        return Verdict::Refused(
            Outcome::Refused,
            "No Dolby Vision RPU of this file could be read, so its CM version is unknown; it gets no manifest.".to_owned(),
        );
    };
    if !matches!(sample.profile, 7 | 8) {
        return Verdict::Refused(
            Outcome::Final,
            format!(
                "The configuration record states Dolby Vision Profile {}, but the RPUs are Profile {}; {COVERED} RPUs.",
                record_profile.map_or_else(|| "?".to_owned(), |profile| profile.to_string()),
                sample.profile
            ),
        );
    }
    if sample.cm_v40 {
        return Verdict::Refused(Outcome::Final, CM_V40_REFUSAL.to_owned());
    }
    Verdict::Admitted
}

/// The final refusal of a Dolby Vision file whose manifest would carry no look: the player adds
/// nothing else to the colorist's RPUs. `rpu_import`: the run imports an `RPU.bin` (`--rpu`),
/// which has no look.
/// True when the flags alone leave the manifest without a look: an `--rpu` import, `--look off`
/// or `--cm-version v29`.
pub(super) fn flags_leave_no_look(args: &Args, rpu_import: bool) -> bool {
    rpu_import || args.look == Some(LookChoice::Off) || args.cm_version == CmVersion::V29
}

pub(super) fn no_look_refusal(args: &Args, rpu_import: bool) -> String {
    let why = if rpu_import {
        "an --rpu import has none"
    } else if args.look == Some(LookChoice::Off) {
        "--look off turns it off"
    } else if args.cm_version == CmVersion::V29 {
        "a --cm-version v29 manifest has none"
    } else {
        "this run has none"
    };
    format!("The manifest of a Dolby Vision file carries only the look, and {why}.")
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use dovi_rpu_builder::{CmVersion, L1};

    use super::*;
    use crate::look::avg_target;

    fn refused(verdict: Option<Verdict>) -> (Outcome, String) {
        match verdict {
            Some(Verdict::Refused(outcome, reason)) => {
                assert!(!reason.contains('\n'), "one reason line: {reason}");
                (outcome, reason)
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn the_record_admits_profile_8_1_and_profile_7_only() {
        for (profile, id) in [(7, Some(6)), (7, None), (8, Some(1))] {
            assert_eq!(judge_record(Some(profile), id), None, "{profile} {id:?}");
        }
        for (profile, id, needle) in [
            (Some(5), Some(0), "Profile 5 has no HDR10 base layer"),
            (Some(8), Some(4), "compatibility ID 4 is not covered"),
            (Some(8), Some(2), "compatibility ID 2 is not covered"),
            (Some(8), Some(0), "compatibility ID 0 is not covered"),
            (Some(8), None, "without a compatibility ID"),
            (Some(4), Some(2), "Profile 4 is not covered"),
            (None, None, "states no profile"),
        ] {
            let (outcome, reason) = refused(judge_record(profile, id));
            assert_eq!(outcome, Outcome::Final, "{profile:?} {id:?}");
            assert!(reason.contains(needle), "{reason}");
        }
    }

    #[test]
    fn the_rpu_sample_refuses_cm_v40_and_other_profiles_and_an_unread_sample_is_not_final() {
        let sample = |profile, cm_v40| Some(RpuSample { profile, cm_v40 });
        assert_eq!(judge_sample(Some(8), sample(8, false)), Verdict::Admitted);
        assert_eq!(judge_sample(Some(7), sample(7, false)), Verdict::Admitted);
        // A Profile 8 record over Profile 7 MEL RPUs converts on the MEL path; admitted too.
        assert_eq!(judge_sample(Some(8), sample(7, false)), Verdict::Admitted);

        for profile in [7, 8] {
            let (outcome, reason) = refused(Some(judge_sample(Some(8), sample(profile, true))));
            assert_eq!(outcome, Outcome::Final);
            assert_eq!(reason, CM_V40_REFUSAL);
        }
        let (outcome, reason) = refused(Some(judge_sample(Some(8), sample(5, false))));
        assert_eq!(outcome, Outcome::Final);
        assert!(
            reason.contains("Profile 8, but the RPUs are Profile 5"),
            "{reason}"
        );
        let (outcome, reason) = refused(Some(judge_sample(Some(8), None)));
        assert_eq!(outcome, Outcome::Refused);
        assert!(reason.contains("CM version is unknown"), "{reason}");
    }

    #[test]
    fn a_missing_record_is_final_only_when_mediainfo_names_no_dolby_vision() {
        let (outcome, reason) = refused(Some(no_record(false)));
        assert_eq!(outcome, Outcome::Final);
        assert!(
            reason.contains("no Dolby Vision configuration record"),
            "{reason}"
        );
        let (outcome, reason) = refused(Some(no_record(true)));
        assert_eq!(outcome, Outcome::Refused);
        assert!(reason.contains("update FFmpeg"), "{reason}");
    }

    #[test]
    fn the_no_look_refusal_names_what_turned_the_look_off() {
        let args = |argv: &[&str]| {
            let mut full = vec!["mkvdovi"];
            full.extend_from_slice(argv);
            Args::try_parse_from(full).unwrap()
        };
        for (argv, rpu_import, needle) in [
            (&["--look", "off"][..], false, "--look off turns it off"),
            (&["--cm-version", "v29"][..], false, "--cm-version v29"),
            (&[][..], true, "--rpu import"),
            (&[][..], false, "this run has none"),
        ] {
            let reason = no_look_refusal(&args(argv), rpu_import);
            assert!(reason.contains(needle), "{argv:?}: {reason}");
            assert!(!reason.contains('\n'));
        }
    }

    /// The look's mid-tone lift of a shot whose measured mean is `m`:
    /// `max(m, round_ties_even(595 + 0.51 m)) - m`, written out from docs/LOOK.md rather than
    /// through `look::avg_target`.
    fn lift_by_formula(m: u16) -> i32 {
        let mapped = (595.0 + 0.51 * f64::from(m)).round_ties_even() as i32;
        mapped.max(i32::from(m)) - i32::from(m)
    }

    /// The NuvioTV fork derives the look's mid-tone lift for a Dolby Vision file's own L1 from
    /// manifest version 1 as it is (fork DV8.5). For every shot,
    /// `written + look.shots.l3.avg[i] - shots.avg[i] = avg_target(m) - m`, where `written` is
    /// the generator's clamped L1 average (`L1::clamped` with `rpu.l1_avg_pq_cm_version`) and the
    /// JSON L3 offset is signed. Pinned on a manifest mkvdovi wrote, the fork's `hdr10_81_look`
    /// fixture (`mkvdovi manifest --look auto` at cacc0af), so a change to the written-average
    /// rule fails here first.
    #[test]
    fn a_manifest_l3_average_carries_the_written_average_to_the_looks_target() {
        let text = include_str!("../../../tests/fixtures/manifest/hdr10_81_look.dvmanifest.json");
        let json: serde_json::Value = serde_json::from_str(text).unwrap();
        let column = |value: &serde_json::Value| -> Vec<i64> {
            value
                .as_array()
                .unwrap()
                .iter()
                .map(|code| code.as_i64().unwrap())
                .collect()
        };
        let (min, avg, max) = (
            column(&json["shots"]["min"]),
            column(&json["shots"]["avg"]),
            column(&json["shots"]["max"]),
        );
        let l3_avg = column(&json["look"]["shots"]["l3"]["avg"]);
        assert_eq!(json["rpu"]["l1_avg_pq_cm_version"], "V29");
        assert_eq!(l3_avg.len(), avg.len());
        let code = |value: i64| u16::try_from(value).unwrap();
        let lifts: Vec<i32> = (0..avg.len())
            .map(|shot| {
                let measured = L1::new(code(min[shot]), code(avg[shot]), code(max[shot]));
                let written = measured.clamped(CmVersion::V29).avg_pq;
                let lift = i32::from(written) + l3_avg[shot] as i32 - avg[shot] as i32;
                assert_eq!(lift, lift_by_formula(measured.avg_pq), "shot {shot}");
                assert_eq!(
                    lift,
                    i32::from(avg_target(measured.avg_pq)) - i32::from(measured.avg_pq),
                    "shot {shot}"
                );
                lift
            })
            .collect();
        // Shot 0: the CM v2.9 floor writes 819, L3 adds 138, the mean is 709: lift 248. Shot 1 is
        // above 1214, where the look keeps the mean: lift 0.
        assert_eq!((avg[0], l3_avg[0], lifts[0]), (709, 138, 248));
        assert_eq!(lifts[1], 0);

        // The player's parser stores the offset with its 2048 bias: the fork reads `avg_pq_offset -
        // 2048`, the same signed value.
        let manifest = dovi_rpu_builder::manifest::PlaybackManifest::parse(text).unwrap();
        for (shot, &signed) in l3_avg.iter().enumerate() {
            let parsed = manifest.shot_trims(shot).unwrap().l3.unwrap();
            assert_eq!(i64::from(parsed.avg_pq_offset) - 2048, signed);
        }
    }
}
