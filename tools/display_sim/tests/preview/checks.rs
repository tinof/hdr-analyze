//! What the end-to-end tests read back: CSV and PNG readers, hand-derived colour values and
//! the checks of a full run.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Output;

use display_sim::preview::image::{DIFF_ZERO, GAP, GAP_CODE};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::clip::{
    halves, hex, identity, Clip, Probe, FRAMES, HEIGHT, L3, PANELS, SAMPLES, SHOTS, WIDTH, WRITTEN,
};

pub fn succeed(output: &Output) {
    assert!(
        output.status.success(),
        "display_preview failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn read_csv(path: &Path) -> Vec<HashMap<String, String>> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap().split(',').collect();
    lines
        .map(|line| {
            let cells: Vec<&str> = line.split(',').collect();
            assert_eq!(cells.len(), header.len(), "{line}");
            header
                .iter()
                .zip(cells)
                .map(|(name, cell)| (name.to_string(), cell.to_owned()))
                .collect()
        })
        .collect()
}

/// A decoded PNG: width, height, samples, bit depth, cICP and whether it has an sRGB chunk.
pub struct Png {
    pub width: usize,
    pub height: usize,
    pub samples: Vec<u16>,
    pub depth: u8,
    pub cicp: Option<[u8; 4]>,
    pub srgb: bool,
}

pub fn read_png(path: &Path) -> Png {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut buffer).unwrap();
    let info = reader.info();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    let bytes = &buffer[..frame.buffer_size()];
    let (depth, samples) = match info.bit_depth {
        png::BitDepth::Sixteen => (
            16,
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_be_bytes(pair))
                .collect(),
        ),
        png::BitDepth::Eight => (8, bytes.iter().map(|&byte| u16::from(byte)).collect()),
        other => panic!("{other:?}"),
    };
    Png {
        width: info.width as usize,
        height: info.height as usize,
        samples,
        depth,
        cicp: info.coding_independent_code_points.map(|cicp| {
            [
                cicp.color_primaries,
                cicp.transfer_function,
                cicp.matrix_coefficients,
                u8::from(cicp.is_video_full_range_image),
            ]
        }),
        srgb: info.srgb.is_some(),
    }
}

impl Png {
    pub fn pixel(&self, x: usize, y: usize) -> [u16; 3] {
        let at = 3 * (y * self.width + x);
        [self.samples[at], self.samples[at + 1], self.samples[at + 2]]
    }
}

/// ST 2084, written out here: PQ value to nits.
pub fn pq_to_nits(e: f64) -> f64 {
    let (m1, m2) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0);
    let (c1, c2, c3) = (
        3424.0 / 4096.0,
        2413.0 / 4096.0 * 32.0,
        2392.0 / 4096.0 * 32.0,
    );
    let p = e.powf(1.0 / m2);
    10000.0 * ((p - c1).max(0.0) / (c2 - c3 * p)).powf(1.0 / m1)
}

/// BT.2020 non-constant luminance decoding of limited-range codes, written out here:
/// Y' = (Y - 64) / 876, Cb' = (Cb - 512) / 896, R' = Y' + 1.4746 Cr', B' = Y' + 1.8814 Cb',
/// G' = (Y' - 0.2627 R' - 0.0593 B') / 0.6780.
pub fn rgb_prime((y, cb, cr): (u16, u16, u16)) -> [f64; 3] {
    let y = (f64::from(y) - 64.0) / 876.0;
    let cb = (f64::from(cb) - 512.0) / 896.0;
    let cr = (f64::from(cr) - 512.0) / 896.0;
    let r = y + 1.4746 * cr;
    let b = y + 1.8814 * cb;
    [r, (y - 0.2627 * r - 0.0593 * b) / 0.6780, b]
}

/// A 16-bit PQ PNG code.
pub fn code16(pq: f64) -> u16 {
    (pq * 65535.0).round() as u16
}

pub fn close(got: f64, want: f64, relative: f64, what: &str) {
    assert!(
        (got / want - 1.0).abs() <= relative,
        "{what}: {got} against {want}"
    );
}

pub fn shot_of(stream: u64) -> usize {
    SHOTS
        .iter()
        .rposition(|&(start, _)| start <= stream)
        .unwrap()
}

