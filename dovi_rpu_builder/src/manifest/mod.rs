//! The playback manifest (`docs/PLAYBACK_MANIFEST.md`, ROADMAP P15): measured per-shot L1 for one
//! encode, with what a player needs to prove, AU by AU, that the manifest describes the stream it
//! plays. mkvdovi writes it ([`PlaybackManifest::to_json`]); the NuvioTV fork reads it
//! ([`PlaybackManifest::parse`]) and asks an [`AuMatcher`] for each AU's L1.
//!
//! A [`LiveManifest`] is the same manifest in parts (`docs/LIVE_MANIFEST.md`), for a player that
//! starts while the analysis still runs.
//!
//! An optional [`ManifestLook`] carries the per-shot L3, L8 and L2 trims of mkvdovi's `--look`
//! (ROADMAP WS4.8); [`PlaybackManifest::shot_trims`] gives a shot's trims for
//! [`RpuBuilder::shot_with_trims`].
//!
//! The parser is strict and never panics: every refusal is [`Error::Manifest`]. A parsed manifest
//! is internally consistent (AU table, shots, coverage, look), its `rpu` builds with
//! [`RpuBuilder::new`], every shot builds with its trims, and its composer matches the mapping the
//! analysis measured through. No digest is computed here: SHA-256 values are compared as hex
//! strings, computed by the producer and the player.
//!
//! [`Error::Manifest`]: crate::Error::Manifest
//! [`RpuBuilder::new`]: crate::RpuBuilder::new
//! [`RpuBuilder::shot_with_trims`]: crate::RpuBuilder::shot_with_trims

mod crc32;
mod json;
mod live;
mod look;
mod matcher;
mod parts;
mod rpu_json;
mod table;
#[cfg(test)]
mod tests;

use dovi84_composer::Composer;
use serde_json::{json, Map, Value};

use self::json::{
    array_at, check_digest, digest_at, fail, field, i64_at, nullable, object, optional, str_at,
    u64_at, uint_at, uints,
};
use self::parts::{
    aus_json, check_composer, check_format, check_leading_skipped, check_shots,
    check_source_and_track_digests, check_time_base, check_track_kind, parse_json, shots_json,
    source_json, track_json,
};
use crate::builder::{RpuBuilder, L1};
use crate::composer::HlgComposer;
use crate::error::Result;
use crate::params::{Profile, RpuParams};
use crate::trims::ShotTrims;

pub use self::crc32::crc32;
pub use self::live::{
    Append, LiveChunk, LiveHeader, LiveManifest, LiveProducer, ProvisionalField, LIVE_CHUNK_FORMAT,
    LIVE_MANIFEST_FORMAT, LIVE_VERSION,
};
pub use self::look::ManifestLook;
pub use self::matcher::{AuMatcher, AuVerdict, RejectReason, Rejection};

pub const MANIFEST_FORMAT: &str = "hdr-analyze.playback-manifest";
pub const MANIFEST_VERSION: u64 = 1;
/// `analysis.luminance_mapping` of a PQ measurement (the analyzer's `PQ_MAPPING`).
pub const PQ_MAPPING: &str = "pq";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Producer {
    pub mkvdovi_version: String,
    pub analyzer_version: String,
    /// The L1 sidecar's version: set for [`L1Policy::Measured`], `None` (JSON null) for
    /// [`L1Policy::RpuBin`].
    pub sidecar_version: Option<u64>,
    pub au_table_version: u64,
    pub rpu_builder_version: String,
    /// SHA-256 of the L1 sidecar the shots come from: set for [`L1Policy::Measured`], `None`
    /// (JSON null) for [`L1Policy::RpuBin`].
    pub sidecar_sha256: Option<String>,
    /// SHA-256 of the imported `RPU.bin` the shots come from: set for [`L1Policy::RpuBin`] only;
    /// a measured manifest has no such key.
    pub rpu_bin_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub file_name: String,
    pub size_bytes: u64,
    pub head_sha256: String,
    pub tail_sha256: String,
    /// SHA-256 of (size as big-endian u64 ‖ head digest ‖ tail digest).
    pub lookup_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub container: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub codec_private_sha256: String,
    /// `[num, den]`; every pts is in these ticks.
    pub time_base: (i32, i32),
}

