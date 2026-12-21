//! The reference and candidate playback manifests (docs/DISPLAY_PREVIEW_PLAN.md section 1).
//!
//! Each is parsed by `PlaybackManifest::parse` (which validates it in full) and must be what
//! version 1 of this tool covers: measured L1 for a Profile 8.1 CM v4.0 RPU of a PQ source.
//! Every candidate must describe the same source, track, AU table, analysis, RPU settings,
//! shots with their measured L1 and coverage as the reference, so the variants differ in their
//! look only. The look guard (`--expect-look`) runs here, before any decoding.
//!
//! [`shot_codes`] reads each shot's codes once, by field name: the measured L1, the L1 the
//! generator writes (`L1::clamped` with `rpu.l1_avg_pq_cm_version`, V29 inside a V40 RPU as
//! mkvdovi writes it), and each variant's trims, with the L3 offsets signed (the builder's 2048
//! bias removed) and a missing block kept apart from a neutral one.

use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use dovi_rpu_builder::manifest::{L1Policy, PlaybackManifest, QualityClass, PQ_MAPPING};
use dovi_rpu_builder::{CmVersion, L2Trim, L8Trim, Profile, L1};

use crate::preview::identity::sha256_hex;

/// One manifest and its place in the comparison.
#[derive(Clone, Debug)]
pub struct Variant {
    /// `reference` or `candidate-<n>`, also the output folder name.
    pub label: String,
    pub path: PathBuf,
    pub sha256: String,
    pub manifest: PlaybackManifest,
}

impl Variant {
    /// The look's name (`auto`, `l3`, `file:<hash prefix>`), `off` without a look.
    pub fn look(&self) -> &str {
        self.manifest
            .look
            .as_ref()
            .map_or("off", |look| look.name.as_str())
    }
}

/// Reads, parses and checks one manifest.
pub fn read_variant(label: &str, path: &Path) -> Result<Variant> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("reading the {label} manifest {}", path.display()))?;
    let text = std::str::from_utf8(&bytes)
        .with_context(|| format!("the {label} manifest {} is not UTF-8", path.display()))?;
    let manifest = PlaybackManifest::parse(text)
        .with_context(|| format!("parsing the {label} manifest {}", path.display()))?;
    check_supported(&manifest)
        .with_context(|| format!("the {label} manifest {}", path.display()))?;
    Ok(Variant {
        label: label.to_owned(),
        path: path.to_path_buf(),
        sha256: sha256_hex(&bytes),
        manifest,
    })
}

/// What version 1 of this tool covers.
pub fn check_supported(manifest: &PlaybackManifest) -> Result<()> {
    match manifest.rpu.profile {
        Profile::P81 { .. } => {}
        Profile::P84 { .. } => {
            bail!("is Profile 8.4 (HLG); display_preview covers Profile 8.1 HDR10 manifests only")
        }
    }
    ensure!(
        manifest.rpu.cm_version() == CmVersion::V40,
        "has a CM v2.9 RPU; display_preview compares CM v4.0 manifests, the ones that carry a look"
    );
    ensure!(
        manifest.l1_policy == L1Policy::Measured,
        "carries the L1 of an imported RPU.bin (l1_policy rpu-bin); display_preview compares measured manifests"
    );
    let mapping = manifest.luminance_mapping()?;
    ensure!(
        mapping == PQ_MAPPING,
        "was measured through '{mapping}', not PQ"
    );
    Ok(())
}

/// The fields every manifest of one comparison shares, by name.
fn differences(reference: &PlaybackManifest, other: &PlaybackManifest) -> Vec<&'static str> {
    let checks = [
        ("source", reference.source == other.source),
        ("track", reference.track == other.track),
        ("aus", reference.aus == other.aus),
        (
            "leading_skipped",
            reference.leading_skipped == other.leading_skipped,
        ),
        ("analysis", reference.analysis == other.analysis),
        ("rpu", reference.rpu == other.rpu),
        ("l1_policy", reference.l1_policy == other.l1_policy),
        ("shots", reference.shots == other.shots),
        ("coverage", reference.coverage == other.coverage),
    ];
    checks
        .into_iter()
        .filter(|(_, same)| !same)
        .map(|(name, _)| name)
        .collect()
}

/// Refuses a candidate that does not describe the reference's source and measurements.
pub fn check_same(reference: &Variant, other: &Variant) -> Result<()> {
    let differ = differences(&reference.manifest, &other.manifest);
    ensure!(
        differ.is_empty(),
        "the {} manifest {} differs from the reference {} in {}: every manifest of one \
         comparison must come from the same source and measurements (`mkvdovi manifest` with \
         another --look and the same analysis)",
        other.label,
        other.path.display(),
        reference.path.display(),
        differ.join(", ")
    );
    Ok(())
}