/// Checkpoint 1: the frame-to-shot table follows ffprobe's packets through the B-frame
/// reordering, and the shot codes keep measured, written and look values apart.
pub fn check_tables(out: &Path, probe: &Probe) {
    let map = read_csv(&out.join("frame_map.csv"));
    assert_eq!(map.len(), FRAMES);
    let mut sorted: Vec<i64> = probe.packets.iter().map(|packet| packet.0).collect();
    sorted.sort_unstable();
    let mut reordered = false;
    for (stream, row) in map.iter().enumerate() {
        let decode = probe
            .packets
            .iter()
            .position(|packet| packet.0 == sorted[stream])
            .unwrap();
        reordered |= decode != stream;
        let shot = shot_of(stream as u64);
        let start = SHOTS[shot].0;
        let want = [
            ("stream_frame", stream.to_string()),
            ("pts", sorted[stream].to_string()),
            ("decode_index", decode.to_string()),
            ("decoded_frame", stream.to_string()),
            ("shot", shot.to_string()),
            ("shot_start", start.to_string()),
            (
                "scene_refresh",
                u8::from(start == stream as u64).to_string(),
            ),
            ("coverage", "full".to_owned()),
            ("selected", "1".to_owned()),
            (
                "sample",
                u8::from(SAMPLES.contains(&(stream as u64))).to_string(),
            ),
        ];
        for (column, value) in want {
            assert_eq!(
                row[column], value,
                "frame_map.csv stream frame {stream}, {column}"
            );
        }
    }
    assert!(reordered, "the clip must reorder pictures");

    let shots = read_csv(&out.join("shots.csv"));
    assert_eq!(shots.len(), 9);
    for (row, (shot, look)) in shots
        .iter()
        .zip((0..3).flat_map(|shot| ["off", "l3", "auto"].map(|look| (shot, look))))
    {
        let (measured, written) = (SHOTS[shot].1, WRITTEN[shot]);
        let l3 = if look == "off" {
            [String::new(), String::new(), String::new()]
        } else {
            [L3[shot].0, L3[shot].1, L3[shot].2].map(|value| value.to_string())
        };
        let want = [
            ("shot", shot.to_string()),
            ("look", look.to_owned()),
            ("measured_l1_min", measured.0.to_string()),
            ("measured_l1_avg", measured.1.to_string()),
            ("measured_l1_max", measured.2.to_string()),
            ("written_l1_min", written.0.to_string()),
            ("written_l1_avg", written.1.to_string()),
            ("written_l1_max", written.2.to_string()),
            ("l3_min", l3[0].clone()),
            ("l3_avg", l3[1].clone()),
            ("l3_max", l3[2].clone()),
            (
                "l8_targets",
                if look == "auto" { "1 27" } else { "" }.to_owned(),
            ),
            (
                "l2_targets",
                if look == "auto" { "2081 2851" } else { "" }.to_owned(),
            ),
        ];
        for (column, value) in want {
            assert_eq!(row[column], value, "shots.csv shot {shot} {look}, {column}");
        }
    }
}

pub const STATS: [&str; 9] = [
    "mean_nits",
    "p01_nits",
    "p50_nits",
    "p99_nits",
    "peak_nits",
    "black_share",
    "peak_share",
    "over_peak_share",
    "sdr_clip_share",
];

