//! The two JSON documents of the live format: [`LiveHeader`] and [`LiveChunk`]. Their common
//! objects are the playback manifest's, read, checked and written by the same functions. Unlike
//! version 1 of that manifest, both refuse unknown keys at every depth; only `analysis`, which is
//! free-form provenance, takes any key.

use serde_json::{json, Map, Value};

use super::super::json::{
    array_at, bool_at, check_digest, digest_at, fail, field, no_unknown_keys, object, str_at,
    u64_at,
};
use super::super::look::{check_look, check_trims, read_trims, trims_json};
use super::super::parts::{
    aus_json, check_format, check_shots, check_source_and_track_digests, check_time_base,
    check_track_kind, parse_json, shots_json, source_json, track_json,
};
use super::super::{
    build_rpu, read_au_rows, read_shots, read_source, read_track, Aus, L1Policy, ManifestShot,
    QualityClass, Source, Track,
};
use crate::builder::RpuBuilder;
use crate::error::Result;
use crate::params::{Level6, RpuParams};
use crate::trims::ShotTrims;

pub const LIVE_MANIFEST_FORMAT: &str = "hdr-analyze.live-manifest";
pub const LIVE_CHUNK_FORMAT: &str = "hdr-analyze.live-chunk";
/// The version of both documents.
pub const LIVE_VERSION: u64 = 1;

/// The programs behind a live manifest. No digest: the measurement files are not finished yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveProducer {
    pub mkvdovi_version: String,
    pub analyzer_version: String,
    pub au_table_version: u64,
    pub rpu_builder_version: String,
}

/// A field of `rpu.level6` that the finished manifest may change, in the order of their names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProvisionalField {
    MaxContentLightLevel,
    MaxFrameAverageLightLevel,
}

impl ProvisionalField {
    /// The field's key in `rpu.level6`.
    pub fn name(self) -> &'static str {
        match self {
            ProvisionalField::MaxContentLightLevel => "max_content_light_level",
            ProvisionalField::MaxFrameAverageLightLevel => "max_frame_average_light_level",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [
            ProvisionalField::MaxContentLightLevel,
            ProvisionalField::MaxFrameAverageLightLevel,
        ]
        .into_iter()
        .find(|field| field.name() == name)
    }

    /// Copies the field from `from` to `to`.
    pub(super) fn copy(self, from: &Level6, to: &mut Level6) {
        match self {
            ProvisionalField::MaxContentLightLevel => {
                to.max_content_light_level = from.max_content_light_level;
            }
            ProvisionalField::MaxFrameAverageLightLevel => {
                to.max_frame_average_light_level = from.max_frame_average_light_level;
            }
        }
    }
}

/// The first document of a live manifest: everything but the frame rows and the shots. Its L1 is
/// always measured (`l1_policy` `measured`).
#[derive(Debug, Clone, PartialEq)]
pub struct LiveHeader {
    pub producer: LiveProducer,
    pub source: Source,
    pub track: Track,
    pub leading_skipped: u64,
    /// Analysis provenance; `luminance_mapping` is required and checked against the composer.
    pub analysis: Map<String, Value>,
    pub rpu: RpuParams,
    /// The quality class of every covered picture.
    pub class: QualityClass,
    /// The look's name (JSON `look.name`). With a look every chunk carries trims, without one none
    /// does.
    pub look: Option<String>,
    /// The `rpu.level6` fields that the finished manifest may change, sorted.
    pub provisional: Vec<ProvisionalField>,
}

impl LiveHeader {
    /// Parses and validates a header file's text.
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_value(&parse_json(text)?)
    }

    pub fn from_value(value: &Value) -> Result<Self> {
        let path = "header";
        let root = object(value, path)?;
        check_format(root, path, LIVE_MANIFEST_FORMAT, LIVE_VERSION)?;
        let policy = str_at(root, "l1_policy", path)?;
        if policy != "measured" {
            return fail(format!("l1_policy '{policy}' is not measured"));
        }
        let header = Self {
            producer: read_producer(field(root, "producer", path)?)?,
            source: read_source(field(root, "source", path)?)?,
            track: read_track(field(root, "track", path)?)?,
            leading_skipped: u64_at(root, "leading_skipped", path)?,
            analysis: object(field(root, "analysis", path)?, "analysis")?.clone(),
            rpu: RpuParams::from_manifest_json(field(root, "rpu", path)?)?,
            class: QualityClass::at(root, "class", path)?,
            look: match root.get("look") {
                Some(look) => Some(str_at(object(look, "look")?, "name", "look")?.to_owned()),
                None => None,
            },
            provisional: read_provisional(array_at(root, "provisional", path)?)?,
        };
        header.validate()?;
        no_unknown_keys(value, &header.write()?, path)?;
        Ok(header)
    }

    /// Every rule that needs no chunk. [`parse`](Self::parse), [`to_json`](Self::to_json) and
    /// `LiveManifest::new` apply it.
    pub fn validate(&self) -> Result<()> {
        self.builder().map(drop)
    }

    /// [`validate`](Self::validate), and the builder of the header's `rpu`.
    pub(super) fn builder(&self) -> Result<RpuBuilder> {
        check_track_kind(&self.track.container, &self.track.codec)?;
        check_source_and_track_digests(&self.source, &self.track)?;
        check_time_base(&self.track)?;
        let builder = build_rpu(&self.analysis, &self.rpu)?;
        if let Some(name) = &self.look {
            check_look(name, L1Policy::Measured, &self.rpu)?;
        }
        if self.provisional.windows(2).any(|pair| pair[0] >= pair[1]) {
            return fail("provisional is not sorted, or names a field twice");
        }
        Ok(builder)
    }

    /// The header as JSON. Refuses a header that does not [`validate`](Self::validate).
    pub fn to_json(&self) -> Result<Value> {
        self.validate()?;
        self.write()
    }

    fn write(&self) -> Result<Value> {
        let mut header = json!({
            "format": LIVE_MANIFEST_FORMAT,
            "version": LIVE_VERSION,
            "producer": {
                "mkvdovi_version": self.producer.mkvdovi_version,
                "analyzer_version": self.producer.analyzer_version,
                "au_table_version": self.producer.au_table_version,
                "rpu_builder_version": self.producer.rpu_builder_version,
            },
            "source": source_json(&self.source),
            "track": track_json(&self.track),
            "leading_skipped": self.leading_skipped,
            "analysis": self.analysis,
            "rpu": self.rpu.to_manifest_json()?,
            "l1_policy": "measured",
            "class": self.class.name(),
            "provisional": self.provisional.iter().map(|field| field.name()).collect::<Vec<_>>(),
        });
        if let Some(name) = &self.look {
            header["look"] = json!({ "name": name });
        }
        Ok(header)
    }
}

