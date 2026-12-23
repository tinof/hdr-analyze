//! The expected light of every picture comes from one decoder that reads the whole clip.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::*;
use crate::light::clip_fixtures::{
    annex_b, annex_b_units, encode, mux, require_clip_tools, unit_type, Clip,
};

const OPEN_GOP: &str = "keyint=8:min-keyint=8:open-gop=1:bframes=3";
const CROP: CropRect = CropRect {
    x: 0,
    y: 0,
    width: 192,
    height: 128,
};

struct Fixture {
    file: PathBuf,
    clip: Clip,
    /// By pts, from the whole clip decoded in one go.
    expected: BTreeMap<i64, PictureLight>,
}

impl Fixture {
    fn new(directory: &Path, stream: &[u8]) -> Self {
        Self::read(mux(directory, "decode", stream))
    }

    fn read(file: PathBuf) -> Self {
        let clip = Clip::read(&file);
        let context = codec::context::Context::from_parameters(clip.parameters.clone()).unwrap();
        let mut decoder = context.decoder().video().unwrap();
        let mut expected = BTreeMap::new();
        let mut picture = frame::Video::empty();
        let mut drain = |decoder: &mut codec::decoder::Video| {
            while decoder.receive_frame(&mut picture).is_ok() {
                let light = measure_picture(&picture, &CROP, 0.1).unwrap();
                expected.insert(picture.pts().unwrap(), light);
            }
        };
        for packet in &clip.packets {
            decoder.send_packet(packet).unwrap();
            drain(&mut decoder);
        }
        decoder.send_eof().unwrap();
        drain(&mut decoder);
        Self {
            file,
            clip,
            expected,
        }
    }

    /// The packets of every keyframe, in decode order.
    fn keyframes(&self) -> Vec<usize> {
        let types = self.clip.slice_types();
        (0..types.len())
            .filter(|&index| types[index] >= 16)
            .collect()
    }

    fn pts(&self, packet: usize) -> i64 {
        self.clip.packets[packet].pts().unwrap()
    }

    /// Feeds packets `first..=last` and asks for the pictures of `wanted`.
    fn range(&self, first: usize, last: usize, wanted: impl Iterator<Item = usize>) -> DecodeRange {
        DecodeRange {
            position: self.clip.packets[first].position() as i64,
            packets: (first..=last).map(|packet| self.pts(packet)).collect(),
            wanted: wanted.map(|packet| self.pts(packet)).collect(),
            sets: None,
        }
    }

    fn run(&self, workers: usize, jobs: Vec<Job>) -> Result<Vec<Measured>> {
        let media = MediaSource::new(self.file.to_str().unwrap(), None)?;
        let source = Source {
            media: &media,
            stream: 0,
            parameters: self.clip.parameters.clone(),
            crop: CROP,
            min_percentile: 0.1,
        };
        with_workers(&source, workers, |pool| {
            let mut results = Vec::new();
            for job in jobs {
                pool.submit(job)?;
            }
            while let Some(result) = pool.finished(true)? {
                results.push(result);
            }
            Ok(results)
        })
    }

    fn check(&self, results: &[Measured], pictures: usize) {
        let measured: BTreeMap<i64, PictureLight> = results
            .iter()
            .flat_map(|result| result.pictures.iter().copied())
            .collect();
        assert_eq!(measured.len(), pictures);
        for (pts, light) in measured {
            assert_eq!(light, self.expected[&pts], "pts {pts}");
        }
    }
}

fn error(result: Result<Vec<Measured>>) -> String {
    match result {
        Ok(_) => panic!("the job should fail"),
        Err(error) => format!("{error:#}"),
    }
}

#[test]
fn keyframes_and_ranges_give_the_pictures_of_a_full_decode() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let stream = encode(directory.path(), 40, OPEN_GOP);
    let clip = Fixture::new(directory.path(), &stream);
    let distinct: std::collections::BTreeSet<u64> = clip
        .expected
        .values()
        .map(|light| light.avg_max_rgb_pq.to_bits())
        .collect();
    assert_eq!(distinct.len(), 40, "a mixed-up picture must show");
    let keyframes = clip.keyframes();
    assert_eq!(keyframes.len(), 5);
    // Three leading pictures follow each keyframe but the first.
    let trailing = |index: usize| keyframes[index] + 4;
    let last_leading = keyframes[2] + 3;
    let types = clip.clip.slice_types();
    assert!(types[last_leading] >= 8 && types[last_leading + 1] < 2);

    // From the second keyframe through the third and its leading pictures, which need the
    // pictures before their own keyframe; and from the fourth to the end.
    let between = (trailing(1)..=last_leading).filter(|&packet| packet != keyframes[2]);
    let ranges = [
        clip.range(keyframes[1], last_leading, between),
        clip.range(keyframes[3], 39, trailing(3)..40),
    ];
    let pictures = keyframes.len() + ranges[0].wanted.len() + ranges[1].wanted.len() - 1;
    let alone = keyframes.iter().map(|&packet| Job::Keyframe {
        packet: clip.clip.packets[packet].clone(),
        sets: None,
    });
    let jobs = || {
        alone
            .clone()
            .chain(ranges.clone().map(Job::Range))
            .collect()
    };
    for workers in [1, 3] {
        let results = clip.run(workers, jobs()).unwrap();
        assert_eq!(results.len(), 7);
        // The fifth keyframe is measured on its own and in the last range.
        clip.check(&results, pictures);
    }
}