/// The AU table: every video packet in decode order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Aus {
    pub pts: Vec<i64>,
    pub size: Vec<u32>,
    /// Decode indices of packets without a picture.
    pub non_picture: Vec<u64>,
    /// `(decode index, CRC-32)` of every IRAP picture.
    pub irap_crc32: Vec<(u64, u32)>,
}

impl Aus {
    pub fn picture_count(&self) -> u64 {
        self.pts.len().saturating_sub(self.non_picture.len()) as u64
    }
}

/// Where the shots' L1 comes from, and so which digest `producer` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum L1Policy {
    /// Measured by the analyzer: `producer` names the L1 sidecar.
    Measured,
    /// Read from an imported `RPU.bin` that the builder reproduces byte for byte: `producer`
    /// names that file and no sidecar.
    RpuBin,
}

/// A shot from presentation index `start` (stream frames) to the next shot's start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManifestShot {
    pub start: u64,
    /// Unclamped, as `extra.json` gets it; the builder clamps.
    pub l1: L1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityClass {
    Full,
    Approximate,
}

impl QualityClass {
    fn name(self) -> &'static str {
        match self {
            QualityClass::Full => "full",
            QualityClass::Approximate => "approximate",
        }
    }

    fn at(map: &Map<String, Value>, key: &str, path: &str) -> Result<Self> {
        match str_at(map, key, path)? {
            "full" => Ok(QualityClass::Full),
            "approximate" => Ok(QualityClass::Approximate),
            other => fail(format!("{path}.{key} '{other}' is not full or approximate")),
        }
    }
}

/// Presentation indices `start .. end` carry this class; others carry no manifest L1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coverage {
    pub start: u64,
    pub end: u64,
    pub class: QualityClass,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackManifest {
    pub producer: Producer,
    pub source: Source,
    pub track: Track,
    pub aus: Aus,
    pub leading_skipped: u64,
    /// Analysis provenance; `luminance_mapping` is required and checked against the composer.
    pub analysis: Map<String, Value>,
    pub rpu: RpuParams,
    pub l1_policy: L1Policy,
    pub shots: Vec<ManifestShot>,
    pub coverage: Vec<Coverage>,
    /// The per-shot trims of a look (JSON key `look`), or `None`: L1 only.
    pub look: Option<ManifestLook>,
}

/// The trims of a shot in a manifest without a look.
static NO_TRIMS: ShotTrims = ShotTrims {
    l3: None,
    l8: Vec::new(),
    l2: Vec::new(),
};

