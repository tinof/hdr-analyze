//! The synthetic clip of the end-to-end tests and its manifests.
//!
//! The clip: 96x64 at 24 fps (pts in milliseconds), black bars on rows 0-7 and 56-63, so the
//! active area (`analysis.crop`) is rows 8-55.
//! - Shot 0, frames 0-5: a static pattern, left half grey (Y 503), right half a red patch (Y 600,
//!   Cb 400, Cr 700). Measured L1 690/2076/3697 (min/avg/max), the mkvdovi fixture's.
//! - Shot 1, frames 6-9: dark; left grey (Y 300), right a blue patch (Y 300, Cb 640, Cr 450).
//!   Measured 5/1100/1800, so the generator writes 5/1100/2081.
//! - Shot 2, frames 10-15: a fade, the whole active area grey at Y 400 + 40 per frame. Measured
//!   62/1500/2800, written 12/1500/2800 (534 nits).
//!
//! The looks: `off` (none), `l3` (L3 +678/0/0, -5/+45/-60, 0/0/+300 by shot) and `auto` (the same
//! L3 plus L8 at targets 1 and 27 and L2 at 2081 and 2851). The trim preview's L1 + L3
//! (written plus L3) is then 690/2076/3697, 0/1145/2021 and 12/1500/3100: shot 0 moves L1 min
//! only, which no curve reads; shot 1 drops max below 100 nits (2021, 86 nits); shot 2 lifts
//! max from 534 to 1049 nits (3100), above the 600- and 1000-nit peaks.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use dovi_rpu_builder::manifest::{
    Aus, Coverage, L1Policy, ManifestLook, ManifestShot, PlaybackManifest, Producer, QualityClass,
    Source, Track,
};
use dovi_rpu_builder::{
    CmMetadata, CmVersion, L2Trim, L3Offsets, L8Trim, Level6, Profile, RpuParams, ShotTrims, L1,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const WIDTH: usize = 96;
pub const HEIGHT: usize = 64;
pub const FRAMES: usize = 16;
/// Active rows.
pub const TOP: usize = 8;
pub const BOTTOM: usize = 56;
pub const SHOTS: [(u64, (u16, u16, u16)); 3] = [
    (0, (690, 2076, 3697)),
    (6, (5, 1100, 1800)),
    (10, (62, 1500, 2800)),
];
/// Written L1 (min, avg, max): `L1::clamped` by hand, min <= 12, max >= 2081, V29 avg >= 819.
pub const WRITTEN: [(u16, u16, u16); 3] = [(12, 2076, 3697), (5, 1100, 2081), (12, 1500, 2800)];
pub const L3: [(i16, i16, i16); 3] = [(678, 0, 0), (-5, 45, -60), (0, 0, 300)];
/// The default samples: the middle frame of each shot (index (n - 1) / 2 of its frames).
pub const SAMPLES: [u64; 3] = [2, 7, 12];
pub const PANELS: [&str; 3] = ["100", "600", "1000"];

/// Luma and chroma (Y, Cb, Cr) of the two halves of the active area in frame `index`.
pub fn halves(index: usize) -> [(u16, u16, u16); 2] {
    match index {
        0..6 => [(503, 512, 512), (600, 400, 700)],
        6..10 => [(300, 512, 512), (300, 640, 450)],
        _ => {
            let grey = (400 + 40 * (index - 10)) as u16;
            [(grey, 512, 512); 2]
        }
    }
}

/// One `yuv420p10le` frame.
pub fn frame_bytes(index: usize) -> Vec<u8> {
    let [left, right] = halves(index);
    let mut y = vec![64u16; WIDTH * HEIGHT];
    for row in TOP..BOTTOM {
        for column in 0..WIDTH {
            y[row * WIDTH + column] = if column < WIDTH / 2 { left.0 } else { right.0 };
        }
    }
    let (chroma_width, chroma_height) = (WIDTH / 2, HEIGHT / 2);
    let mut cb = vec![512u16; chroma_width * chroma_height];
    let mut cr = cb.clone();
    for row in TOP / 2..BOTTOM / 2 {
        for column in 0..chroma_width {
            let half = if column < chroma_width / 2 {
                left
            } else {
                right
            };
            cb[row * chroma_width + column] = half.1;
            cr[row * chroma_width + column] = half.2;
        }
    }
    [y, cb, cr]
        .concat()
        .iter()
        .flat_map(|code| code.to_le_bytes())
        .collect()
}

pub fn tool(name: &str, args: &[&str], dir: &Path) -> Output {
    let output = Command::new(name)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|error| panic!("{name} is required for display_preview's tests: {error}"));
    assert!(
        output.status.success(),
        "{name} {args:?} failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The source identity of docs/PLAYBACK_MANIFEST.md: SHA-256 over the first and the last
/// MiB, and the lookup key over the big-endian size and both raw digests.
pub fn identity(path: &Path) -> Source {
    let bytes = std::fs::read(path).unwrap();
    let chunk = 1 << 20;
    let head = Sha256::digest(&bytes[..bytes.len().min(chunk)]);
    let tail = Sha256::digest(&bytes[bytes.len().saturating_sub(chunk)..]);
    let mut key = Sha256::new();
    key.update((bytes.len() as u64).to_be_bytes());
    key.update(head);
    key.update(tail);
    Source {
        file_name: path.file_name().unwrap().to_string_lossy().into_owned(),
        size_bytes: bytes.len() as u64,
        head_sha256: hex(&head),
        tail_sha256: hex(&tail),
        lookup_key: hex(&key.finalize()),
    }
}

/// What ffprobe reports about the clip's video track.
pub struct Probe {
    /// Decode order: pts, size, keyframe, CRC-32 of the packet bytes.
    pub packets: Vec<(i64, u32, bool, u32)>,
    pub track: Track,
}

pub fn number(value: &Value) -> u64 {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        .unwrap_or_else(|| panic!("not a number: {value}"))
}

pub fn probe(dir: &Path, name: &str) -> Probe {
    let json = |args: &[&str]| -> Value {
        let mut all = vec!["-v", "error", "-select_streams", "v:0", "-of", "json"];
        all.extend_from_slice(args);
        all.push(name);
        serde_json::from_slice(&tool("ffprobe", &all, dir).stdout).unwrap()
    };
    let packets = json(&[
        "-show_entries",
        "packet=pts,size,flags,data_hash",
        "-show_data_hash",
        "CRC32",
    ]);
    let packets = packets["packets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|packet| {
            let crc = packet["data_hash"]
                .as_str()
                .unwrap()
                .strip_prefix("CRC32:")
                .unwrap();
            (
                packet["pts"].as_i64().unwrap(),
                number(&packet["size"]) as u32,
                packet["flags"].as_str().unwrap().starts_with('K'),
                u32::from_str_radix(crc, 16).unwrap(),
            )
        })
        .collect();
    let streams = json(&[
        "-show_entries",
        "stream=width,height,time_base,extradata_hash",
        "-show_data_hash",
        "SHA256",
    ]);
    let stream = &streams["streams"][0];
    let (numerator, denominator) = stream["time_base"]
        .as_str()
        .unwrap()
        .split_once('/')
        .unwrap();
    Probe {
        packets,
        track: Track {
            container: "matroska".into(),
            codec: "hevc".into(),
            width: number(&stream["width"]) as u32,
            height: number(&stream["height"]) as u32,
            codec_private_sha256: stream["extradata_hash"]
                .as_str()
                .unwrap()
                .strip_prefix("SHA256:")
                .unwrap()
                .to_owned(),
            time_base: (numerator.parse().unwrap(), denominator.parse().unwrap()),
        },
    }
}

pub struct Clip {
    dir: tempfile::TempDir,
    pub probe: Probe,
}

pub fn look(name: &str, auto: bool) -> ManifestLook {
    let shots = L3
        .iter()
        .map(|&(min, avg, max)| {
            let mut trims = ShotTrims {
                l3: Some(L3Offsets::from_signed(min, avg, max).unwrap()),
                l8: Vec::new(),
                l2: Vec::new(),
            };
            if auto {
                let mut l8_100 = L8Trim::neutral(1);
                l8_100.trim_power = 1853;
                l8_100.trim_saturation_gain = 2171;
                let mut l8_600 = L8Trim::neutral(27);
                l8_600.trim_saturation_gain = 2171;
                let mut l2 = L2Trim::neutral(2081);
                l2.trim_saturation_gain = 2171;
                trims.l8 = vec![l8_100, l8_600];
                trims.l2 = vec![l2, L2Trim::neutral(2851)];
            }
            trims
        })
        .collect();
    ManifestLook {
        name: name.into(),
        shots,
    }
}

/// Appends an unspecified NAL unit of type 62, where Profile 8 carries its Dolby Vision RPU,
/// after every slice of an Annex B stream. No Dolby Vision configuration record labels it.
fn add_type_62_units(annex_b: &[u8]) -> Vec<u8> {
    let starts: Vec<usize> = (0..annex_b.len().saturating_sub(3))
        .filter(|&i| annex_b[i..i + 3] == [0, 0, 1])
        .collect();
    let mut out = Vec::with_capacity(annex_b.len() + 8 * starts.len());
    for (n, &start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(annex_b.len());
        out.extend_from_slice(&annex_b[start..end]);
        // Types 0-21 are slices (VCL); one slice per picture here.
        if (annex_b[start + 3] >> 1) & 63 <= 21 {
            out.extend_from_slice(&[0, 0, 1, 62 << 1, 1, 0x19, 0x08]);
        }
    }
    out
}

impl Clip {
    pub fn new() -> Self {
        Self::encode(false)
    }

    /// The same pictures without B-frames, with a type 62 unit after every slice: an
    /// unlabelled Dolby Vision stream. (A raw stream remuxes with timestamps only when
    /// decode order is display order.)
    pub fn with_type_62_units() -> Self {
        Self::encode(true)
    }

    fn encode(type_62: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let raw: Vec<u8> = (0..FRAMES).flat_map(frame_bytes).collect();
        std::fs::write(dir.path().join("frames.yuv"), raw).unwrap();
        let size = format!("{WIDTH}x{HEIGHT}");
        let (params, format, encoded) = if type_62 {
            (
                "lossless=1:bframes=0:keyint=8:min-keyint=8:scenecut=0:open-gop=0:",
                "hevc",
                "clip.hevc",
            )
        } else {
            (
                "lossless=1:bframes=3:b-adapt=0:keyint=8:min-keyint=8:scenecut=0:open-gop=0:",
                "matroska",
                "clip.mkv",
            )
        };
        let params = format!(
            "{params}log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:\
             range=limited:chromaloc=0"
        );
        #[rustfmt::skip]
        tool(
            "ffmpeg",
            &[
                "-hide_banner", "-loglevel", "error",
                "-f", "rawvideo", "-pix_fmt", "yuv420p10le", "-s", &size, "-r", "24",
                "-i", "frames.yuv",
                "-c:v", "libx265", "-x265-params", &params,
                "-f", format, encoded,
            ],
            dir.path(),
        );
        if type_62 {
            let annex_b = std::fs::read(dir.path().join("clip.hevc")).unwrap();
            std::fs::write(dir.path().join("rpu.hevc"), add_type_62_units(&annex_b)).unwrap();
            #[rustfmt::skip]
            tool(
                "ffmpeg",
                &[
                    "-hide_banner", "-loglevel", "error",
                    "-r", "24", "-i", "rpu.hevc", "-c", "copy", "-f", "matroska", "clip.mkv",
                ],
                dir.path(),
            );
        }
        let probe = probe(dir.path(), "clip.mkv");
        assert_eq!(probe.packets.len(), FRAMES);
        let clip = Self { dir, probe };
        clip.write("off.json", &clip.manifest(None));
        clip.write("l3.json", &clip.manifest(Some(look("l3", false))));
        clip.write("auto.json", &clip.manifest(Some(look("auto", true))));
        clip
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The manifest `mkvdovi manifest` would write for clip.mkv, from ffprobe and SHA-256.
    pub fn manifest(&self, look: Option<ManifestLook>) -> PlaybackManifest {
        let packets = &self.probe.packets;
        PlaybackManifest {
            producer: Producer {
                mkvdovi_version: "0.9.0".into(),
                analyzer_version: "0.9.0".into(),
                sidecar_version: Some(9),
                au_table_version: 1,
                rpu_builder_version: "0.9.0".into(),
                sidecar_sha256: Some("ab".repeat(32)),
                rpu_bin_sha256: None,
            },
            source: identity(&self.path("clip.mkv")),
            track: self.probe.track.clone(),
            aus: Aus {
                pts: packets.iter().map(|packet| packet.0).collect(),
                size: packets.iter().map(|packet| packet.1).collect(),
                non_picture: Vec::new(),
                irap_crc32: (0u64..)
                    .zip(packets)
                    .filter(|(_, packet)| packet.2)
                    .map(|(index, packet)| (index, packet.3))
                    .collect(),
            },
            leading_skipped: 0,
            analysis: json!({
                "luminance_mapping": "pq",
                "crop": {"x": 0, "y": TOP, "width": WIDTH, "height": BOTTOM - TOP},
            })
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
            shots: SHOTS
                .iter()
                .map(|&(start, (min, avg, max))| ManifestShot {
                    start,
                    l1: L1::new(min, avg, max),
                })
                .collect(),
            coverage: vec![Coverage {
                start: 0,
                end: FRAMES as u64,
                class: QualityClass::Full,
            }],
            look,
        }
    }

    pub fn write(&self, name: &str, manifest: &PlaybackManifest) {
        let text = serde_json::to_string_pretty(&manifest.to_json().unwrap()).unwrap();
        std::fs::write(self.path(name), text).unwrap();
    }

    pub fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_display_preview"))
            .args(args)
            .current_dir(self.dir.path())
            .output()
            .unwrap()
    }

    /// No `out` and no partial directory beside it.
    pub fn assert_no_output(&self, out: &str) {
        assert!(!self.path(out).exists(), "{out} exists");
        self.assert_no_partial(out);
    }

    pub fn assert_no_partial(&self, out: &str) {
        for entry in std::fs::read_dir(self.dir.path()).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.starts_with(&format!("{out}.partial-")),
                "{name} was left behind"
            );
        }
    }
}
