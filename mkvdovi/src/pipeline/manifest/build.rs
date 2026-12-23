//! Assembling the [`PlaybackManifest`] from a checked pair, the settled RPU inputs, the shots with
//! the look's trims and the source identity, and the coverage class; or, for an imported
//! `RPU.bin`, from the AU table and what the file was proven to carry.

use std::path::Path;

use anyhow::{bail, Context, Result};
use dovi84_composer::Composer;
use dovi_rpu_builder::manifest::{
    Aus, Coverage, L1Policy, ManifestLook, ManifestShot, PlaybackManifest, Producer, QualityClass,
    Source, Track, PQ_MAPPING,
};
use dovi_rpu_builder::{ExtraShot, ExtraShots, Profile, RpuParams};
use serde_json::{Map, Value};

use super::au_table::{AuTable, Pair, TableSource, TableTrack, AU_TABLE_VERSION};
use super::identity::FileIdentity;
use crate::metadata::{self, L1Sidecar};
use crate::pipeline::config::Settled;

/// Sidecar fields besides `analysis` that the manifest's `analysis` object copies: the crop and
/// the peak and denoise settings.
const PROVENANCE_KEYS: [&str; 7] = [
    "crop",
    "peak_domain",
    "peak_estimator",
    "peak_source",
    "peak_percentile",
    "min_percentile",
    "denoise_mode",
];

/// The analyzer settings of a `full` coverage range: the defaults mkvdovi analyzes with (it passes
/// no scene, peak or denoise flag; `hdr_analyzer_mvp/src/cli.rs`), at full resolution on every
/// frame. Text values, then numeric ones.
const FULL_TEXT: [(&str, &str); 4] = [
    ("peak_domain", "max-rgb"),
    ("peak_estimator", "max"),
    ("peak_source", "max"),
    ("denoise_mode", "off"),
];
const FULL_NUMBERS: [(&str, f64); 4] = [
    ("downscale", 1.0),
    ("sample_rate", 1.0),
    ("peak_percentile", 99.99),
    ("min_percentile", 0.1),
];
const FULL_SCENE_TEXT: [(&str, &str); 2] = [("detector", "global"), ("metric", "hist")];
const FULL_SCENE_NUMBERS: [(&str, f64); 2] = [("threshold", 3.0), ("min_length", 12.0)];

/// Everything the manifest is built from.
pub(super) struct Inputs<'a> {
    pub(super) file_name: String,
    pub(super) identity: FileIdentity,
    pub(super) pair: &'a Pair,
    pub(super) sidecar: &'a L1Sidecar,
    pub(super) settled: &'a Settled,
    pub(super) trim_targets: &'a [u32],
    pub(super) hlg_composer: Option<Composer>,
    /// The sidecar's shots ([`metadata::sidecar_shots`]) with the trims the look phase gave them,
    /// as the conversion's `extra.json` gets them.
    pub(super) shots: ExtraShots,
    /// The look's name when the look phase applied one; `None`: no look, the shots carry no trims.
    pub(super) look: Option<String>,
}

pub(super) fn manifest(inputs: &Inputs<'_>) -> Result<PlaybackManifest> {
    let table = &inputs.pair.table;
    let rpu = rpu(inputs.settled, inputs.trim_targets, inputs.hlg_composer)?;
    let pictures = table.aus.picture_count();
    let extra = &inputs.shots;
    if extra.length != pictures {
        bail!(
            "the sidecar's shots cover {} pictures, the AU table has {pictures}",
            extra.length
        );
    }
    let shots = manifest_shots(&extra.shots);
    let look = inputs.look.clone().map(|name| ManifestLook {
        name,
        shots: extra.shots.iter().map(|shot| shot.trims.clone()).collect(),
    });
    let analysis = analysis(&inputs.pair.sidecar, &table.scene)?;
    let class = quality_class(&analysis);
    assemble(Parts {
        file_name: &inputs.file_name,
        identity: &inputs.identity,
        table,
        sidecar: Some((
            u64::from(inputs.sidecar.version),
            inputs.pair.sidecar_sha256.clone(),
        )),
        rpu_bin_sha256: None,
        analysis,
        rpu,
        shots,
        look,
        class,
    })
}