impl PlaybackManifest {
    /// Parses and validates a manifest file's text.
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_value(&parse_json(text)?)
    }

    pub fn from_value(value: &Value) -> Result<Self> {
        let root = object(value, "manifest")?;
        check_format(root, "manifest", MANIFEST_FORMAT, MANIFEST_VERSION)?;
        let mut manifest = Self {
            producer: read_producer(field(root, "producer", "manifest")?)?,
            source: read_source(field(root, "source", "manifest")?)?,
            track: read_track(field(root, "track", "manifest")?)?,
            aus: read_aus(field(root, "aus", "manifest")?)?,
            leading_skipped: u64_at(root, "leading_skipped", "manifest")?,
            analysis: object(field(root, "analysis", "manifest")?, "analysis")?.clone(),
            rpu: RpuParams::from_manifest_json(field(root, "rpu", "manifest")?)?,
            l1_policy: match str_at(root, "l1_policy", "manifest")? {
                "measured" => L1Policy::Measured,
                "rpu-bin" => L1Policy::RpuBin,
                other => return fail(format!("l1_policy '{other}' is not measured or rpu-bin")),
            },
            shots: read_shots(field(root, "shots", "manifest")?)?,
            coverage: read_coverage(array_at(root, "coverage", "manifest")?)?,
            look: None,
        };
        // A missing key is no look; a present one must be a valid look object.
        if let Some(value) = root.get("look") {
            manifest.look = Some(ManifestLook::read(value, manifest.shots.len())?);
        }
        manifest.validate()?;
        Ok(manifest)
    }

    /// Every cross-field rule. [`parse`](Self::parse) runs it; a producer runs it before writing.
    pub fn validate(&self) -> Result<()> {
        self.validate_identity()?;
        self.validate_aus()?;
        self.validate_shots_and_coverage()?;
        let builder = build_rpu(&self.analysis, &self.rpu)?;
        if let Some(look) = &self.look {
            look.validate(self, &builder)?;
        }
        Ok(())
    }

    /// The trims of shot `shot` (an index into [`shots`](Self::shots), as
    /// [`AuVerdict::Inject`] names it): the look's, or none for a manifest without a look. A
    /// player writes the shot's RPUs with `builder.shot_with_trims(l1, trims)`, which gives what
    /// `RpuBuilder::shot(l1)` gives when the trims are empty. `None` past the last shot.
    pub fn shot_trims(&self, shot: usize) -> Option<&ShotTrims> {
        match &self.look {
            Some(look) => look.shots.get(shot),
            None => (shot < self.shots.len()).then_some(&NO_TRIMS),
        }
    }

    /// The track kind version 1 covers, and the digests' syntax; the parser reads the digests with
    /// the same check.
    fn validate_identity(&self) -> Result<()> {
        check_track_kind(&self.track.container, &self.track.codec)?;
        self.validate_producer()?;
        check_source_and_track_digests(&self.source, &self.track)
    }

    /// The provenance `l1_policy` calls for: the sidecar's version and digest for measured L1,
    /// the imported file's digest (and no sidecar) for `rpu-bin`.
    fn validate_producer(&self) -> Result<()> {
        let producer = &self.producer;
        let digests = [
            (&producer.sidecar_sha256, "producer.sidecar_sha256"),
            (&producer.rpu_bin_sha256, "producer.rpu_bin_sha256"),
        ];
        for (digest, path) in digests {
            if let Some(digest) = digest {
                check_digest(digest, path)?;
            }
        }
        let sidecar = (
            producer.sidecar_version.is_some(),
            producer.sidecar_sha256.is_some(),
        );
        match self.l1_policy {
            L1Policy::Measured => {
                if sidecar != (true, true) {
                    return fail(
                        "l1_policy measured needs producer.sidecar_version and producer.sidecar_sha256",
                    );
                }
                if producer.rpu_bin_sha256.is_some() {
                    return fail("l1_policy measured has no producer.rpu_bin_sha256");
                }
            }
            L1Policy::RpuBin => {
                if producer.rpu_bin_sha256.is_none() {
                    return fail("l1_policy rpu-bin needs producer.rpu_bin_sha256");
                }
                if sidecar != (false, false) {
                    return fail(
                        "l1_policy rpu-bin names no sidecar (producer.sidecar_version and producer.sidecar_sha256 are null)",
                    );
                }
            }
        }
        Ok(())
    }

    fn validate_aus(&self) -> Result<()> {
        if self.aus.pts.is_empty() {
            return fail("aus.count is 0");
        }
        self.aus.check_rows(0)?;
        check_leading_skipped(self.leading_skipped, self.aus.picture_count())?;
        check_time_base(&self.track)
    }

    fn validate_shots_and_coverage(&self) -> Result<()> {
        let pictures = self.aus.picture_count();
        check_shots(&self.shots, 0, pictures)?;
        if self.coverage.is_empty() {
            return fail("coverage is empty");
        }
        let is_start = |value: u64| {
            self.shots
                .binary_search_by_key(&value, |shot| shot.start)
                .is_ok()
        };
        let mut previous_end = 0;
        for (index, range) in self.coverage.iter().enumerate() {
            if range.start >= range.end || range.end > pictures {
                return fail(format!(
                    "coverage[{index}] is empty or beyond {pictures} pictures"
                ));
            }
            if index > 0 && range.start < previous_end {
                return fail(format!("coverage[{index}] overlaps or is not sorted"));
            }
            // No shot may be partly covered: it would mix manifest L1 and the fallback.
            if !is_start(range.start) || !(range.end == pictures || is_start(range.end)) {
                return fail(format!(
                    "coverage[{index}] does not start and end on shot boundaries"
                ));
            }
            previous_end = range.end;
        }
        Ok(())
    }

    pub fn luminance_mapping(&self) -> Result<&str> {
        str_at(&self.analysis, "luminance_mapping", "analysis")
    }

    /// Refuses a manifest whose 8.4 composer is not the one the player writes.
    pub fn check_composer(&self, expected: HlgComposer) -> Result<()> {
        check_composer(&self.rpu, expected)
    }

    /// The candidate step: size and both chunk digests of the file the player opened.
    pub fn check_source(
        &self,
        size_bytes: u64,
        head_sha256: &str,
        tail_sha256: &str,
    ) -> Result<()> {
        self.source.check(size_bytes, head_sha256, tail_sha256)
    }

    /// The track the player opened: the CodecPrivate digest, the dimensions and the time base.
    pub fn check_track(
        &self,
        codec_private_sha256: &str,
        width: u32,
        height: u32,
        time_base: (i32, i32),
    ) -> Result<()> {
        self.track
            .check(codec_private_sha256, width, height, time_base)
    }

    /// The manifest as JSON. Refuses a manifest that does not [`validate`](Self::validate).
    pub fn to_json(&self) -> Result<Value> {
        self.validate()?;
        self.write()
    }

    /// [`to_json`](Self::to_json) for a manifest that is known to be valid.
    fn write(&self) -> Result<Value> {
        let mut producer = json!({
            "mkvdovi_version": self.producer.mkvdovi_version,
            "analyzer_version": self.producer.analyzer_version,
            "sidecar_version": self.producer.sidecar_version,
            "au_table_version": self.producer.au_table_version,
            "rpu_builder_version": self.producer.rpu_builder_version,
            "sidecar_sha256": self.producer.sidecar_sha256,
        });
        // A measured manifest is written as before the key existed.
        if let Some(digest) = &self.producer.rpu_bin_sha256 {
            producer["rpu_bin_sha256"] = json!(digest);
        }
        let mut manifest = json!({
            "format": MANIFEST_FORMAT,
            "version": MANIFEST_VERSION,
            "producer": producer,
            "source": source_json(&self.source),
            "track": track_json(&self.track),
            "aus": aus_json(&self.aus),
            "leading_skipped": self.leading_skipped,
            "analysis": self.analysis,
            "rpu": self.rpu.to_manifest_json()?,
            "l1_policy": match self.l1_policy {
                L1Policy::Measured => "measured",
                L1Policy::RpuBin => "rpu-bin",
            },
            "shots": shots_json(&self.shots),
            "coverage": self.coverage.iter().map(|range| json!({
                "start": range.start,
                "end": range.end,
                "class": range.class.name(),
            })).collect::<Vec<_>>(),
        });
        // A manifest without a look is written as before the key existed.
        if let Some(look) = &self.look {
            manifest["look"] = look.to_json();
        }
        Ok(manifest)
    }
}