/// frames.csv: one row per frame, variant and panel; identical statistics for every look, the
/// written L1 as curve input, the source luminance by hand on the grey fade, and the no-op
/// panels passing it through.
pub fn check_frames(out: &Path) {
    let rows = read_csv(&out.join("frames.csv"));
    assert_eq!(rows.len(), FRAMES * 3 * PANELS.len());
    let mut groups: BTreeMap<(u64, String), Vec<&HashMap<String, String>>> = BTreeMap::new();
    for row in &rows {
        let stream: u64 = row["stream_frame"].parse().unwrap();
        let shot = shot_of(stream);
        assert_eq!(row["mode"], "open");
        assert_eq!(row["curve"], "spline");
        assert_eq!(row["shot"], shot.to_string());
        assert_eq!(row["l1_max_written"], WRITTEN[shot].2.to_string());
        assert_eq!(row["l1_avg_written"], WRITTEN[shot].1.to_string());
        let peak: f64 = row["panel_nits"].parse().unwrap();
        assert!(row["peak_nits"].parse::<f64>().unwrap() <= peak * (1.0 + 1e-4));
        if row["variant"] == "reference" {
            assert_eq!(row["delta_mean_nits"], "");
            assert_eq!(row["boundary"], "");
        } else {
            for column in [
                "delta_mean_nits",
                "delta_p01_nits",
                "delta_p50_nits",
                "delta_p99_nits",
                "delta_peak_nits",
            ] {
                assert_eq!(row[column], "0", "{column}");
            }
            let boundary = match stream {
                0 => "first",
                6 | 10 => "cut",
                _ => "continues",
            };
            assert_eq!(row["boundary"], boundary, "stream frame {stream}");
            let step = if boundary == "continues" { "0" } else { "" };
            assert_eq!(row["step_delta_mean_nits"], step, "stream frame {stream}");
        }
        groups
            .entry((stream, row["panel_nits"].clone()))
            .or_default()
            .push(row);
    }
    for ((stream, panel), group) in &groups {
        assert_eq!(
            group
                .iter()
                .map(|row| row["variant"].as_str())
                .collect::<Vec<_>>(),
            ["reference", "candidate-1", "candidate-2"]
        );
        for column in STATS {
            assert!(
                group.iter().all(|row| row[column] == group[0][column]),
                "stream frame {stream} at {panel} nits: {column} differs between looks"
            );
        }
        if *stream >= 10 {
            // Grey everywhere in the active area: luminance = EOTF(Y'); the bars stay out.
            let grey = halves(*stream as usize)[0];
            let nits = pq_to_nits((f64::from(grey.0) - 64.0) / 876.0);
            let row = group[0];
            close(
                row["source_mean_nits"].parse().unwrap(),
                nits,
                1e-9,
                "source mean",
            );
            close(
                row["source_peak_nits"].parse().unwrap(),
                nits,
                1e-9,
                "source peak",
            );
            // Written max 2800 (534 nits) is a no-op on the 600- and 1000-nit panels.
            if panel != "100" {
                for column in ["mean_nits", "p01_nits", "p50_nits", "p99_nits", "peak_nits"] {
                    close(row[column].parse().unwrap(), nits, 1e-4, column);
                }
            } else {
                assert!(row["mean_nits"].parse::<f64>().unwrap() < nits);
            }
        }
        assert_eq!(group[0]["source_luma_codes_outside"], "0");
        assert_eq!(group[0]["source_chroma_codes_outside"], "0");
        // Out of domain, counted over the whole frame: the patch's chroma bleeds into the bar
        // rows next to it. Row 7 takes 0.25 of chroma row 4 and row 56 0.25 of row 27, with
        // Y' = 0, so R' and B' take opposite signs (red: R' = 1.4746 x 0.25 x 188/896 > 0,
        // B' = 1.8814 x 0.25 x -112/896 < 0). Luma columns 47-95 of both rows: 98 pixels.
        let outside = if *stream < 10 { "98" } else { "0" };
        assert_eq!(
            group[0]["source_rgb_outside"], outside,
            "stream frame {stream}"
        );
    }
}

/// Checkpoint 2 in pixels: byte-identical target frames for off, l3 and auto; the source frames
/// hold the hand-decoded codes; sheets and difference images keep their layout.
pub fn check_images(out: &Path) {
    for sample in SAMPLES {
        let name = format!("s{sample:06}.png");
        let source = read_png(&out.join("frames/source").join(&name));
        assert_eq!(
            (source.width, source.height, source.depth),
            (WIDTH, HEIGHT, 16)
        );
        assert_eq!(source.cicp, Some([9, 16, 0, 1]));
        // PQ(EOTF(R')) = R': the source frame's codes are 65535 R'G'B', within the round trip.
        let [left, right] = halves(sample as usize);
        for (x, half) in [(12, left), (72, right)] {
            let want = rgb_prime(half).map(code16);
            let got = source.pixel(x, 30);
            for channel in 0..3 {
                assert!(
                    got[channel].abs_diff(want[channel]) <= 1,
                    "sample {sample} at x {x}: {got:?} against {want:?}"
                );
            }
        }
        assert_eq!(source.pixel(5, 2), [0; 3], "the bars are PQ 0");
        for panel in PANELS {
            let panel_dir = format!("p{panel}");
            let targets: Vec<Vec<u8>> = ["reference", "candidate-1", "candidate-2"]
                .iter()
                .map(|variant| {
                    std::fs::read(
                        out.join("frames")
                            .join(&panel_dir)
                            .join(variant)
                            .join(&name),
                    )
                    .unwrap()
                })
                .collect();
            assert!(
                targets[1] == targets[0] && targets[2] == targets[0],
                "sample {sample} at {panel} nits"
            );
            let target = read_png(
                &out.join("frames")
                    .join(&panel_dir)
                    .join("reference")
                    .join(&name),
            );
            assert_eq!((target.depth, target.cicp), (16, Some([9, 16, 0, 1])));

            let sheet = read_png(&out.join("sheets").join(&panel_dir).join(&name));
            assert!(sheet.srgb && sheet.depth == 8 && sheet.cicp.is_none());
            assert_eq!((sheet.width, sheet.height), (3 * WIDTH + 2 * GAP, HEIGHT));
            for y in 0..HEIGHT {
                for x in 0..WIDTH {
                    let tile = sheet.pixel(x, y);
                    assert_eq!(sheet.pixel(x + WIDTH + GAP, y), tile);
                    assert_eq!(sheet.pixel(x + 2 * (WIDTH + GAP), y), tile);
                }
                assert_eq!(sheet.pixel(WIDTH, y), [u16::from(GAP_CODE); 3]);
            }
            let diff = read_png(&out.join("diffs").join(&panel_dir).join(&name));
            assert_eq!((diff.width, diff.height), (2 * WIDTH + GAP, HEIGHT));
            for y in 0..HEIGHT {
                for x in (0..WIDTH).chain(WIDTH + GAP..2 * WIDTH + GAP) {
                    assert_eq!(diff.pixel(x, y), DIFF_ZERO.map(u16::from));
                }
            }
        }
        // The cut: a red patch before it, a blue one after.
        if sample == 2 {
            let [r, _, b] = source.pixel(72, 30);
            assert!(r > b);
        }
        if sample == 7 {
            let [r, _, b] = source.pixel(72, 30);
            assert!(b > r);
        }
    }
}

