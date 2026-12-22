//! Small x265 clips for the tests of `light`, read back packet by packet.

use std::path::{Path, PathBuf};
use std::process::Command;

use ffmpeg_next::{codec, format, media, Packet};

/// The reason why a clip cannot be made here; a test prints it with `Skipping` and returns.
pub fn missing_tools() -> Option<String> {
    let runs = |tool: &str, argument: &str| Command::new(tool).arg(argument).output().ok();
    if runs("mkvmerge", "--version").is_none() {
        return Some("mkvmerge not found in PATH".into());
    }
    let Some(encoders) = runs("ffmpeg", "-encoders") else {
        return Some("ffmpeg not found in PATH".into());
    };
    let has_x265 = String::from_utf8_lossy(&encoders.stdout).contains("libx265");
    (!has_x265).then(|| "ffmpeg has no libx265 encoder".into())
}

macro_rules! require_clip_tools {
    () => {
        if let Some(reason) = crate::light::clip_fixtures::missing_tools() {
            eprintln!("Skipping light measurement test: {reason}");
            return;
        }
    };
}
pub(super) use require_clip_tools;

fn run(command: &mut Command) {
    let output = command.output().expect("the tool starts");
    assert!(
        output.status.success(),
        "{command:?}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Encodes 10-bit PQ frames of moving stripes with these x265 GOP options, headers at every
/// keyframe, and returns the Annex B stream.
pub fn encode(directory: &Path, frames: u32, options: &str) -> Vec<u8> {
    let path = directory.join("clip.hevc");
    run(Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
        ])
        // Stripes that move against a changing level: every picture differs from the others.
        .arg(
            "nullsrc=s=192x128:r=25,format=yuv420p10le,geq=\
             lum='200+mod(N*37\\,300)+mod(X*2+N*9\\,160)':cb='512+mod(N*5\\,60)':cr='512'",
        )
        .args(["-frames:v", &frames.to_string(), "-c:v", "libx265"])
        .args([
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p10le",
            "-x265-params",
        ])
        .arg(format!(
            "log-level=error:scenecut=0:b-adapt=0:repeat-headers=1:colorprim=bt2020:\
             transfer=smpte2084:colormatrix=bt2020nc:range=limited:{options}"
        ))
        .args(["-f", "hevc"])
        .arg(&path));
    std::fs::read(path).unwrap()
}

pub fn mux(directory: &Path, name: &str, stream: &[u8]) -> PathBuf {
    let raw = directory.join(format!("{name}.hevc"));
    std::fs::write(&raw, stream).unwrap();
    let file = directory.join(format!("{name}.mkv"));
    // Without compression a packet's bytes stand in the file as they are.
    run(Command::new("mkvmerge")
        .arg("-q")
        .arg("-o")
        .arg(&file)
        .args(["--compression", "0:none"])
        .arg(&raw));
    file
}

/// The NAL units of an Annex B stream, without start codes.
pub fn annex_b_units(stream: &[u8]) -> Vec<Vec<u8>> {
    let mut starts: Vec<usize> = Vec::new();
    let mut index = 0;
    while index + 3 <= stream.len() {
        if stream[index..index + 3] == [0, 0, 1] {
            starts.push(index + 3);
            index += 3;
        } else {
            index += 1;
        }
    }
    let ends = starts.iter().skip(1).map(|start| start - 3);
    starts
        .iter()
        .zip(ends.chain([stream.len()]))
        .map(|(&start, end)| {
            let unit = &stream[start..end];
            // A four-byte start code leaves its first zero on the unit before it.
            let length = unit.iter().rposition(|&byte| byte != 0).unwrap() + 1;
            unit[..length].to_vec()
        })
        .collect()
}

pub fn annex_b(units: &[Vec<u8>]) -> Vec<u8> {
    units
        .iter()
        .flat_map(|unit| [&[0, 0, 0, 1], unit.as_slice()].concat())
        .collect()
}

pub fn unit_type(unit: &[u8]) -> u8 {
    (unit[0] >> 1) & 0x3F
}

/// The video track of a clip.
pub struct Clip {
    pub parameters: codec::Parameters,
    pub packets: Vec<Packet>,
}

impl Clip {
    pub fn read(file: &Path) -> Self {
        ffmpeg_next::init().unwrap();
        // Some tests decode broken streams on purpose. FFmpeg then writes "Skipping ..." to
        // stderr, which the test gate reads as a skipped test.
        ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Quiet);
        let mut input = format::input(file).unwrap();
        let stream = input.streams().best(media::Type::Video).unwrap();
        assert_eq!(stream.index(), 0);
        let parameters = stream.parameters().clone();
        let packets = input.packets().map(|(_, packet)| packet).collect();
        Self {
            parameters,
            packets,
        }
    }

    /// The type of each packet's first slice.
    pub fn slice_types(&self) -> Vec<u8> {
        self.packets
            .iter()
            .map(|packet| {
                let units = super::nal::split(packet.data().unwrap(), 4).unwrap();
                units.iter().find(|unit| unit.kind < 32).unwrap().kind
            })
            .collect()
    }
}

/// `packet` with other bytes and the same timestamps and position.
pub fn with_data(packet: &Packet, data: &[u8]) -> Packet {
    let mut changed = Packet::copy(data);
    changed.set_pts(packet.pts());
    changed.set_dts(packet.dts());
    changed.set_position(packet.position());
    changed
}
