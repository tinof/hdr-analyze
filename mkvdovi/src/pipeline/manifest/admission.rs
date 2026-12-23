//! What `mkvdovi manifest` checks before any analysis or file write: its tools and the input.

use std::path::Path;

use anyhow::{Context, Result};
use dovi84_composer::Composer;

use super::au_table::AU_TABLE_CAPABILITY;
use super::identity::is_matroska;
use super::{dolby_vision, Outcome};
use crate::cli::Args;
use crate::external;
use crate::film::{Address, Film};
use crate::metadata::{self, HdrFormat};
use crate::pipeline::analyzer::analyzer_executable;
use crate::progress;

/// What the analyzer's `--help` names when it has `--light` (`hdr_analyzer_mvp/src/cli.rs`).
const LIGHT_CAPABILITY: &str = "light-measurement-v1";

/// Why the tools a manifest needs are not all there. MediaInfo and `dovi_tool` take part in the
/// format detection: without them a Dolby Vision or HDR10+ input could pass as plain HDR10, and a
/// manifest for it would describe the wrong stream. `dovi_tool` also reads a Dolby Vision file's
/// RPUs for their CM version.
pub(super) fn missing_tool() -> Option<String> {
    for tool in ["mediainfo", "dovi_tool"] {
        if external::find_tool(tool).is_none() {
            return Some(format!(
                "mkvdovi manifest needs '{tool}' in PATH to tell Dolby Vision and HDR10+ inputs from HDR10 and HLG."
            ));
        }
    }
    None
}

/// What [`admit_input`] admitted.
#[derive(Debug, Clone, Copy)]
pub(super) struct Admitted {
    /// The format the manifest measures: a Dolby Vision file's is its HDR10 base layer's.
    pub(super) hdr_type: HdrFormat,
    /// The HLG composer, `None` for PQ.
    pub(super) hlg_composer: Option<Composer>,
    /// A Dolby Vision file (`dolby_vision`, WS4.9), whose manifest must carry a look.
    pub(super) dolby_vision: bool,
}

/// Why a run ends without a manifest.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Refusal {
    pub(super) outcome: Outcome,
    /// Empty when it is printed already.
    pub(super) reason: String,
}

impl Refusal {
    /// A refusal that another run may not meet.
    pub(super) fn new(reason: impl Into<String>) -> Self {
        Self {
            outcome: Outcome::Refused,
            reason: reason.into(),
        }
    }

    /// One whose reason a phase has printed already.
    pub(super) fn printed() -> Self {
        Self::new(String::new())
    }
}

/// The options of a run that decide what is admitted, besides the conversion's.
#[derive(Debug, Clone, Copy)]
pub(super) struct Wanted {
    /// `--rpu`: the shots come from an `RPU.bin`.
    pub(super) rpu_import: bool,
    /// `--live-dir`.
    pub(super) live: bool,
    /// `--light`.
    pub(super) light: bool,
}

/// The checks before any analysis or file write: Matroska, a format the manifest covers, the
/// colour contracts the conversion applies, and an analyzer that writes the AU table and knows the
/// options this run needs. A read through the address that failed is the refusal whatever the
/// checks made of it: it proves nothing about the film, so it must never give a final one.
pub(super) fn admit_input(
    film: Film<'_>,
    args: &Args,
    wanted: Wanted,
) -> Result<Result<Admitted, Refusal>> {
    let input_file = film.path();
    let input = Path::new(input_file);
    if !input.is_file() {
        return Ok(Err(Refusal::new(format!(
            "Input file not found: {input_file}"
        ))));
    }
    // From the path, whose first MiB is always there, and before MediaInfo sees the address:
    // MediaInfo opens what a playlist names.
    if !is_matroska(input).with_context(|| format!("cannot read {input_file}"))? {
        return Ok(Err(Refusal::new(
            "The playback manifest covers Matroska input only (version 1); this file is not Matroska.",
        )));
    }
    let admitted = admit_film(film, args, wanted);
    if let Some(failure) = film.address().and_then(Address::failure) {
        return Ok(Err(Refusal::new(format!("{failure}."))));
    }
    Ok(admitted.and_then(|admitted| check_analyzer(film, wanted).map(|()| admitted)))
}

