//! The look file of `--look FILE` (version 1): the controls of a graded look as JSON.
//!
//! ```json
//! {"version": 1,
//!  "dark_weight": {"full_at_nits": 6, "none_at_nits": 30},
//!  "target_100": {"gamma": {"bright": 0.10, "dark": 0.18}, "saturation": {"bright": 0.06, "dark": 0.06}},
//!  "target_600": {"gamma": {"bright": 0.0, "dark": 0.10}, "saturation": {"bright": 0.06, "dark": 0.04}}}
//! ```
//!
//! That is `auto` ([`LookParams::AUTO`]). L3 is not configurable. Unknown fields are refused.

use std::path::Path;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{gamma_code, unit_code, Control, DarkWeight, LookParams, TargetLook};

/// The only look file version.
pub const VERSION: u32 = 1;

/// Hex digits of the file's SHA-256 that name it in the resume fingerprint and the record.
const HASH_DIGITS: usize = 12;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LookFile {
    version: u32,
    dark_weight: DarkWeight,
    target_100: TargetLook,
    target_600: TargetLook,
}

/// A loaded look file: its controls and the first 12 hex digits of the SHA-256 of its bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub params: LookParams,
    pub sha256: String,
}

/// Reads `path` once, hashes those bytes and checks them as a version 1 look file. The error
/// says why the file cannot be used.
pub fn load(path: &Path) -> Result<Loaded, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("cannot be read ({error})"))?;
    let params = parse(&bytes)?;
    let digest = Sha256::digest(&bytes);
    let sha256: String = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
        .chars()
        .take(HASH_DIGITS)
        .collect();
    Ok(Loaded { params, sha256 })
}

/// The controls of a version 1 look file, or why it is not one.
pub fn parse(bytes: &[u8]) -> Result<LookParams, String> {
    let file: LookFile =
        serde_json::from_slice(bytes).map_err(|error| format!("is not a look file ({error})"))?;
    if file.version != VERSION {
        return Err(format!(
            "has version {}, and this mkvdovi reads version {VERSION}",
            file.version
        ));
    }
    let DarkWeight {
        full_at_nits,
        none_at_nits,
    } = file.dark_weight;
    if !(0.0 <= full_at_nits && full_at_nits < none_at_nits) {
        return Err(format!(
            "needs 0 <= dark_weight.full_at_nits < dark_weight.none_at_nits, not {full_at_nits} and {none_at_nits}"
        ));
    }
    for (name, target) in [
        ("target_100", &file.target_100),
        ("target_600", &file.target_600),
    ] {
        check_control(name, "gamma", target.gamma, |gamma| {
            (gamma > -2.0).then(|| gamma_code(gamma))
        })?;
        check_control(name, "saturation", target.saturation, |value| {
            Some(unit_code(value))
        })?;
    }
    Ok(LookParams {
        dark_weight: file.dark_weight,
        target_100: file.target_100,
        target_600: file.target_600,
    })
}

/// Both ends of `control` must give a code in 0..=4095 (`code` returns `None` for a value that
/// gives none). The value at a weight between the ends lies between them.
fn check_control(
    target: &str,
    name: &str,
    control: Control,
    code: impl Fn(f64) -> Option<f64>,
) -> Result<(), String> {
    for (end, value) in [("bright", control.bright), ("dark", control.dark)] {
        match code(value) {
            Some(code) if (0.0..=4095.0).contains(&code) => {}
            _ => {
                return Err(format!(
                    "{target}.{name}.{end} = {value} gives no code in 0..4095"
                ))
            }
        }
    }
    Ok(())
}