/// The builder of `rpu`, whose profile and composer must fit the mapping that `analysis` measured
/// through.
fn build_rpu(analysis: &Map<String, Value>, rpu: &RpuParams) -> Result<RpuBuilder> {
    let mapping = str_at(analysis, "luminance_mapping", "analysis")?;
    let expected = match rpu.profile {
        Profile::P81 { .. } => PQ_MAPPING,
        Profile::P84 { composer } => composer_mapping(composer)?,
    };
    if mapping != expected {
        return fail(format!(
            "analysis.luminance_mapping '{mapping}' does not fit the rpu ('{expected}')"
        ));
    }
    RpuBuilder::new(rpu)
        .map_err(|error| crate::Error::Manifest(format!("rpu cannot be built: {error}")))
}

fn composer_mapping(composer: HlgComposer) -> Result<&'static str> {
    match composer {
        HlgComposer::Preset => Ok(Composer::Preset.luminance_mapping()),
        HlgComposer::Bt2100 => Ok(Composer::Bt2100V1.luminance_mapping()),
        HlgComposer::Canary { .. } => fail("the canary composer has no measurement mapping"),
    }
}

fn read_producer(value: &Value) -> Result<Producer> {
    let map = object(value, "producer")?;
    let path = "producer";
    Ok(Producer {
        mkvdovi_version: str_at(map, "mkvdovi_version", path)?.to_owned(),
        analyzer_version: str_at(map, "analyzer_version", path)?.to_owned(),
        sidecar_version: nullable(map, "sidecar_version", path, u64_at)?,
        au_table_version: u64_at(map, "au_table_version", path)?,
        rpu_builder_version: str_at(map, "rpu_builder_version", path)?.to_owned(),
        sidecar_sha256: nullable(map, "sidecar_sha256", path, digest_at)?,
        rpu_bin_sha256: optional(map, "rpu_bin_sha256", path, digest_at)?,
    })
}

fn read_source(value: &Value) -> Result<Source> {
    let map = object(value, "source")?;
    let path = "source";
    Ok(Source {
        file_name: str_at(map, "file_name", path)?.to_owned(),
        size_bytes: u64_at(map, "size_bytes", path)?,
        head_sha256: digest_at(map, "head_sha256", path)?,
        tail_sha256: digest_at(map, "tail_sha256", path)?,
        lookup_key: digest_at(map, "lookup_key", path)?,
    })
}

