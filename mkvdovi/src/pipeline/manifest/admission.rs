//! What `mkvdovi manifest` checks before any analysis or file write: its tools and the input.

use std::path::Path;

use anyhow::{Context, Result};
use dovi84_composer::Composer;

use super::au_table::AU_TABLE_CAPABILITY;
use super::identity::is_matroska;
use super::{dolby_vision, Outcome};
use crate::cli::Args;
use crate::external;
use crate::metadata::{self, HdrFormat};
use crate::pipeline::analyzer::analyzer_executable;
use crate::progress;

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
pub(super) struct Admitted {
    /// The format the manifest measures: a Dolby Vision file's is its HDR10 base layer's.
    pub(super) hdr_type: HdrFormat,
    /// The HLG composer, `None` for PQ.
    pub(super) hlg_composer: Option<Composer>,
    /// A Dolby Vision file (`dolby_vision`, WS4.9), whose manifest must carry a look.
    pub(super) dolby_vision: bool,
}

/// The checks before any analysis or file write: Matroska, a format the manifest covers, the
/// colour contracts the conversion applies, and an analyzer that writes the AU table. `Err`: the
/// refusal, printed.
pub(super) fn admit_input(
    input_file: &str,
    args: &Args,
    rpu_import: bool,
) -> Result<Result<Admitted, Outcome>> {
    let input = Path::new(input_file);
    if !input.is_file() {
        progress::print_error(&format!("Input file not found: {input_file}"));
        return Ok(Err(Outcome::Refused));
    }
    if !is_matroska(input).with_context(|| format!("cannot read {input_file}"))? {
        progress::print_error(
            "The playback manifest covers Matroska input only (version 1); this file is not Matroska.",
        );
        return Ok(Err(Outcome::Refused));
    }
    let detected = metadata::check_hdr_format(input_file);
    let (hdr_type, dolby_vision) = match detected {
        HdrFormat::Hlg | HdrFormat::Hdr10Unsupported | HdrFormat::Hdr10WithMeasurements => {
            (detected, false)
        }
        other => match dolby_vision::admit(input_file, other) {
            // The base layer is HDR10, measured on the container as `--mdfix` measures it.
            dolby_vision::Verdict::Admitted => (HdrFormat::Hdr10WithMeasurements, true),
            dolby_vision::Verdict::Refused(outcome, reason) => {
                progress::print_error(&reason);
                return Ok(Err(outcome));
            }
            dolby_vision::Verdict::NotDolbyVision => {
                progress::print_error(&format!(
                    "The playback manifest covers HDR10, HLG and Dolby Vision Profile 8.1 and 7 input; this file is {}.{}",
                    other.name(),
                    refusal_hint(other)
                ));
                return Ok(Err(Outcome::Refused));
            }
        },
    };
    // Flags that leave a Dolby Vision file's manifest without a look are final whatever the
    // analyzer can do, so they are refused before its capabilities are asked.
    if dolby_vision && dolby_vision::flags_leave_no_look(args, rpu_import) {
        progress::print_error(&dolby_vision::no_look_refusal(args, rpu_import));
        return Ok(Err(Outcome::Final));
    }
    let hlg_composer = (hdr_type == HdrFormat::Hlg).then_some(args.hlg_composer);
    if hlg_composer.is_some() {
        match metadata::check_hlg_colour_contract(input_file) {
            Ok(warnings) => warnings
                .iter()
                .for_each(|warning| progress::print_warn(warning)),
            Err(refusal) => {
                progress::print_error(&refusal);
                return Ok(Err(Outcome::Refused));
            }
        }
    } else if let Err(refusal) = metadata::check_pq_range_contract(input_file) {
        progress::print_error(&refusal);
        return Ok(Err(Outcome::Refused));
    }
    if !external::analyzer_lists_option(&analyzer_executable(), AU_TABLE_CAPABILITY) {
        progress::print_error(&format!(
            "mkvdovi manifest needs an hdr_analyzer_mvp that writes the AU table ({AU_TABLE_CAPABILITY}), and this analyzer's --help does not name it; rebuild or update hdr_analyzer_mvp."
        ));
        return Ok(Err(Outcome::Refused));
    }
    Ok(Ok(Admitted {
        hdr_type,
        hlg_composer,
        dolby_vision,
    }))
}

fn refusal_hint(format: HdrFormat) -> &'static str {
    match format {
        HdrFormat::Hdr10Plus => " The player has its own HDR10+ path.",
        _ => "",
    }
}