/// Its keyframe alone cannot decode a RASL picture; the decoder leaves it out without an error.
#[test]
fn a_wanted_picture_that_does_not_come_out_is_an_error() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let stream = encode(directory.path(), 24, OPEN_GOP);
    let clip = Fixture::new(directory.path(), &stream);
    let entry = clip.keyframes()[1];
    let range = clip.range(entry, entry + 1, entry + 1..entry + 2);
    let error = error(clip.run(1, vec![Job::Range(range)]));
    assert!(error.contains("output 0 of 1 pictures"), "{error}");
}

/// Left out are the leading pictures of the first keyframe, unless one carries parameter sets,
/// and none of a later keyframe.
#[test]
fn only_the_undecodable_pictures_at_the_start_are_left_out() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let clip = Fixture::new(directory.path(), &encode(directory.path(), 32, OPEN_GOP));
    let entry = clip.keyframes()[1];
    let mut start = UndecodableStart::new(&clip.clip.parameters);
    let mut packets = clip.clip.packets[entry..].to_vec();
    let sets = [0, 0, 0, 3, 34 << 1, 1, 0xFF];
    let second = [&sets, packets[2].data().unwrap()].concat();
    packets[2] = crate::light::clip_fixtures::with_data(&packets[2], &second);
    let left_out: Vec<usize> = (0..packets.len())
        .filter(|&index| start.contains(&packets[index]))
        .collect();
    assert_eq!(left_out, [1, 3]);
}

#[test]
fn the_pictures_of_every_temporal_layer_are_decoded() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    // x265 3.x knows the option as a switch, x265 4 as the number of layers.
    let highest_layer = |stream: &[u8]| {
        let units = annex_b_units(stream);
        units.iter().map(|unit| (unit[1] & 7) - 1).max()
    };
    let stream = ["3", "1"]
        .map(|layers| format!("{OPEN_GOP}:temporal-layers={layers}"))
        .iter()
        .map(|options| encode(directory.path(), 24, options))
        .find(|stream| highest_layer(stream) > Some(0))
        .expect("x265 writes temporal layers");
    let clip = Fixture::new(directory.path(), &stream);
    let results = clip.run(1, vec![Job::Range(clip.range(0, 23, 0..24))]);
    clip.check(&results.unwrap(), 24);
}

/// Turns the parameter sets in these packets into units of a reserved type, in the file.
fn hide_parameter_sets(file: &Path, packets: &[usize]) {
    let clip = Clip::read(file);
    let mut bytes = std::fs::read(file).unwrap();
    for &packet in packets {
        let packet = &clip.packets[packet];
        let data = packet.data().unwrap();
        let block = packet.position() as usize;
        let start = block
            + bytes[block..]
                .windows(data.len())
                .position(|window| window == data)
                .unwrap();
        for unit in split(data, 4).unwrap() {
            if (32..=34).contains(&unit.kind) {
                let offset = unit.data.as_ptr() as usize - data.as_ptr() as usize;
                bytes[start + offset] = 41 << 1;
            }
        }
    }
    std::fs::write(file, bytes).unwrap();
}

/// The second half of the clip has another PPS, and only the first keyframe of each half carries
/// its sets.
#[test]
fn a_later_keyframe_gets_the_parameter_sets_in_force() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let halves = ["signhide=1", "signhide=0:cbqpoffs=3"].map(|pps| {
        let options = format!("keyint=8:min-keyint=8:open-gop=0:bframes=3:{pps}");
        encode(directory.path(), 16, &options)
    });
    let file = mux(directory.path(), "decode", &halves.concat());
    // mkvmerge repeats the sets at every keyframe; other muxers leave a stream as it is.
    hide_parameter_sets(&file, &[8, 24]);
    let clip = Fixture::read(file);
    let mut order = crate::light::order::StreamOrder::new(&clip.clip.parameters).unwrap();
    let mut sets = Vec::new();
    for packet in &clip.clip.packets {
        order.observe(packet.pts().unwrap(), packet).unwrap();
        sets.push(order.changed_sets());
    }
    let keyframes = clip.keyframes();
    assert_eq!(keyframes, [0, 8, 16, 24]);
    // The codec record holds one PPS, so either the second or the last keyframe needs its own.
    let needy = if sets[8].is_some() { 8 } else { 24 };
    assert!(sets[needy].is_some());
    let jobs = |sets: Option<Arc<[u8]>>| {
        let range = clip.range(needy, needy + 7, needy + 1..needy + 8);
        let packet = clip.clip.packets[needy].clone();
        [
            Job::Keyframe {
                packet,
                sets: sets.clone(),
            },
            Job::Range(DecodeRange { sets, ..range }),
        ]
    };
    let results = clip.run(2, jobs(sets[needy].clone()).into()).unwrap();
    clip.check(&results, 8);

    // Without them the same jobs fail or measure something else.
    for job in jobs(None) {
        let wrong = match clip.run(1, vec![job]) {
            Ok(results) => results[0]
                .pictures
                .iter()
                .any(|(pts, light)| *light != clip.expected[pts]),
            Err(_) => true,
        };
        assert!(wrong);
    }
}