fn read_track(value: &Value) -> Result<Track> {
    let map = object(value, "track")?;
    let path = "track";
    let container = str_at(map, "container", path)?;
    let codec = str_at(map, "codec", path)?;
    check_track_kind(container, codec)?;
    let time_base = array_at(map, "time_base", path)?;
    let [num, den] = time_base.as_slice() else {
        return fail("track.time_base is not [num, den]");
    };
    let part = |value: &Value| value.as_i64().and_then(|value| i32::try_from(value).ok());
    let (Some(num), Some(den)) = (part(num), part(den)) else {
        return fail("track.time_base is not two 32-bit integers");
    };
    Ok(Track {
        container: container.to_owned(),
        codec: codec.to_owned(),
        width: uint_at(map, "width", path)?,
        height: uint_at(map, "height", path)?,
        codec_private_sha256: digest_at(map, "codec_private_sha256", path)?,
        time_base: (num, den),
    })
}

fn read_aus(value: &Value) -> Result<Aus> {
    let map = object(value, "aus")?;
    if u64_at(map, "count", "aus")? == 0 {
        return fail("aus.count is 0");
    }
    read_au_rows(map)
}

/// The columns of an `aus` object. A `count` of 0 has empty columns and a null `pts_first`.
fn read_au_rows(map: &Map<String, Value>) -> Result<Aus> {
    let path = "aus";
    let count = u64_at(map, "count", path)?;
    let deltas = array_at(map, "pts_delta", path)?;
    if deltas.len() as u64 != count.saturating_sub(1) {
        return fail(format!(
            "aus.pts_delta has {} entries for {count} AUs",
            deltas.len()
        ));
    }
    let mut pts = Vec::with_capacity(deltas.len() + 1);
    if count > 0 {
        pts.push(i64_at(map, "pts_first", path)?);
    } else if !field(map, "pts_first", path)?.is_null() {
        return fail("aus.pts_first is not null for 0 AUs");
    }
    for (index, delta) in deltas.iter().enumerate() {
        let delta = delta.as_i64().ok_or_else(|| {
            crate::Error::Manifest(format!("aus.pts_delta[{index}] is not an integer"))
        })?;
        pts.push(pts[index].wrapping_add(delta));
    }
    let size: Vec<u32> = uints(array_at(map, "size", path)?, "aus.size")?;
    if size.len() as u64 != count {
        return fail(format!(
            "aus.size has {} entries for {count} AUs",
            size.len()
        ));
    }
    let irap_crc32 = array_at(map, "irap_crc32", path)?
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let pair = entry.as_array().filter(|pair| pair.len() == 2);
            let parsed = pair
                .and_then(|pair| Some((pair[0].as_u64()?, u32::try_from(pair[1].as_u64()?).ok()?)));
            parsed.ok_or_else(|| {
                crate::Error::Manifest(format!("aus.irap_crc32[{index}] is not [index, crc32]"))
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Aus {
        pts,
        size,
        non_picture: uints(array_at(map, "non_picture", path)?, "aus.non_picture")?,
        irap_crc32,
    })
}

fn read_shots(value: &Value) -> Result<Vec<ManifestShot>> {
    let map = object(value, "shots")?;
    let column = |key: &str| -> Result<Vec<u64>> {
        uints(array_at(map, key, "shots")?, &format!("shots.{key}"))
    };
    let start = column("start")?;
    let [min, avg, max] = ["min", "avg", "max"].map(|key| {
        array_at(map, key, "shots").and_then(|values| uints::<u16>(values, &format!("shots.{key}")))
    });
    let (min, avg, max) = (min?, avg?, max?);
    if [min.len(), avg.len(), max.len()] != [start.len(); 3] {
        return fail("the shot columns differ in length");
    }
    Ok((0..start.len())
        .map(|index| ManifestShot {
            start: start[index],
            l1: L1::new(min[index], avg[index], max[index]),
        })
        .collect())
}

fn read_coverage(values: &[Value]) -> Result<Vec<Coverage>> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let path = format!("coverage[{index}]");
            let map = object(value, &path)?;
            Ok(Coverage {
                start: u64_at(map, "start", &path)?,
                end: u64_at(map, "end", &path)?,
                class: QualityClass::at(map, "class", &path)?,
            })
        })
        .collect()
}
