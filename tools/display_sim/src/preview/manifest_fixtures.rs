//! Manifests built in code for the unit tests: valid version 1 Profile 8.1 CM v4.0 manifests
//! with measured L1, whose AU table the test states.

use dovi_rpu_builder::manifest::{
    Aus, Coverage, L1Policy, ManifestLook, ManifestShot, PlaybackManifest, Producer, QualityClass,
    Source, Track,
};
use dovi_rpu_builder::{
    CmMetadata, CmVersion, L3Offsets, L8Trim, Level6, Profile, RpuParams, ShotTrims, L1,
};
use serde_json::json;

pub const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// One AU: pts, size and, for an IRAP picture, its CRC-32.
pub struct Au {
    pub pts: i64,
    pub size: u32,
    pub irap_crc: Option<u32>,
}

pub fn manifest(
    aus: &[Au],
    non_picture: &[u64],
    leading: u64,
    shots: &[(u64, L1)],
) -> PlaybackManifest {
    let pictures = (aus.len() - non_picture.len()) as u64;
    PlaybackManifest {
        producer: Producer {
            mkvdovi_version: "0.9.0".into(),
            analyzer_version: "0.9.0".into(),
            sidecar_version: Some(9),
            au_table_version: 1,
            rpu_builder_version: "0.9.0".into(),
            sidecar_sha256: Some(DIGEST.into()),
            rpu_bin_sha256: None,
        },
        source: Source {
            file_name: "clip.mkv".into(),
            size_bytes: 1000,
            head_sha256: DIGEST.into(),
            tail_sha256: DIGEST.into(),
            lookup_key: DIGEST.into(),
        },
        track: Track {
            container: "matroska".into(),
            codec: "hevc".into(),
            width: 64,
            height: 48,
            codec_private_sha256: DIGEST.into(),
            time_base: (1, 1000),
        },
        aus: Aus {
            pts: aus.iter().map(|au| au.pts).collect(),
            size: aus.iter().map(|au| au.size).collect(),
            non_picture: non_picture.to_vec(),
            irap_crc32: aus
                .iter()
                .enumerate()
                .filter_map(|(index, au)| au.irap_crc.map(|crc| (index as u64, crc)))
                .collect(),
        },
        leading_skipped: leading,
        analysis:
            json!({"luminance_mapping": "pq", "crop": {"x": 0, "y": 0, "width": 64, "height": 48}})
                .as_object()
                .unwrap()
                .clone(),
        rpu: RpuParams {
            profile: Profile::P81 {
                source_range: Some((62, 3079)),
            },
            cm: CmMetadata::mkvdovi_default(),
            level6: Level6::mkvdovi_default(),
            level5: None,
            l1_avg_pq_cm_version: CmVersion::V29,
        },
        l1_policy: L1Policy::Measured,
        shots: shots
            .iter()
            .map(|&(start, l1)| ManifestShot { start, l1 })
            .collect(),
        coverage: vec![Coverage {
            start: 0,
            end: pictures,
            class: QualityClass::Full,
        }],
        look: None,
    }
}

/// `count` AUs in presentation order 0, 42, 84, ..., every one an IRAP with CRC 0 of no bytes.
pub fn simple(count: usize, shots: &[(u64, L1)]) -> PlaybackManifest {
    let aus: Vec<Au> = (0..count)
        .map(|index| Au {
            pts: 42 * index as i64,
            size: 0,
            irap_crc: (index == 0).then_some(0),
        })
        .collect();
    manifest(&aus, &[], 0, shots)
}

/// The look of `mkvdovi --look l3` on every shot: L3 offsets (min, avg, max).
pub fn l3_look(name: &str, shots: usize, l3: (i16, i16, i16)) -> ManifestLook {
    ManifestLook {
        name: name.into(),
        shots: (0..shots)
            .map(|_| ShotTrims {
                l3: Some(L3Offsets::from_signed(l3.0, l3.1, l3.2).unwrap()),
                l8: Vec::new(),
                l2: Vec::new(),
            })
            .collect(),
    }
}

/// An `auto`-like look: L3 plus L8 at 100 nits (index 1) and 600 nits (index 27).
pub fn auto_look(shots: usize, l3: (i16, i16, i16)) -> ManifestLook {
    let mut look = l3_look("auto", shots, l3);
    for trims in &mut look.shots {
        let mut l8_100 = L8Trim::neutral(1);
        l8_100.trim_power = 1853;
        l8_100.trim_saturation_gain = 2171;
        let mut l8_600 = L8Trim::neutral(27);
        l8_600.trim_saturation_gain = 2171;
        trims.l8 = vec![l8_100, l8_600];
    }
    look
}
