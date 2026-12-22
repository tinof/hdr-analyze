//! The chunks of synthetic films, without the analyzer or any tool: the log's records are made
//! here, and the finished manifest from the same measurements through the version 1 code.

use clap::Parser;
use serde_json::{json, Value};

use super::super::super::au_table::Pair;
use super::super::super::build;
use super::super::super::identity::{hex, sha256_hex, FileIdentity};
use super::super::header::{self, Settings};
use super::super::log::Record;
use super::*;
use crate::cli::Args;
use crate::film::{Address, Film};
use crate::look::{DarkWeight, LookParams, LookSource};
use crate::metadata::HdrFormat;
use crate::pipeline::config::settle_configuration;

#[path = "../../../../tests/support/live_parts.rs"]
mod live_parts;
use live_parts::assert_parts_are;

const HEAD: [u8; 32] = [0xaa; 32];
const SIZE: u64 = 1_000_000;

/// A film of shots with these lengths in measured frames, behind `leading` undecodable pictures.
struct TestFilm {
    lengths: Vec<u64>,
    leading: u64,
    /// MaxCLL and MaxFALL of the source.
    stated: Option<(u32, u32)>,
}

impl TestFilm {
    fn new(lengths: &[u64]) -> Self {
        Self {
            lengths: lengths.to_vec(),
            leading: 0,
            stated: Some((812, 204)),
        }
    }

    fn measured(&self) -> u64 {
        self.lengths.iter().sum()
    }

    fn pictures(&self) -> u64 {
        self.measured() + self.leading
    }

    /// The scene of each shot. Every value differs from the neighbours', and the light levels lie on
    /// both ends of the look's dark weight and between them.
    fn scenes(&self) -> Vec<Value> {
        let mut start = 0;
        let mut scenes = Vec::new();
        for (index, length) in self.lengths.iter().enumerate() {
            let index = index as u64;
            scenes.push(json!({
                "start": start, "end": start + length - 1, "min_pq_12bit": index % 5,
                "avg_luma_pq_12bit": 700, "avg_max_rgb_pq_12bit": 700 + index * 37 % 900,
                "max_pq_12bit": 2100 + index * 53 % 900, "mean_luminance_nits": 10.0,
            }));
            start += length;
        }
        scenes
    }

    fn light(&self, shot: usize) -> Vec<f64> {
        let nits = [2.0, 55.0, 14.0, 21.0, 7.5, 80.0, 28.0][shot % 7];
        // Only the middle frame has the value that the look takes.
        let length = self.lengths[shot];
        let start: u64 = self.lengths[..shot].iter().sum();
        let middle = (start + start + length - 1) / 2 - start;
        (0..length)
            .map(|frame| if frame == middle { nits } else { 9000.0 })
            .collect()
    }

    /// `[pts, size]` in decode order with two levels of B-frames, a packet without a picture, and
    /// the decode indices of that packet and of the IRAP pictures.
    fn rows(&self) -> (Vec<(i64, u32)>, Vec<u64>, Vec<(u64, u32)>) {
        let pictures = self.pictures();
        let mut order = vec![0];
        for first in (0..pictures).step_by(4) {
            let mini_gop = [4, 2, 1, 3].map(|offset| first + offset);
            order.extend(mini_gop.into_iter().filter(|&picture| picture < pictures));
        }
        let (mut rows, mut non_picture, mut irap) = (Vec::new(), Vec::new(), Vec::new());
        for picture in order {
            if picture == 300 {
                non_picture.push(rows.len() as u64);
                rows.push((picture as i64 * 42 + 1, 17));
            }
            if picture % 24 == 0 {
                irap.push((rows.len() as u64, picture as u32 + 7));
            }
            rows.push((picture as i64 * 42, 1000 + (picture * 97 % 501) as u32));
        }
        (rows, non_picture, irap)
    }

    /// The `aus` record of the rows `from..to`.
    fn aus(&self, from: usize, to: usize) -> Value {
        let (rows, non_picture, irap) = self.rows();
        let pts: Vec<i64> = rows[from..to].iter().map(|row| row.0).collect();
        let within = |index: u64| (from as u64..to as u64).contains(&index);
        json!({
            "record": "aus", "start": from, "count": to - from, "pts_first": pts[0],
            "pts_delta": pts.windows(2).map(|pair| pair[1] - pair[0]).collect::<Vec<_>>(),
            "size": rows[from..to].iter().map(|row| row.1).collect::<Vec<_>>(),
            "non_picture": non_picture.into_iter().filter(|&k| within(k)).collect::<Vec<_>>(),
            "irap_crc32": irap.into_iter().filter(|&(k, _)| within(k)).collect::<Vec<_>>(),
        })
    }

