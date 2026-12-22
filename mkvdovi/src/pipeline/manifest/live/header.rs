//! The live manifest's header, from the analyzer's start record. The RPU parameters come from the
//! conversion's configuration phase, run on the sidecar as far as it is fixed by then, and the
//! coverage class from the function that decides the finished manifest's.

use std::path::Path;

use dovi84_composer::Composer;
use dovi_rpu_builder::manifest::{LiveHeader, LiveProducer, ProvisionalField};
use serde_json::{json, Value};

use super::super::au_table::AU_TABLE_VERSION;
use super::super::build;
use super::super::identity::FileIdentity;
use super::super::unmeasured;
use super::log::{Start, LIVE_LOG_FORMAT, LIVE_LOG_VERSION};
use crate::cli::Args;
use crate::film::Film;
use crate::look::Look;
use crate::metadata::{self, HdrFormat, L1Sidecar};
use crate::pipeline::config::settle_configuration;
use crate::progress;

/// The run's settings that the live manifest depends on.
pub struct Settings<'a> {
    pub film: Film<'a>,
    pub args: &'a Args,
    pub hdr_type: HdrFormat,
    pub hlg_composer: Option<Composer>,
    pub look: Option<&'a Look>,
    pub identity: FileIdentity,
}

/// The header as it is written, and the start record's sidecar.
pub(super) fn from_start(
    start: &Start,
    settings: &Settings<'_>,
) -> Result<(String, L1Sidecar), String> {
    let format = (start.format.as_str(), start.version);
    if format != (LIVE_LOG_FORMAT, LIVE_LOG_VERSION) {
        return Err(format!(
            "the live log is {} version {}, not {LIVE_LOG_FORMAT} version {LIVE_LOG_VERSION}",
            start.format, start.version
        ));
    }
    if start.au_table_version != AU_TABLE_VERSION {
        return Err(format!(
            "the live log has AU table version {}, not {AU_TABLE_VERSION}",
            start.au_table_version
        ));
    }
    let Settings {
        film,
        args,
        hdr_type,
        hlg_composer,
        look,
        identity,
    } = settings;
    start.source.check(Path::new(film.path()), identity)?;

    let mut fields = start.sidecar.clone();
    if let Some(fields) = fields.as_object_mut() {
        fields.insert("scenes".to_owned(), json!([]));
    }
    let sidecar: L1Sidecar = serde_json::from_value(fields)
        .map_err(|error| format!("the live log's sidecar does not parse ({error})"))?;
    // The finished one is refused for this too, but only after the whole film.
    if !(1..=metadata::L1_SIDECAR_MAX_VERSION).contains(&sidecar.version) {
        return Err(format!(
            "the live log's L1 sidecar has version {}, and this mkvdovi reads up to {}; update mkvdovi",
            sidecar.version,
            metadata::L1_SIDECAR_MAX_VERSION
        ));
    }
    let mut measured = unmeasured(*film, *hdr_type, None, look.is_some_and(Look::needs_light));
    measured.l1_sidecar = Some(sidecar);
    // The finished manifest's configuration prints the same messages, with the measured values.
    let (settled, refusals) = progress::unseen(|| {
        settle_configuration(*film, args, *hlg_composer, &mut measured, None, None)
    });
    let (Some(settled), Some(sidecar)) = (settled, measured.l1_sidecar) else {
        return Err(refusals.join(" "));
    };

    // What the source states stays; what it does not state is measured by the end of the film.
    let stated = metadata::read_static_metadata(*film);
    let mut provisional = Vec::new();
    for (key, field) in [
        ("max_cll", ProvisionalField::MaxContentLightLevel),
        ("max_fall", ProvisionalField::MaxFrameAverageLightLevel),
    ] {
        if !stated.contains_key(key) {
            provisional.push(field);
        }
    }

    let analysis =
        build::analysis(&start.sidecar, &start.scene).map_err(|error| format!("{error:#}"))?;
    let trims = args.trim_targets_nits().unwrap_or_default();
    let header = LiveHeader {
        producer: LiveProducer {
            mkvdovi_version: env!("CARGO_PKG_VERSION").to_owned(),
            analyzer_version: start.analyzer_version.clone(),
            au_table_version: start.au_table_version,
            rpu_builder_version: dovi_rpu_builder::VERSION.to_owned(),
        },
        source: build::source(&build::file_name(film.path()), identity, &start.source),
        track: build::track(&start.track),
        leading_skipped: start.leading_skipped,
        class: build::quality_class(&analysis),
        analysis,
        rpu: build::rpu(&settled, &trims, *hlg_composer).map_err(|error| format!("{error:#}"))?,
        look: look.map(Look::name),
        provisional,
    };
    let header = header.to_json().map_err(|error| error.to_string())?;
    Ok((Value::to_string(&header), sidecar))
}