/// The starts and the L1 of `shots`.
pub(super) fn manifest_shots(shots: &[ExtraShot]) -> Vec<ManifestShot> {
    shots
        .iter()
        .map(|shot| ManifestShot {
            start: shot.start,
            l1: shot.l1,
        })
        .collect()
}

/// Everything an imported `RPU.bin` manifest is built from (ROADMAP P15.4): the shots and the
/// parameters read from the file, which the caller has proven reproduce it byte for byte.
pub(super) struct Imported<'a> {
    pub(super) file_name: String,
    pub(super) identity: FileIdentity,
    pub(super) table: &'a AuTable,
    pub(super) rpu_bin_sha256: String,
    pub(super) rpu: RpuParams,
    pub(super) shots: Vec<ManifestShot>,
    /// The composer an 8.4 file carries; `None` for 8.1.
    pub(super) hlg_composer: Option<Composer>,
}

/// The `rpu-bin` manifest: no sidecar, so `analysis` states only the luminance mapping the
/// parameters imply, and the coverage is `approximate` (how the L1 was measured is unknown).
pub(super) fn imported(inputs: Imported<'_>) -> Result<PlaybackManifest> {
    let mapping = inputs
        .hlg_composer
        .map_or(PQ_MAPPING, Composer::luminance_mapping);
    let mut analysis = Map::new();
    analysis.insert("luminance_mapping".to_owned(), Value::from(mapping));
    assemble(Parts {
        file_name: &inputs.file_name,
        identity: &inputs.identity,
        table: inputs.table,
        sidecar: None,
        rpu_bin_sha256: Some(inputs.rpu_bin_sha256),
        analysis,
        rpu: inputs.rpu,
        shots: inputs.shots,
        // An import reproduces RPUs without trims (`--look off`); it has no look.
        look: None,
        class: QualityClass::Approximate,
    })
}

/// What differs between a measured and an imported manifest; the rest comes from the table and
/// the source identity.
struct Parts<'a> {
    file_name: &'a str,
    identity: &'a FileIdentity,
    table: &'a AuTable,
    /// The L1 sidecar's version and digest, for measured shots.
    sidecar: Option<(u64, String)>,
    rpu_bin_sha256: Option<String>,
    analysis: Map<String, Value>,
    rpu: RpuParams,
    shots: Vec<ManifestShot>,
    look: Option<ManifestLook>,
    class: QualityClass,
}

fn assemble(parts: Parts<'_>) -> Result<PlaybackManifest> {
    let table = parts.table;
    let l1_policy = if parts.rpu_bin_sha256.is_some() {
        L1Policy::RpuBin
    } else {
        L1Policy::Measured
    };
    let (sidecar_version, sidecar_sha256) = parts.sidecar.unzip();
    let manifest = PlaybackManifest {
        producer: Producer {
            mkvdovi_version: env!("CARGO_PKG_VERSION").to_owned(),
            analyzer_version: table.analyzer_version.clone(),
            sidecar_version,
            au_table_version: AU_TABLE_VERSION,
            rpu_builder_version: dovi_rpu_builder::VERSION.to_owned(),
            sidecar_sha256,
            rpu_bin_sha256: parts.rpu_bin_sha256,
        },
        source: source(parts.file_name, parts.identity, &table.source),
        track: track(&table.track),
        aus: Aus {
            pts: table.aus.pts(),
            size: table.aus.size.clone(),
            non_picture: table.aus.non_picture.clone(),
            irap_crc32: table.aus.irap_crc32.clone(),
        },
        leading_skipped: table.leading_skipped,
        analysis: parts.analysis,
        rpu: parts.rpu,
        l1_policy,
        shots: parts.shots,
        coverage: vec![Coverage {
            start: 0,
            end: table.aus.picture_count(),
            class: parts.class,
        }],
        look: parts.look,
    };
    manifest
        .validate()
        .map_err(|error| anyhow::anyhow!("the manifest does not validate: {error}"))?;
    Ok(manifest)
}