    fn shot(&self, index: usize) -> Value {
        json!({"record": "shot", "index": index, "scene": self.scenes()[index],
               "luminance_nits": self.light(index)})
    }

    fn sidecar_head(&self) -> Value {
        json!({
            "version": 9, "analyzer_version": "0.10.1",
            "source": {"file_name": "film.mkv", "size_bytes": SIZE, "width": 3840, "height": 2160,
                       "transfer_function": "PQ (SMPTE 2084)",
                       "leading_skipped_frames": self.leading},
            "analysis": {"downscale": 1, "sample_rate": 1, "gpu": true, "no_crop": false,
                         "luminance_mapping": "pq"},
            "crop_space": "full", "min_percentile": 0.1, "denoise_mode": "off",
            "peak_domain": "max-rgb", "peak_estimator": "max", "peak_source": "max",
            "peak_percentile": 99.99,
            "crop": {"x": 0, "y": 280, "width": 3840, "height": 1600},
        })
    }

    fn table_head(&self) -> Value {
        let digest = hex(&HEAD);
        json!({
            "analyzer_version": "0.10.1",
            "source": {"file_name": "film.mkv", "size_bytes": SIZE, "head_sha256": digest,
                       "tail_sha256": digest},
            "track": {"container": "matroska", "codec": "hevc", "width": 3840, "height": 2160,
                      "codec_private_sha256": digest, "time_base": [1, 1000]},
            "leading_skipped": self.leading,
            "scene": {"detector": "global", "metric": "hist", "threshold": 3.0, "min_length": 12},
        })
    }

    fn start(&self) -> Value {
        let mut start = self.table_head();
        start["record"] = json!("start");
        start["format"] = json!("hdr-analyze.live-log");
        start["version"] = json!(1);
        start["au_table_version"] = json!(1);
        start["sidecar"] = self.sidecar_head();
        start
    }

    /// A film whose MediaInfo answer is there, so no tool runs.
    fn address(&self) -> Address {
        let mut track = json!({
            "@type": "Video", "HDR_Format": "SMPTE ST 2086", "colour_primaries": "BT.2020",
            "MasteringDisplay_ColorPrimaries": "Display P3",
            "MasteringDisplay_Luminance": "min: 0.0050 cd/m2, max: 4000 cd/m2",
        });
        if let Some((max_cll, max_fall)) = self.stated {
            track["MaxCLL"] = json!(max_cll.to_string());
            track["MaxFALL"] = json!(max_fall.to_string());
        }
        let address = Address::parse("http://127.0.0.1:9/film.mkv").unwrap();
        let answer = json!({"media": {"track": [track]}});
        address.quick_mediainfo.set(Some(answer)).unwrap();
        address
    }