/// `--expect-look`: once per candidate, in order, each equal to the candidate's look name.
pub fn check_expected_looks(candidates: &[Variant], expected: &[String]) -> Result<()> {
    if expected.is_empty() {
        return Ok(());
    }
    ensure!(
        expected.len() == candidates.len(),
        "--expect-look is given {} times for {} candidates; give it once per candidate, in order",
        expected.len(),
        candidates.len()
    );
    for (candidate, expected) in candidates.iter().zip(expected) {
        ensure!(
            candidate.look() == expected,
            "the {} manifest {} carries look '{}', not the expected '{}': it is not an \
             evaluation of the requested look (the manifest was written with another --look, or \
             by an mkvdovi that replaced an unusable look file with auto)",
            candidate.label,
            candidate.path.display(),
            candidate.look(),
            expected
        );
    }
    Ok(())
}

/// Every picture must carry manifest L1; an approximate range is reported.
pub fn check_coverage(manifest: &PlaybackManifest) -> Result<Vec<String>> {
    let pictures = manifest.aus.picture_count();
    let mut next = 0;
    let mut warnings = Vec::new();
    for range in &manifest.coverage {
        ensure!(
            range.start == next,
            "the manifest's coverage leaves stream frames {next}..{} without L1",
            range.start
        );
        if range.class == QualityClass::Approximate {
            warnings.push(format!(
                "stream frames {}..{} carry approximate L1 (non-default analysis settings)",
                range.start, range.end
            ));
        }
        next = range.end;
    }
    ensure!(
        next == pictures,
        "the manifest's coverage ends at stream frame {next} of {pictures}"
    );
    Ok(warnings)
}

/// The active area, in full-resolution pixels (the sidecar's `crop`, `crop_space` full).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Crop {
    /// Written without `x + width`, so a hand-built crop near `usize::MAX` cannot overflow.
    pub fn contains(&self, x: usize, y: usize) -> bool {
        x.checked_sub(self.x).is_some_and(|dx| dx < self.width)
            && y.checked_sub(self.y).is_some_and(|dy| dy < self.height)
    }

    pub fn pixels(&self) -> usize {
        self.width * self.height
    }
}

/// `analysis.crop`, inside the track.
pub fn crop(manifest: &PlaybackManifest) -> Result<Crop> {
    let crop = manifest
        .analysis
        .get("crop")
        .and_then(|value| value.as_object());
    let Some(crop) = crop else {
        bail!("the manifest's analysis has no crop, so letterbox bars cannot be excluded");
    };
    let field = |name: &str| -> Result<usize> {
        let value = crop.get(name).and_then(serde_json::Value::as_u64);
        let value = value.with_context(|| format!("analysis.crop.{name} is not an integer"))?;
        usize::try_from(value).context("crop too large")
    };
    let crop = Crop {
        x: field("x")?,
        y: field("y")?,
        width: field("width")?,
        height: field("height")?,
    };
    let (width, height) = (
        manifest.track.width as usize,
        manifest.track.height as usize,
    );
    // Checked sums: a corrupt manifest's offset near `usize::MAX` must fail here, not panic or
    // wrap past the bounds check.
    let inside = |start: usize, size: usize, limit: usize| {
        size > 0 && start.checked_add(size).is_some_and(|end| end <= limit)
    };
    ensure!(
        inside(crop.x, crop.width, width) && inside(crop.y, crop.height, height),
        "analysis.crop {crop:?} does not lie inside the {width}x{height} track"
    );
    Ok(crop)
}

/// Signed L3 offsets in 12-bit PQ codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct L3Signed {
    pub min: i32,
    pub avg: i32,
    pub max: i32,
}

/// One variant's trims on one shot, as read: never applied in open mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trims {
    /// `None`: the look writes no L3 (no block), unlike a neutral L3 of zeros.
    pub l3: Option<L3Signed>,
    pub l8: Vec<L8Trim>,
    pub l2: Vec<L2Trim>,
}

/// One shot's codes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShotCodes {
    pub start: u64,
    pub end: u64,
    pub measured: L1,
    /// What the generator writes: [`L1::clamped`] with `rpu.l1_avg_pq_cm_version`.
    pub written: L1,
    /// Per variant, in variant order.
    pub trims: Vec<Trims>,
}

fn signed(code: u16) -> i32 {
    i32::from(code) - 2048
}

/// The codes of every shot; the variants share their shots (`check_same`).
pub fn shot_codes(variants: &[Variant]) -> Vec<ShotCodes> {
    let reference = &variants[0].manifest;
    let pictures = reference.aus.picture_count();
    let avg_cm_version = reference.rpu.l1_avg_pq_cm_version;
    reference
        .shots
        .iter()
        .enumerate()
        .map(|(index, shot)| ShotCodes {
            start: shot.start,
            end: reference
                .shots
                .get(index + 1)
                .map_or(pictures, |next| next.start),
            measured: shot.l1,
            written: shot.l1.clamped(avg_cm_version),
            trims: variants
                .iter()
                .map(|variant| {
                    let trims = variant
                        .manifest
                        .shot_trims(index)
                        .expect("shot_trims covers every shot");
                    Trims {
                        l3: trims.l3.map(|l3| L3Signed {
                            min: signed(l3.min_pq_offset),
                            avg: signed(l3.avg_pq_offset),
                            max: signed(l3.max_pq_offset),
                        }),
                        l8: trims.l8.clone(),
                        l2: trims.l2.clone(),
                    }
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
#[path = "inputs_tests.rs"]
mod tests;