/// One numbered part of a live manifest: the next AU rows and the next final shots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveChunk {
    /// The header's `source.lookup_key`.
    pub lookup_key: String,
    /// 0, 1, 2, ...
    pub index: u64,
    /// The decode index of the first row in [`aus`](Self::aus): the number of AUs in the chunks
    /// before this one.
    pub start: u64,
    /// The rows of this chunk, possibly none. `non_picture` and `irap_crc32` hold absolute decode
    /// indices.
    pub aus: Aus,
    /// The shots that became final, at absolute presentation starts.
    pub shots: Vec<ManifestShot>,
    /// One past the last picture of the last shot. The rows of the chunks up to this one hold every
    /// picture below it.
    pub covered_to: u64,
    /// The trims of each shot in [`shots`](Self::shots) (JSON `look`), exactly when the header has a
    /// look.
    pub trims: Option<Vec<ShotTrims>>,
    /// Nothing follows, and `covered_to` is the picture count.
    pub last: bool,
}

impl LiveChunk {
    /// Parses and validates a chunk file's text.
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_value(&parse_json(text)?)
    }

    pub fn from_value(value: &Value) -> Result<Self> {
        let path = "chunk";
        let root = object(value, path)?;
        check_format(root, path, LIVE_CHUNK_FORMAT, LIVE_VERSION)?;
        let aus = object(field(root, "aus", path)?, "aus")?;
        let shots = read_shots(field(root, "shots", path)?)?;
        let chunk = Self {
            lookup_key: digest_at(root, "lookup_key", path)?,
            index: u64_at(root, "index", path)?,
            start: u64_at(aus, "start", "aus")?,
            aus: read_au_rows(aus)?,
            covered_to: u64_at(root, "covered_to", path)?,
            trims: match root.get("look") {
                Some(look) => Some(read_trims(look, "look", shots.len())?),
                None => None,
            },
            shots,
            last: bool_at(root, "last", path)?,
        };
        chunk.validate()?;
        no_unknown_keys(value, &chunk.write(), path)?;
        Ok(chunk)
    }

    /// Every rule that needs neither the header nor another chunk. [`parse`](Self::parse),
    /// [`to_json`](Self::to_json) and `LiveManifest::append` apply it.
    pub fn validate(&self) -> Result<()> {
        check_digest(&self.lookup_key, "chunk.lookup_key")?;
        self.aus.check_rows(self.start)?;
        let first = self.shots.first().map_or(0, |shot| shot.start);
        check_shots(&self.shots, first, self.covered_to)?;
        let Some(trims) = &self.trims else {
            return Ok(());
        };
        if trims.len() != self.shots.len() {
            return fail(format!(
                "the look has {} shots, the chunk {}",
                trims.len(),
                self.shots.len()
            ));
        }
        check_trims(trims.first(), 0, self.shots.iter().zip(trims), None)
    }

    /// The chunk as JSON. Refuses a chunk that does not [`validate`](Self::validate).
    pub fn to_json(&self) -> Result<Value> {
        self.validate()?;
        Ok(self.write())
    }

    fn write(&self) -> Value {
        let mut aus = aus_json(&self.aus);
        aus["start"] = json!(self.start);
        let mut chunk = json!({
            "format": LIVE_CHUNK_FORMAT,
            "version": LIVE_VERSION,
            "lookup_key": self.lookup_key,
            "index": self.index,
            "aus": aus,
            "shots": shots_json(&self.shots),
            "covered_to": self.covered_to,
            "last": self.last,
        });
        if let Some(trims) = &self.trims {
            chunk["look"] = trims_json(trims);
        }
        chunk
    }
}

fn read_producer(value: &Value) -> Result<LiveProducer> {
    let path = "producer";
    let map = object(value, path)?;
    Ok(LiveProducer {
        mkvdovi_version: str_at(map, "mkvdovi_version", path)?.to_owned(),
        analyzer_version: str_at(map, "analyzer_version", path)?.to_owned(),
        au_table_version: u64_at(map, "au_table_version", path)?,
        rpu_builder_version: str_at(map, "rpu_builder_version", path)?.to_owned(),
    })
}

fn read_provisional(names: &[Value]) -> Result<Vec<ProvisionalField>> {
    names
        .iter()
        .map(
            |name| match name.as_str().and_then(ProvisionalField::from_name) {
                Some(field) => Ok(field),
                None => fail(format!(
                    "provisional names {name}, which no finished manifest may change"
                )),
            },
        )
        .collect()
}