    fn settings<'a>(
        &self,
        address: &'a Address,
        args: &'a Args,
        look: Option<&'a Look>,
    ) -> Settings<'a> {
        Settings {
            film: Film::new("film.mkv", Some(address)),
            args,
            hdr_type: HdrFormat::Hdr10Unsupported,
            hlg_composer: None,
            look,
            identity: FileIdentity {
                size_bytes: SIZE,
                head: HEAD,
                tail: HEAD,
            },
        }
    }

    /// The version 1 manifest of this film, as `measured_manifest` builds it from the finished
    /// sidecar and AU table.
    fn finished(&self, look: Option<&Look>) -> PlaybackManifest {
        let light: Vec<f64> = (0..self.lengths.len())
            .flat_map(|k| self.light(k))
            .collect();
        let mut sidecar = self.sidecar_head();
        sidecar["source"]["stream_frames"] = json!(self.pictures());
        sidecar["scenes"] = json!(self.scenes());
        sidecar["frames"] = json!({"min_pq_12bit": vec![0; light.len()], "luminance_nits": light});
        sidecar["light_level"] = json!({"max_cll_nits": 777, "max_fall_nits": 111});
        let sidecar_bytes = serde_json::to_vec(&sidecar).unwrap();
        let mut table = self.table_head();
        table["version"] = json!(1);
        table["sidecar_sha256"] = json!(sha256_hex(&sidecar_bytes));
        table["aus"] = self.aus(0, self.rows().0.len());
        let table = serde_json::to_vec(&table).unwrap();
        let pair = Pair::from_bytes(&table, &sidecar_bytes, sidecar.clone()).unwrap();

        let address = self.address();
        let args = Args::try_parse_from(["mkvdovi"]).unwrap();
        let settings = self.settings(&address, &args, look);
        let mut measured =
            super::super::super::unmeasured(settings.film, settings.hdr_type, None, true);
        measured.l1_sidecar = Some(serde_json::from_value(sidecar).unwrap());
        let settled =
            settle_configuration(settings.film, &args, None, &mut measured, None, None).unwrap();
        let sidecar = measured.l1_sidecar.unwrap();
        let mut shots = metadata::sidecar_shots(&sidecar);
        if let Some(look) = look {
            let plans = look::plan(&SceneInput::from_sidecar(&sidecar), look).unwrap();
            for (shot, plan) in shots.shots.iter_mut().zip(plans) {
                shot.trims = plan.trims;
            }
        }
        build::manifest(&build::Inputs {
            file_name: "film.mkv".to_owned(),
            identity: settings.identity,
            pair: &pair,
            sidecar: &sidecar,
            settled: &settled,
            trim_targets: &[100, 600, 1000],
            hlg_composer: None,
            shots,
            look: look.map(Look::name),
        })
        .unwrap()
    }

    fn chunks(&self, look: Option<&Look>) -> (Value, Chunks) {
        let address = self.address();
        let args = Args::try_parse_from(["mkvdovi"]).unwrap();
        let Record::Start(start) = serde_json::from_value(self.start()).unwrap() else {
            panic!("a start record");
        };
        let (header, sidecar) =
            header::from_start(&start, &self.settings(&address, &args, look)).unwrap();
        let json = serde_json::from_str(&header).unwrap();
        (json, Chunks::new(&header, look.cloned(), sidecar).unwrap())
    }

    /// One past the highest decode index that the pictures up to the end of `shot` need.
    fn rows_for(&self, shot: usize) -> usize {
        let end = self.leading + self.lengths[..=shot].iter().sum::<u64>();
        let (rows, ..) = self.rows();
        let needed = rows.iter().rposition(|row| row.0 < end as i64 * 42);
        needed.unwrap() + 1
    }
}

/// Gives one record to `chunks` and returns every chunk that it finished.
fn feed(chunks: &mut Chunks, record: Value) -> Vec<Value> {
    match serde_json::from_value(record).unwrap() {
        Record::Aus(rows) => chunks.add_rows(rows).unwrap(),
        Record::Shot(shot) => chunks.add_shot(shot).unwrap(),
        Record::End {} => chunks.complete(),
        other => panic!("{other:?}"),
    }
    let mut written = Vec::new();
    while let Some(chunk) = chunks.next().unwrap() {
        written.push(serde_json::from_str(&chunk).unwrap());
    }
    written
}

/// How a log groups its `aus` records.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grouping {
    /// What each shot needs and this many rows more, as a decoder that reads ahead.
    Ahead(usize),
    /// Every row before the first shot.
    AllFirst,
    /// One record per row.
    Single,
}

const GROUPINGS: [Grouping; 5] = [
    Grouping::Ahead(0),
    Grouping::Ahead(1),
    Grouping::Ahead(61),
    Grouping::AllFirst,
    Grouping::Single,
];

/// The header and every chunk of the film from a log with this grouping, the last chunk included.
fn parts(film: &TestFilm, look: Option<&Look>, grouping: Grouping) -> (Value, Vec<Value>) {
    let (header, mut chunks) = film.chunks(look);
    let total = film.rows().0.len();
    let mut written = Vec::new();
    let mut held = 0;
    for shot in 0..film.lengths.len() {
        let to = match grouping {
            Grouping::Ahead(more) => (film.rows_for(shot) + more).min(total),
            Grouping::AllFirst => total,
            Grouping::Single => film.rows_for(shot),
        };
        let step = if grouping == Grouping::Single {
            1
        } else {
            total
        };
        while held < to {
            let next = to.min(held + step);
            written.extend(feed(&mut chunks, film.aus(held, next)));
            held = next;
        }
        written.extend(feed(&mut chunks, film.shot(shot)));
    }
    if held < total {
        written.extend(feed(&mut chunks, film.aus(held, total)));
    }
    written.extend(feed(&mut chunks, json!({"record": "end", "aus": total})));
    let last = chunks.last(&film.finished(look)).unwrap();
    written.push(serde_json::from_str(&last).unwrap());
    (header, written)
}