/// run.json: versioned, the exact curve inputs per shot and look, and a hash of every file.
pub fn check_record(out: &Path, clip: &Clip) {
    let record: Value =
        serde_json::from_slice(&std::fs::read(out.join("run.json")).unwrap()).unwrap();
    assert_eq!(record["format"], "hdr-analyze.display-preview-run");
    assert_eq!(record["version"], 1);
    assert_eq!(record["mode"], "open");
    assert_eq!(record["model"], "Open curve · L1 only");
    assert_eq!(record["caveat"], "Dolby display response unknown");
    let source = identity(&clip.path("clip.mkv"));
    assert_eq!(
        record["inputs"]["source"]["lookup_key"],
        source.lookup_key.as_str()
    );
    assert_eq!(record["inputs"]["source"]["size_bytes"], source.size_bytes);
    assert_eq!(record["stream"]["pictures"], FRAMES as u64);
    assert_eq!(record["curve"]["name"], "spline");
    assert_eq!(record["source_range"]["min_pq"], 62);
    assert_eq!(record["source_range"]["max_pq"], 3079);
    assert_eq!(record["decode"]["tags"]["chroma_location"], "Left");
    for (shot, entry) in record["shots"].as_array().unwrap().iter().enumerate() {
        let (min, avg, max) = WRITTEN[shot];
        assert_eq!(
            entry["written_l1"],
            json!({"min": min, "avg": avg, "max": max})
        );
        for (variant, look) in entry["variants"]
            .as_array()
            .unwrap()
            .iter()
            .zip(["off", "l3", "auto"])
        {
            assert_eq!(variant["look"], look);
            assert_eq!(variant["curve_inputs"]["l1_max_code"], f64::from(max));
            assert_eq!(variant["curve_inputs"]["l1_avg_code"], f64::from(avg));
            assert_eq!(variant["trims"]["applied"], "none (open mode)");
            if look == "off" {
                assert!(variant["trims"]["l3"].is_null());
            } else {
                let (min, avg, max) = L3[shot];
                assert_eq!(
                    variant["trims"]["l3"],
                    json!({"min": min, "avg": avg, "max": max})
                );
            }
        }
        // The dark shot (written max 2081, about 100 nits) is a no-op on 600 and 1000 nits.
        if shot == 1 {
            assert_eq!(
                entry["variants"][0]["curve_inputs"]["noop_on_panels_nits"],
                json!([600.0, 1000.0])
            );
        }
    }
    check_hashes(out, &record);
    let page = std::fs::read_to_string(out.join("index.html")).unwrap();
    for text in [
        "Open curve · L1 only",
        "Dolby display response unknown",
        "sheets/p600/s000007.png",
        "diffs/p1000/s000012.png",
        "legend.png",
    ] {
        assert!(page.contains(text), "index.html lacks {text}");
    }
    assert!(!page.contains("<script") && !page.contains("http"));
}

/// run.json hashes every other file of the package, and only those.
pub fn check_hashes(out: &Path, record: &Value) {
    let outputs = record["outputs"].as_object().unwrap();
    let mut files = Vec::new();
    let mut pending = vec![out.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push(
                    path.strip_prefix(out)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    files.retain(|file| file != "run.json");
    files.sort();
    assert_eq!(outputs.keys().cloned().collect::<Vec<_>>(), files);
    for (file, digest) in outputs {
        assert_eq!(
            digest.as_str().unwrap(),
            hex(&Sha256::digest(std::fs::read(out.join(file)).unwrap())),
            "{file}"
        );
    }
}