/// The manifest's name for the film at `path`.
pub(super) fn file_name(path: &str) -> String {
    let name = Path::new(path).file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

pub(super) fn source(file_name: &str, identity: &FileIdentity, table: &TableSource) -> Source {
    Source {
        file_name: file_name.to_owned(),
        size_bytes: identity.size_bytes,
        head_sha256: table.head_sha256.clone(),
        tail_sha256: table.tail_sha256.clone(),
        lookup_key: identity.lookup_key(),
    }
}

pub(super) fn track(table: &TableTrack) -> Track {
    Track {
        container: table.container.clone(),
        codec: table.codec.clone(),
        width: table.width,
        height: table.height,
        codec_private_sha256: table.codec_private_sha256.clone(),
        time_base: (table.time_base[0], table.time_base[1]),
    }
}

/// The RPU parameters `extra.json` gets ([`metadata::rpu_params`]), with the 8.4 composer named:
/// `extra.json` carries the preset because `generate_rpu` installs the selected composer
/// afterwards, and a player has no such step.
pub(super) fn rpu(
    settled: &Settled,
    trim_targets: &[u32],
    hlg_composer: Option<Composer>,
) -> Result<RpuParams> {
    let mut params = metadata::rpu_params(
        settled.dv_profile,
        &settled.static_meta,
        trim_targets,
        settled.cm_v40_config.as_ref(),
        settled.level5_offsets,
        true,
    )?;
    if let Profile::P84 { composer } = &mut params.profile {
        let selected = hlg_composer.context("a Profile 8.4 manifest needs the HLG composer")?;
        *composer = selected.into();
    }
    Ok(params)
}

/// The manifest's `analysis` object: the sidecar's `analysis` fields (sampling, `gpu`, `no_crop`,
/// `luminance_mapping`), its crop and peak and denoise settings, and the table's scene settings.
/// Only what the files state; nothing is filled in.
pub(super) fn analysis(sidecar: &Value, scene: &Value) -> Result<Map<String, Value>> {
    let mut analysis = sidecar
        .get("analysis")
        .and_then(Value::as_object)
        .cloned()
        .context("the sidecar has no analysis provenance")?;
    for key in PROVENANCE_KEYS {
        if let Some(value) = sidecar.get(key) {
            analysis.insert(key.to_owned(), value.clone());
        }
    }
    analysis.insert("scene".to_owned(), scene.clone());
    Ok(analysis)
}

/// `full` when the analysis ran with every setting of a default mkvdovi analysis (full
/// resolution, every frame, crop detection on, the default scene, peak and denoise settings);
/// `approximate` otherwise, also when a setting is missing or only a part of the pictures was
/// measured (`sampling`, the light measurement).
pub(super) fn quality_class(analysis: &Map<String, Value>) -> QualityClass {
    let text_is = |map: &Map<String, Value>, key: &str, value: &str| {
        map.get(key).and_then(Value::as_str) == Some(value)
    };
    let number_is = |map: &Map<String, Value>, key: &str, value: f64| {
        map.get(key).and_then(Value::as_f64) == Some(value)
    };
    let scene = analysis.get("scene").and_then(Value::as_object);
    let full = !analysis.contains_key("sampling")
        && FULL_TEXT
            .iter()
            .all(|&(key, value)| text_is(analysis, key, value))
        && FULL_NUMBERS
            .iter()
            .all(|&(key, value)| number_is(analysis, key, value))
        && analysis.get("no_crop").and_then(Value::as_bool) == Some(false)
        && scene.is_some_and(|scene| {
            FULL_SCENE_TEXT
                .iter()
                .all(|&(key, value)| text_is(scene, key, value))
                && FULL_SCENE_NUMBERS
                    .iter()
                    .all(|&(key, value)| number_is(scene, key, value))
        });
    if full {
        QualityClass::Full
    } else {
        QualityClass::Approximate
    }
}