fn looks() -> Vec<Option<Look>> {
    let mut params = LookParams::AUTO;
    params.dark_weight = DarkWeight {
        full_at_nits: 4.0,
        none_at_nits: 40.0,
    };
    let source = LookSource::File {
        sha256: "0123456789ab".to_owned(),
    };
    vec![
        None,
        Some(Look::L3),
        Some(Look::auto()),
        Some(Look::Graded { params, source }),
    ]
}

/// 900 pictures in shots of many lengths.
const MIXED: [u64; 14] = [12, 90, 13, 130, 31, 240, 5, 60, 77, 12, 150, 18, 50, 12];

/// The project's main test, for every look and with leading pictures: joined, the parts are the
/// finished manifest. And their bytes do not depend on how the log groups its rows.
#[test]
fn the_parts_are_the_finished_manifest_however_the_log_groups_its_rows() {
    for leading in [0, 3] {
        for look in looks() {
            let film = TestFilm {
                leading,
                ..TestFilm::new(&MIXED)
            };
            let first = parts(&film, look.as_ref(), GROUPINGS[0]);
            let finished = film.finished(look.as_ref()).to_json().unwrap();
            assert_parts_are(&first.0, &first.1, &finished);
            for grouping in &GROUPINGS[1..] {
                let other = parts(&film, look.as_ref(), *grouping);
                assert!(other == first, "{grouping:?}, {look:?}");
            }
        }
    }
}

/// The borders by hand. Shot 3 brings chunk 0 to 245 pictures, shot 5 chunk 1 to 271, and shot 10
/// chunk 2 to 304; the last three shots are left.
#[test]
fn a_chunk_closes_at_the_first_shot_that_brings_it_to_240_pictures() {
    let borders = |lengths: &[u64], leading: u64| -> Vec<u64> {
        let film = TestFilm {
            leading,
            ..TestFilm::new(lengths)
        };
        let expected = parts(&film, None, Grouping::Ahead(30)).1;
        // The same borders with a look that waits for later shots.
        let graded = parts(&film, Some(&Look::auto()), Grouping::Ahead(30)).1;
        let ends = |chunks: Vec<Value>| -> Vec<u64> {
            let ends = chunks.iter().map(|chunk| chunk["covered_to"].as_u64());
            ends.map(Option::unwrap).collect()
        };
        let ends_without = ends(expected);
        assert_eq!(ends(graded), ends_without);
        ends_without
    };
    assert_eq!(borders(&MIXED, 0), [245, 516, 820, 900]);
    // The leading pictures count: they belong to shot 0.
    assert_eq!(borders(&[239, 100], 0), [339]);
    assert_eq!(borders(&[239, 100], 1), [240, 340]);
    assert_eq!(borders(&[240, 1], 0), [240, 241]);
    // The film's last shot never closes a chunk: nothing would be left for the last one.
    assert_eq!(borders(&[100, 140], 0), [240]);
    assert_eq!(borders(&[240, 240], 0), [240, 480]);
    assert_eq!(borders(&[5000], 0), [5000]);
    assert_eq!(borders(&[30], 0), [30]);
}

/// A chunk goes out as soon as nothing can change it. `auto` needs three later shots, `l3` and a
/// manifest without a look only a picture behind the chunk.
#[test]
fn a_chunk_waits_for_no_more_than_it_needs() {
    let film = TestFilm::new(&[120, 120, 20, 20, 20, 20, 20]);
    for (look, expected) in [
        (None, vec![0, 1, 0, 0, 0, 0, 0]),
        (Some(Look::L3), vec![0, 1, 0, 0, 0, 0, 0]),
        (Some(Look::auto()), vec![0, 0, 0, 0, 1, 0, 0]),
    ] {
        let (_, mut chunks) = film.chunks(look.as_ref());
        assert!(feed(&mut chunks, film.aus(0, 340)).is_empty());
        let written: Vec<usize> = (0..7)
            .map(|shot| feed(&mut chunks, film.shot(shot)).len())
            .collect();
        assert_eq!(written, expected, "{look:?}");
    }

    // Shot 1 may be the film's last one until a picture behind it is there. It ends with picture
    // 240, and the pictures up to it need no later one: the next packet is picture 244.
    let film = TestFilm::new(&[121, 120, 20]);
    let (_, mut chunks) = film.chunks(None);
    let needed = film.rows_for(1);
    assert_eq!(film.rows().0[needed].0, 244 * 42);
    assert!(feed(&mut chunks, film.aus(0, needed)).is_empty());
    assert!(feed(&mut chunks, film.shot(0)).is_empty());
    assert!(feed(&mut chunks, film.shot(1)).is_empty());
    assert_eq!(feed(&mut chunks, film.aus(needed, needed + 1)).len(), 1);
}