/// The checks of [`admit_input`] on the film's content.
fn admit_film(film: Film<'_>, args: &Args, wanted: Wanted) -> Result<Admitted, Refusal> {
    let detected = metadata::check_hdr_format(film);
    let (hdr_type, dolby_vision) = match detected {
        HdrFormat::Hlg | HdrFormat::Hdr10Unsupported | HdrFormat::Hdr10WithMeasurements => {
            (detected, false)
        }
        other => match dolby_vision::admit(film, other) {
            // The base layer is HDR10, measured on the container as `--mdfix` measures it.
            dolby_vision::Verdict::Admitted => (HdrFormat::Hdr10WithMeasurements, true),
            dolby_vision::Verdict::Refused(outcome, reason) => {
                return Err(Refusal { outcome, reason });
            }
            dolby_vision::Verdict::NotDolbyVision => {
                return Err(Refusal::new(format!(
                    "The playback manifest covers HDR10, HLG and Dolby Vision Profile 8.1 and 7 input; this file is {}.{}",
                    other.name(),
                    refusal_hint(other)
                )));
            }
        },
    };
    if wanted.light && !dolby_vision {
        return Err(Refusal::new(format!(
            "--light measures Dolby Vision films with CM v2.9 RPUs only, and this file is {}; run without --light.",
            if hdr_type == HdrFormat::Hlg { "HLG" } else { "HDR10" }
        )));
    }
    // Flags that leave a Dolby Vision file's manifest without a look are final whatever the
    // analyzer can do, so they are refused before its capabilities are asked.
    if dolby_vision && dolby_vision::flags_leave_no_look(args, wanted.rpu_import) {
        return Err(Refusal {
            outcome: Outcome::Final,
            reason: dolby_vision::no_look_refusal(args, wanted.rpu_import),
        });
    }
    if dolby_vision && wanted.live {
        return Err(Refusal::new(
            "--live-dir covers HDR10 and HLG films only, and this one is Dolby Vision; run without --live-dir.",
        ));
    }
    let hlg_composer = (hdr_type == HdrFormat::Hlg).then_some(args.hlg_composer);
    if hlg_composer.is_some() {
        metadata::check_hlg_colour_contract(film)
            .map_err(Refusal::new)?
            .iter()
            .for_each(|warning| progress::print_warn(warning));
    } else {
        metadata::check_pq_range_contract(film).map_err(Refusal::new)?;
    }
    Ok(Admitted {
        hdr_type,
        hlg_composer,
        dolby_vision,
    })
}

/// The analyzer writes the AU table and knows the options this run passes on.
fn check_analyzer(film: Film<'_>, wanted: Wanted) -> Result<(), Refusal> {
    let analyzer = analyzer_executable();
    if !external::analyzer_lists_option(&analyzer, AU_TABLE_CAPABILITY) {
        return Err(Refusal::new(format!(
            "mkvdovi manifest needs an hdr_analyzer_mvp that writes the AU table ({AU_TABLE_CAPABILITY}), and this analyzer's --help does not name it; rebuild or update hdr_analyzer_mvp."
        )));
    }
    for (flag, needed, option) in [
        ("--read-url", film.address().is_some(), "--read-url"),
        ("--live-dir", wanted.live, "--live-log"),
        ("--light", wanted.light, LIGHT_CAPABILITY),
    ] {
        if needed && !external::analyzer_lists_option(&analyzer, option) {
            return Err(Refusal::new(format!(
                "{flag} needs an hdr_analyzer_mvp whose --help names {option}; rebuild or update hdr_analyzer_mvp."
            )));
        }
    }
    Ok(())
}

/// Once the film is complete: MediaInfo's full answer must say what its quick one said, on which
/// the admission and the RPU parameters rest. Otherwise the refusal is the one a run on the
/// finished film gives, or else names the difference. Nothing to do without an address.
pub(super) fn confirm(film: Film<'_>, args: &Args, wanted: Wanted) -> Result<Option<Refusal>> {
    let answers = match metadata::complete_mediainfo_json(film) {
        Ok(None) => return Ok(None),
        Ok(Some(answers)) => answers,
        Err(error) => return Ok(Some(Refusal::new(format!("{error:#}.")))),
    };
    let differences = metadata::contradictions(&answers.0, &answers.1);
    if differences.is_empty() {
        return Ok(None);
    }
    // From here on the film's answer is the full one.
    Ok(Some(match admit_input(film, args, wanted)? {
        Err(refusal) => refusal,
        Ok(_) => Refusal::new(format!(
            "MediaInfo reads the complete film differently than it did at the start ({}), so it gets no manifest from this run; run again without --read-url.",
            differences.join("; ")
        )),
    }))
}

fn refusal_hint(format: HdrFormat) -> &'static str {
    match format {
        HdrFormat::Hdr10Plus => " The player has its own HDR10+ path.",
        _ => "",
    }
}
