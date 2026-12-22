//! [`LiveManifest::matches_playback`]: the proof that the chunks say what the finished manifest says.

use serde_json::Value;

use super::super::json::fail;
use super::super::{L1Policy, ManifestLook, PlaybackManifest, Producer};
use super::LiveManifest;
use crate::error::Result;

impl LiveManifest {
    /// Refuses a complete live manifest that does not say what `playback`, the finished manifest of
    /// the same run, says; the error names the first difference. Not compared: the sidecar's version
    /// and digest in `producer`, which the header does not have, and the `rpu.level6` fields that the
    /// header calls provisional.
    pub fn matches_playback(&self, playback: &PlaybackManifest) -> Result<()> {
        if !self.is_complete() {
            return fail("the live manifest is not complete");
        }
        playback.validate()?;
        let live = self.as_playback(playback);
        if live == *playback {
            return Ok(());
        }
        let difference = first_difference(&live.write()?, &playback.write()?, "")
            .unwrap_or_else(|| "a value that JSON does not carry".into());
        fail(format!("the finished manifest differs: {difference}"))
    }

    /// This manifest as version 1 writes it, with what the comparison leaves out taken from
    /// `playback`.
    fn as_playback(&self, playback: &PlaybackManifest) -> PlaybackManifest {
        let header = self.header();
        let mut rpu = header.rpu.clone();
        for field in &header.provisional {
            field.copy(&playback.rpu.level6, &mut rpu.level6);
        }
        PlaybackManifest {
            producer: Producer {
                mkvdovi_version: header.producer.mkvdovi_version.clone(),
                analyzer_version: header.producer.analyzer_version.clone(),
                sidecar_version: playback.producer.sidecar_version,
                au_table_version: header.producer.au_table_version,
                rpu_builder_version: header.producer.rpu_builder_version.clone(),
                sidecar_sha256: playback.producer.sidecar_sha256.clone(),
                rpu_bin_sha256: playback.producer.rpu_bin_sha256.clone(),
            },
            source: header.source.clone(),
            track: header.track.clone(),
            aus: self.table.aus().clone(),
            leading_skipped: header.leading_skipped,
            analysis: header.analysis.clone(),
            rpu,
            l1_policy: L1Policy::Measured,
            shots: self.shots().to_vec(),
            coverage: self.table.coverage().to_vec(),
            look: header.look.as_ref().map(|name| ManifestLook {
                name: name.clone(),
                shots: self.trims.clone(),
            }),
        }
    }
}

/// The path and both values of the first difference, with object keys in alphabetical order.
fn first_difference(live: &Value, playback: &Value, path: &str) -> Option<String> {
    match (live, playback) {
        (Value::Object(live), Value::Object(playback)) => {
            let mut keys: Vec<&String> = live.keys().chain(playback.keys()).collect();
            keys.sort_unstable();
            keys.dedup();
            keys.into_iter().find_map(|key| {
                let path = match path {
                    "" => key.clone(),
                    path => format!("{path}.{key}"),
                };
                match (live.get(key), playback.get(key)) {
                    (Some(live), Some(playback)) => first_difference(live, playback, &path),
                    (Some(_), None) => Some(format!("{path} is only in the live manifest")),
                    _ => Some(format!("{path} is not in the live manifest")),
                }
            })
        }
        (Value::Array(live), Value::Array(playback)) if live.len() == playback.len() => {
            let mut entries = live.iter().zip(playback).enumerate();
            entries.find_map(|(index, (live, playback))| {
                first_difference(live, playback, &format!("{path}[{index}]"))
            })
        }
        (Value::Array(live), Value::Array(playback)) => Some(format!(
            "{path} has {} entries, and {} in the live manifest",
            playback.len(),
            live.len()
        )),
        _ if live == playback => None,
        _ => Some(format!(
            "{path} is {playback}, and {live} in the live manifest"
        )),
    }
}