/// What the source does not state is a default in the header and is named there.
#[test]
fn unstated_light_levels_are_provisional_defaults() {
    for (stated, provisional, levels, finished) in [
        (Some((812, 204)), json!([]), (812, 204), (812, 204)),
        (
            None,
            json!(["max_content_light_level", "max_frame_average_light_level"]),
            // `dovi_rpu_builder`'s defaults, then the measured values.
            (1000, 400),
            (777, 111),
        ),
        // 0 is an unknown value. A MaxFALL is never above the MaxCLL.
        (
            Some((300, 0)),
            json!(["max_frame_average_light_level"]),
            (300, 300),
            (300, 111),
        ),
        (
            Some((0, 1200)),
            json!(["max_content_light_level"]),
            (1200, 1200),
            (1200, 1200),
        ),
    ] {
        let film = TestFilm {
            stated,
            ..TestFilm::new(&MIXED)
        };
        let (header, chunks) = parts(&film, None, Grouping::AllFirst);
        assert_eq!(header["provisional"], provisional, "{stated:?}");
        let level6 = |rpu: &Value| {
            let level6 = &rpu["level6"];
            let value = |key: &str| level6[key].as_u64().unwrap();
            (
                value("max_content_light_level"),
                value("max_frame_average_light_level"),
            )
        };
        assert_eq!(level6(&header["rpu"]), levels, "{stated:?}");
        let manifest = film.finished(None).to_json().unwrap();
        assert_eq!(level6(&manifest["rpu"]), finished, "{stated:?}");
        assert_parts_are(&header, &chunks, &manifest);
    }
}

#[test]
fn a_last_chunk_that_the_finished_manifest_contradicts_is_not_given_out() {
    let film = TestFilm::new(&MIXED);
    let complete = || {
        let (_, mut chunks) = film.chunks(None);
        feed(&mut chunks, film.aus(0, film.rows().0.len()));
        for shot in 0..film.lengths.len() {
            feed(&mut chunks, film.shot(shot));
        }
        feed(&mut chunks, json!({"record": "end"}));
        chunks
    };
    assert!(complete().last(&film.finished(None)).is_ok());

    let mut other = film.finished(None);
    other.shots[2].l1.avg_pq += 1;
    let reason = complete().last(&other).unwrap_err();
    assert!(reason.contains("shots.avg[2]"), "{reason}");
    let mut other = film.finished(None);
    other.rpu.level6.max_content_light_level = 813;
    let reason = complete().last(&other).unwrap_err();
    assert!(reason.contains("max_content_light_level"), "{reason}");
}

#[test]
fn records_out_of_order_are_errors() {
    let film = TestFilm::new(&MIXED);
    let shot = |value: Value| match serde_json::from_value(value).unwrap() {
        Record::Shot(shot) => shot,
        other => panic!("{other:?}"),
    };
    let rows = |value: Value| match serde_json::from_value(value).unwrap() {
        Record::Aus(rows) => rows,
        other => panic!("{other:?}"),
    };
    let (_, mut chunks) = film.chunks(None);
    chunks.add_rows(rows(film.aus(0, 50))).unwrap();
    for (from, to) in [(0, 50), (49, 60), (51, 60)] {
        let error = chunks.add_rows(rows(film.aus(from, to))).unwrap_err();
        assert!(error.contains("after 50 rows"), "{error}");
    }
    let error = chunks.add_shot(shot(film.shot(1))).unwrap_err();
    assert!(error.contains("not shot 0 from frame 0"), "{error}");
    chunks.add_shot(shot(film.shot(0))).unwrap();
    chunks.add_shot(shot(film.shot(0))).unwrap_err();
    let mut backwards = film.shot(1);
    backwards["scene"]["end"] = json!(3);
    chunks.add_shot(shot(backwards)).unwrap_err();
    chunks.add_shot(shot(film.shot(1))).unwrap();
}