/// A picture that other pictures refer to is gone from the stream. Its absence shows in no
/// timestamp and the keyframes are fine. FFmpeg 8 (libavcodec 62) skips the pictures it cannot
/// decode, without an error, so they are missing. Up to 7.1 it puts a grey picture in the gap and
/// does not say so (`generate_missing_ref`); a full decode has the same values then.
#[test]
fn a_picture_without_its_reference_is_not_measured_unlike_a_full_decode() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let mut units = annex_b_units(&encode(directory.path(), 24, OPEN_GOP));
    let reference = units.iter().position(|unit| unit_type(unit) == 1).unwrap();
    units.remove(reference);
    let clip = Fixture::new(directory.path(), &annex_b(&units));
    let result = clip.run(1, vec![Job::Range(clip.range(0, 7, 1..8))]);
    if codec::version() >> 16 >= 62 {
        let error = error(result);
        assert!(error.contains("of 7 pictures"), "{error}");
    } else {
        clip.check(&result.unwrap(), 7);
    }
}

#[test]
fn a_file_that_reads_differently_the_second_time_is_an_error() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let clip = Fixture::new(directory.path(), &encode(directory.path(), 24, OPEN_GOP));
    let entry = clip.keyframes()[1];
    let good = clip.range(entry, entry + 7, entry + 4..entry + 8);
    clip.check(&clip.run(1, vec![Job::Range(good.clone())]).unwrap(), 4);

    let mut renamed = good.clone();
    renamed.packets[1] += 1;
    let message = error(clip.run(1, vec![Job::Range(renamed)]));
    assert!(message.contains("not found again"), "{message}");

    // Past the position of its keyframe the search stops.
    let mut lost = good;
    lost.packets[0] += 1;
    let message = error(clip.run(1, vec![Job::Range(lost)]));
    assert!(message.contains("not found again"), "{message}");
}

/// The queue holds two jobs per worker, and the caller must not wait for a worker that stopped.
#[test]
fn an_error_ends_a_run_with_more_jobs_than_the_queue_holds() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let clip = Fixture::new(directory.path(), &encode(directory.path(), 24, OPEN_GOP));
    let entry = clip.keyframes()[1];
    let jobs = (0..20)
        .map(|_| Job::Range(clip.range(entry, entry + 1, entry + 1..entry + 2)))
        .collect();
    assert!(error(clip.run(2, jobs)).contains("output 0 of 1 pictures"));
}

/// Memory of this process that no file backs, in MB.
#[cfg(target_os = "linux")]
fn resident_mb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|line| line.starts_with("RssAnon:"));
    let kb = line
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap();
    kb.parse::<u64>().unwrap() / 1024
}

/// A film's audio is a few MB for every minute of it, and the run reads all of it.
#[cfg(target_os = "linux")]
#[test]
fn the_packets_of_other_streams_are_freed() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let video = mux(
        directory.path(),
        "video",
        &encode(directory.path(), 16, OPEN_GOP),
    );
    let film = directory.path().join("film.mkv");
    // 8 channels of 32 bits at 192 kHz: 184 MB in 30 seconds.
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&video)
        .args([
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=r=192000:d=30,aformat=channel_layouts=7.1",
        ])
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c:v",
            "copy",
            "-c:a",
            "pcm_s32le",
        ])
        .arg(&film)
        .status()
        .unwrap();
    assert!(made.success());
    assert!(film.metadata().unwrap().len() > 170 << 20);

    let media = MediaSource::new(film.to_str().unwrap(), None).unwrap();
    let mut reader = media.open().unwrap();
    let before = resident_mb();
    let mut pictures = 0;
    while let Some(packet) = next_packet(&media, &mut reader, 0).unwrap() {
        assert_eq!(packet.stream(), 0);
        pictures += 1;
    }
    assert_eq!(pictures, 16);
    // The other tests of this process use memory too, but far less than the audio.
    let grown = resident_mb().saturating_sub(before);
    assert!(grown < 90, "{grown} MB more after reading the file");
}
