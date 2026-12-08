//! Synthetic ground-truth accuracy test.
//!
//! Builds a lossless (FFV1) PQ clip whose peak luminance is known by construction,
//! runs the analyzer on it, and asserts the measured per-frame peak matches the
//! constructed value to within a quarter of one 12-bit PQ code (lossless codec,
//! so the only slack needed is the measurement format's internal quantization).
//!
//! Skips when `ffmpeg` (with FFV1 support) is not available, mirroring the
//! environment-dependent skips in mkvdovi's integration tests.

use std::io::Write;
use std::process::{Command, Stdio};

const ST2084_Y_MAX: f64 = 10000.0;
const ST2084_M1: f64 = 2610.0 / 16384.0;
const ST2084_M2: f64 = (2523.0 / 4096.0) * 128.0;
const ST2084_C1: f64 = 3424.0 / 4096.0;
const ST2084_C2: f64 = (2413.0 / 4096.0) * 32.0;
const ST2084_C3: f64 = (2392.0 / 4096.0) * 32.0;

fn nits_to_pq(nits: f64) -> f64 {
    let y = (nits / ST2084_Y_MAX).max(0.0);
    ((ST2084_C1 + ST2084_C2 * y.powf(ST2084_M1)) / (1.0 + ST2084_C3 * y.powf(ST2084_M1)))
        .powf(ST2084_M2)
}

fn pq_to_nits(pq: f64) -> f64 {
    let signal = pq.clamp(0.0, 1.0).powf(1.0 / ST2084_M2);
    let normalized = ((signal - ST2084_C1) / (ST2084_C2 - ST2084_C3 * signal))
        .max(0.0)
        .powf(1.0 / ST2084_M1);
    normalized * ST2084_Y_MAX
}

fn have_ffmpeg() -> bool {
    Command::new("ffmpeg").arg("-version").output().is_ok()
}

const W: usize = 320;
const H: usize = 180;
const FRAMES: usize = 48;

/// Encode arbitrary limited-range planes as lossless PQ-tagged yuv420p10le.
fn encode_yuv_plane_clip(
    dir: &std::path::Path,
    label: &str,
    y_plane: &[u16],
    cb_plane: &[u16],
    cr_plane: &[u16],
) -> std::path::PathBuf {
    encode_tagged_yuv_plane_clip(dir, label, y_plane, cb_plane, cr_plane, "smpte2084")
}

/// Encode arbitrary limited-range planes as lossless yuv420p10le with the given transfer tag.
fn encode_tagged_yuv_plane_clip(
    dir: &std::path::Path,
    label: &str,
    y_plane: &[u16],
    cb_plane: &[u16],
    cr_plane: &[u16],
    color_trc: &str,
) -> std::path::PathBuf {
    let y_planes = vec![y_plane; FRAMES];
    encode_tagged_yuv_sequence(dir, label, &y_planes, cb_plane, cr_plane, color_trc)
}

/// Encode one luma plane per frame (chroma planes shared) as lossless yuv420p10le.
fn encode_tagged_yuv_sequence(
    dir: &std::path::Path,
    label: &str,
    y_planes: &[&[u16]],
    cb_plane: &[u16],
    cr_plane: &[u16],
    color_trc: &str,
) -> std::path::PathBuf {
    assert_eq!(cb_plane.len(), W * H / 4);
    assert_eq!(cr_plane.len(), W * H / 4);
    let out = dir.join(format!("{label}.mkv"));
    let mut child = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "yuv420p10le",
            "-video_size",
            &format!("{W}x{H}"),
            "-framerate",
            "24",
            "-color_primaries",
            "bt2020",
            "-color_trc",
            color_trc,
            "-colorspace",
            "bt2020nc",
            "-color_range",
            "tv",
            "-i",
            "-",
            "-c:v",
            "ffv1",
            "-color_primaries",
            "bt2020",
            "-color_trc",
            color_trc,
            "-colorspace",
            "bt2020nc",
            "-color_range",
            "tv",
        ])
        .arg(&out)
        .stdin(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn ffmpeg");

    {
        let stdin = child.stdin.as_mut().expect("ffmpeg stdin");
        let mut frame = Vec::with_capacity(W * H * 3);
        for y_plane in y_planes {
            assert_eq!(y_plane.len(), W * H);
            frame.clear();
            for code in y_plane.iter().chain(cb_plane).chain(cr_plane) {
                frame.extend_from_slice(&code.to_le_bytes());
            }
            stdin.write_all(&frame).expect("write frame");
        }
    }
    let status = child.wait().expect("wait ffmpeg");
    assert!(status.success(), "ffmpeg encode failed");
    out
}

/// Encode arbitrary limited-range luma samples with constant chroma as lossless yuv420p10le.
fn encode_y_plane_clip(
    dir: &std::path::Path,
    label: &str,
    y_plane: &[u16],
    cb_code: u16,
    cr_code: u16,
) -> std::path::PathBuf {
    encode_yuv_plane_clip(
        dir,
        label,
        y_plane,
        &vec![cb_code; W * H / 4],
        &vec![cr_code; W * H / 4],
    )
}

/// Encode a solid-color yuv420p10le clip (limited range, PQ-tagged) losslessly.
fn encode_clip(
    dir: &std::path::Path,
    y_code: u16,
    cb_code: u16,
    cr_code: u16,
) -> std::path::PathBuf {
    encode_y_plane_clip(
        dir,
        &format!("pq_{y_code}_{cb_code}_{cr_code}"),
        &vec![y_code; W * H],
        cb_code,
        cr_code,
    )
}

fn sidecar_path(bin: &std::path::Path) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{}.l1.json", bin.display()))
}

fn sidecar_frame_codes(bin: &std::path::Path, field: &str) -> Vec<u16> {
    let sidecar: serde_json::Value =
        serde_json::from_slice(&std::fs::read(sidecar_path(bin)).expect("read L1 sidecar"))
            .expect("parse L1 sidecar");
    sidecar["frames"][field]
        .as_array()
        .expect("sidecar frame array")
        .iter()
        .map(|value| value.as_u64().expect("12-bit PQ code") as u16)
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct PeakDump {
    selected_code: f64,
    raw_code: f64,
    robust_code: f64,
    sigma_code: f64,
}

fn analyze_with_peak_dump(dir: &std::path::Path, label: &str, clip: &std::path::Path) -> PeakDump {
    let bin = dir.join(format!("{label}.bin"));
    let dump = dir.join(format!("{label}.csv"));
    let output = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"))
        .arg(clip)
        .arg("-o")
        .arg(&bin)
        .args([
            "--peak-source",
            "max",
            "--peak-estimator",
            "robust",
            "--disable-optimizer",
            "--no-crop",
            "--dump-frame-stats",
        ])
        .arg(&dump)
        .output()
        .expect("run analyzer");
    assert!(
        output.status.success(),
        "analyzer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let csv = std::fs::read_to_string(dump).expect("read frame-stats dump");
    let values: Vec<f64> = csv
        .lines()
        .nth(1)
        .expect("first frame stats")
        .split(',')
        .map(|value| value.parse::<f64>().expect("numeric frame stat"))
        .collect();
    assert_eq!(values.len(), 15);
    PeakDump {
        selected_code: values[1] * 4095.0,
        raw_code: values[2] * 4095.0,
        robust_code: values[4] * 4095.0,
        sigma_code: values[5] * 4095.0,
    }
}

struct XorShift64Star(u64);

impl XorShift64Star {
    fn new(seed: u64) -> Self {
        assert_ne!(seed, 0);
        Self(seed)
    }

    fn uniform_open01(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        let value = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((value >> 11) as f64 + 0.5) / ((1_u64 << 53) as f64)
    }

    fn normal(&mut self) -> f64 {
        let radius = (-2.0 * self.uniform_open01().ln()).sqrt();
        let angle = 2.0 * std::f64::consts::PI * self.uniform_open01();
        radius * angle.cos()
    }
}

fn clamp_limited_10bit(code: f64) -> u16 {
    code.round().clamp(64.0, 940.0) as u16
}

fn clean_1000_nit_code() -> u16 {
    clamp_limited_10bit(nits_to_pq(1000.0) * 876.0 + 64.0)
}

fn expected_peak_code(clean_y_code: u16) -> f64 {
    (f64::from(clean_y_code) - 64.0) * 4095.0 / 876.0
}

#[test]
fn grainy_peak_recovers_clean_value() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let clean_y = clean_1000_nit_code();
    assert!(
        clean_y <= 940 - 5 * 8,
        "fixture must not clip its grain tail"
    );
    let expected = expected_peak_code(clean_y);

    for sigma_10 in [1.0_f64, 2.0, 4.0, 8.0] {
        let mut rng = XorShift64Star::new(0xC0DE_1000 ^ sigma_10.to_bits());
        let y_plane: Vec<u16> = (0..W * H)
            .map(|_| clamp_limited_10bit(f64::from(clean_y) + sigma_10 * rng.normal()))
            .collect();
        let clip = encode_y_plane_clip(
            dir.path(),
            &format!("grain_luma_sigma_{sigma_10}"),
            &y_plane,
            512,
            512,
        );
        let stats =
            analyze_with_peak_dump(dir.path(), &format!("grain_luma_sigma_{sigma_10}"), &clip);
        let sigma_12 = sigma_10 * 4095.0 / 876.0;
        let tolerance = 2.0 + 0.5 * sigma_12;
        assert!(
            (stats.robust_code - expected).abs() <= tolerance,
            "sigma10={sigma_10}: robust={} expected={expected} tolerance={tolerance}, measured sigma={}",
            stats.robust_code,
            stats.sigma_code
        );
        assert!(
            stats.raw_code - expected > 2.0 * sigma_12,
            "sigma10={sigma_10}: raw={} must overshoot expected={expected} by >2 sigma12={}",
            stats.raw_code,
            sigma_12
        );
        assert_eq!(stats.selected_code, stats.robust_code);
    }
}

#[test]
fn clean_peak_exact_with_robust_default() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let clean_y = clean_1000_nit_code();
    let clip = encode_clip(dir.path(), clean_y, 512, 512);
    let stats = analyze_with_peak_dump(dir.path(), "clean_robust", &clip);
    let expected = expected_peak_code(clean_y);
    assert!(
        (stats.robust_code - expected).abs() < 0.25,
        "sigma=0 robust={} expected={expected}",
        stats.robust_code
    );
    assert_eq!(stats.raw_code, stats.robust_code);
}

#[test]
fn grain_estimator_handles_chroma_and_multiplicative_linear_noise() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let target_pq = nits_to_pq(1000.0);

    // Keep red as the max-RGB channel throughout a symmetric Cr grain sweep,
    // so the clean peak remains known after YCbCr matrix reconstruction.
    let cr_center = 552_u16;
    let clean_y_signal = target_pq - 1.4746 * (f64::from(cr_center) - 512.0) / 896.0;
    let clean_y = clamp_limited_10bit(clean_y_signal * 876.0 + 64.0);
    let reconstructed_clean =
        expected_peak_code(clean_y) + 1.4746 * (f64::from(cr_center) - 512.0) * 4095.0 / 896.0;
    let mut chroma_rng = XorShift64Star::new(0xC0DE_CAFE_4000);
    let cr_plane: Vec<u16> = (0..W * H / 4)
        .map(|_| clamp_limited_10bit(f64::from(cr_center) + 4.0 * chroma_rng.normal()))
        .collect();
    let chroma_clip = encode_yuv_plane_clip(
        dir.path(),
        "grain_chroma",
        &vec![clean_y; W * H],
        &vec![512; W * H / 4],
        &cr_plane,
    );
    let chroma = analyze_with_peak_dump(dir.path(), "grain_chroma", &chroma_clip);
    let chroma_tolerance = 2.0 + 0.5 * chroma.sigma_code;
    assert!(
        (chroma.robust_code - reconstructed_clean).abs() <= chroma_tolerance,
        "chroma robust={} expected={reconstructed_clean} tolerance={chroma_tolerance}",
        chroma.robust_code
    );
    assert!(chroma.raw_code > chroma.robust_code + 2.0 * chroma.sigma_code);

    // Generate Gaussian grain in log luminance. Around 1000 nits this is
    // multiplicative in linear light while remaining locally near-Gaussian in PQ.
    let clean_y = clean_1000_nit_code();
    let clean_pq = (f64::from(clean_y) - 64.0) / 876.0;
    let pq_sigma_10 = 4.0 / 876.0;
    let log_sigma = (pq_to_nits(clean_pq + pq_sigma_10) / pq_to_nits(clean_pq)).ln();
    let mut linear_rng = XorShift64Star::new(0xC0DE_1A1E_4000);
    let y_plane: Vec<u16> = (0..W * H)
        .map(|_| {
            let nits = pq_to_nits(clean_pq) * (log_sigma * linear_rng.normal()).exp();
            clamp_limited_10bit(nits_to_pq(nits) * 876.0 + 64.0)
        })
        .collect();
    let linear_clip = encode_y_plane_clip(
        dir.path(),
        "grain_linear_multiplicative",
        &y_plane,
        512,
        512,
    );
    let linear = analyze_with_peak_dump(dir.path(), "grain_linear", &linear_clip);
    let expected = expected_peak_code(clean_y);
    let linear_tolerance = 2.0 + 0.5 * linear.sigma_code;
    assert!(
        (linear.robust_code - expected).abs() <= linear_tolerance,
        "multiplicative robust={} expected={expected} tolerance={linear_tolerance}",
        linear.robust_code
    );
    assert!(linear.raw_code > linear.robust_code + 2.0 * linear.sigma_code);
}

/// Flat highlights on a grainy picture, in one shot: on the first and the last frame, as a
/// one-frame flash, as a three-frame specular and as a small static specular. The robust
/// estimator must keep each at its constructed value while it still corrects the grain on
/// the frames without a highlight. The one-frame flash is brighter than the other highlights,
/// so the shot peak shows that this single frame sets it.
///
/// The grain is drawn from a fixed seed. The estimator is steep where the fitted width is
/// close to sigma: in a simulation of this plateau with other seeds about 1 frame in 11
/// misses the tolerance below (by up to 2 sigma). A change of frame size, frame count or
/// generator can therefore fail this test without a change of the estimator.
#[test]
fn robust_keeps_flat_highlights_on_grain_and_corrects_the_rest() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }

    const CLIP_FRAMES: usize = 24;
    let dir = tempfile::tempdir().expect("tempdir");
    let sigma_10 = 4.0_f64;
    let plateau_y = clamp_limited_10bit(nits_to_pq(200.0) * 876.0 + 64.0);
    let highlight_y = clean_1000_nit_code();
    let flash_y = highlight_y + 40;
    const FLASH_FRAME: usize = 5;
    let plateau_code = expected_peak_code(plateau_y);
    let highlight_code = expected_peak_code(highlight_y);
    let flash_code = expected_peak_code(flash_y);
    let sigma_12 = sigma_10 * 4095.0 / 876.0;
    assert!(highlight_code - plateau_code > 20.0 * sigma_12);

    // (frames, block side): highlight on the first frame, a one-frame flash, a three-frame
    // 8x8 specular, a static 2x2 specular, and a highlight on the last frame.
    let highlights: [(std::ops::RangeInclusive<usize>, usize); 5] = [
        (0..=0, 2),
        (FLASH_FRAME..=FLASH_FRAME, 2),
        (9..=11, 8),
        (15..=19, 2),
        (CLIP_FRAMES - 1..=CLIP_FRAMES - 1, 2),
    ];
    let block_side = |frame: usize| {
        highlights
            .iter()
            .find(|(frames, _)| frames.contains(&frame))
            .map(|h| h.1)
    };

    let mut rng = XorShift64Star::new(0xC0DE_F1A5_4000);
    let planes: Vec<Vec<u16>> = (0..CLIP_FRAMES)
        .map(|frame| {
            let mut plane: Vec<u16> = (0..W * H)
                .map(|_| clamp_limited_10bit(f64::from(plateau_y) + sigma_10 * rng.normal()))
                .collect();
            if let Some(side) = block_side(frame) {
                let value = if frame == FLASH_FRAME {
                    flash_y
                } else {
                    highlight_y
                };
                for y in 100..100 + side {
                    for x in 200..200 + side {
                        plane[y * W + x] = value;
                    }
                }
            }
            plane
        })
        .collect();
    let plane_refs: Vec<&[u16]> = planes.iter().map(Vec::as_slice).collect();
    let neutral = vec![512_u16; W * H / 4];
    let clip = encode_tagged_yuv_sequence(
        dir.path(),
        "grain_highlights",
        &plane_refs,
        &neutral,
        &neutral,
        "smpte2084",
    );

    let analyze = |estimator: &str| {
        let bin = dir.path().join(format!("grain_highlights_{estimator}.bin"));
        let output = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"))
            .arg(&clip)
            .arg("-o")
            .arg(&bin)
            .args(["--peak-source", "max", "--peak-estimator", estimator])
            .args(["--disable-optimizer", "--no-crop"])
            .output()
            .expect("run analyzer");
        assert!(
            output.status.success(),
            "analyzer failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let data = std::fs::read(&bin).expect("read measurements");
        let measurements =
            madvr_parse::MadVRMeasurements::parse_measurements(&data).expect("parse measurements");
        let peaks: Vec<f64> = measurements
            .frames
            .iter()
            .map(|frame| frame.peak_pq_2020 * 4095.0)
            .collect();
        let bin_shot_peak_nits = measurements
            .scenes
            .iter()
            .map(|scene| scene.peak_nits)
            .max()
            .expect("at least one scene in the measurements");
        let sidecar: serde_json::Value =
            serde_json::from_slice(&std::fs::read(sidecar_path(&bin)).expect("read L1 sidecar"))
                .expect("parse L1 sidecar");
        let shot_peak = sidecar["scenes"]
            .as_array()
            .expect("sidecar scenes")
            .iter()
            .map(|scene| scene["max_pq_12bit"].as_u64().expect("scene max"))
            .max()
            .expect("at least one scene");
        (peaks, shot_peak, bin_shot_peak_nits)
    };

    let (raw, _, _) = analyze("max");
    let (robust, shot_peak, bin_shot_peak_nits) = analyze("robust");
    assert_eq!(robust.len(), CLIP_FRAMES);
    // Same tolerance as the whole-frame grain fixtures.
    let grain_tolerance = 2.0 + 0.5 * sigma_12;
    for (frame, (&robust, &raw)) in robust.iter().zip(&raw).enumerate() {
        if block_side(frame).is_some() {
            let expected = if frame == FLASH_FRAME {
                flash_code
            } else {
                highlight_code
            };
            assert!(
                (robust - expected).abs() < 0.25,
                "frame {frame}: highlight {expected} read as {robust}"
            );
        } else {
            assert!(
                raw - plateau_code > 2.0 * sigma_12,
                "frame {frame}: raw {raw} must overshoot the plateau {plateau_code}"
            );
            assert!(
                (robust - plateau_code).abs() <= grain_tolerance,
                "frame {frame}: robust {robust}, plateau {plateau_code}, raw {raw}"
            );
        }
    }
    assert!(flash_code - highlight_code > 100.0);
    assert_eq!(shot_peak, flash_code.round() as u64);
    // The scene record of the measurement file takes the same maximum of frame peaks.
    let flash_nits = pq_to_nits(flash_code / 4095.0);
    assert!(
        (f64::from(bin_shot_peak_nits) - flash_nits).abs() <= 2.0,
        "scene peak {bin_shot_peak_nits} nits, flash {flash_nits} nits"
    );
}

#[test]
fn peak_matches_constructed_value() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");

    for target_nits in [100.0_f64, 1000.0, 4000.0] {
        // Constructed ground truth: limited-range 10-bit code for the target PQ level.
        let pq = nits_to_pq(target_nits);
        let y_code = (pq * 876.0 + 64.0).round() as u16;
        let expected_pq = f64::from(y_code - 64) / 876.0;

        let clip = encode_clip(dir.path(), y_code, 512, 512);
        let bin = dir.path().join(format!("m_{target_nits}.bin"));

        let status = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"))
            .arg(&clip)
            .arg("-o")
            .arg(&bin)
            .args(["--peak-source", "max", "--disable-optimizer", "--no-crop"])
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .status()
            .expect("run analyzer");
        assert!(
            status.success(),
            "analyzer failed on {target_nits} nits clip"
        );

        let data = std::fs::read(&bin).expect("read measurements");
        let m =
            madvr_parse::MadVRMeasurements::parse_measurements(&data).expect("parse measurements");
        assert_eq!(m.frames.len(), FRAMES);
        let avg_codes = sidecar_frame_codes(&bin, "avg_luma_pq_12bit");
        let expected_avg_code = (expected_pq * 4095.0).round() as u16;

        // Quarter of one 12-bit PQ code: admits the measurement format's internal
        // quantization while still failing on any real pixel-level deviation.
        let tolerance = 0.25 / 4095.0;
        for (i, f) in m.frames.iter().enumerate() {
            let peak_err = (f.peak_pq_2020 - expected_pq).abs();
            assert!(
                peak_err < tolerance,
                "{target_nits} nits clip, frame {i}: peak_pq {} != constructed {} (|err| {peak_err})",
                f.peak_pq_2020,
                expected_pq
            );
            assert_eq!(
                avg_codes[i], expected_avg_code,
                "{target_nits} nits clip, frame {i}: sidecar mean must match constructed PQ"
            );
        }
    }
}

#[test]
fn saturated_peak_matches_constructed_max_rgb_and_luma() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");

    // Construct a saturated non-linear BT.2020 RGB signal, then invert the
    // BT.2020 NCL matrix into limited-range 10-bit YCbCr codes.
    let (red, green, blue) = (0.62_f64, 0.18_f64, 0.08_f64);
    let y = 0.2627 * red + 0.6780 * green + 0.0593 * blue;
    let cb = (blue - y) / 1.8814;
    let cr = (red - y) / 1.4746;
    let y_code = (y * 876.0 + 64.0).round() as u16;
    let cb_code = (cb * 896.0 + 512.0).round() as u16;
    let cr_code = (cr * 896.0 + 512.0).round() as u16;

    // Ground truth is reconstructed from the quantized codes actually encoded,
    // so the assertion measures analyzer error rather than fixture rounding.
    let quantized_y = (f64::from(y_code) - 64.0) / 876.0;
    let quantized_cb = (f64::from(cb_code) - 512.0) / 896.0;
    let quantized_cr = (f64::from(cr_code) - 512.0) / 896.0;
    let quantized_red = quantized_y + 1.4746 * quantized_cr;
    let quantized_blue = quantized_y + 1.8814 * quantized_cb;
    let quantized_green = (quantized_y - 0.2627 * quantized_red - 0.0593 * quantized_blue) / 0.6780;
    let expected_max_rgb = quantized_red
        .max(quantized_green)
        .max(quantized_blue)
        .clamp(0.0, 1.0);
    let expected_luma = quantized_y.clamp(0.0, 1.0);
    assert!(expected_max_rgb > expected_luma);

    let clip = encode_clip(dir.path(), y_code, cb_code, cr_code);
    let decoded = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(&clip)
        .args([
            "-frames:v",
            "1",
            "-pix_fmt",
            "yuv420p10le",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .expect("decode synthetic clip");
    let read_code = |offset: usize| {
        u16::from_le_bytes([decoded.stdout[offset], decoded.stdout[offset + 1]]) & 0x03ff
    };
    assert_eq!(
        (read_code(0), read_code(W * H * 2), read_code(W * H * 5 / 2)),
        (y_code, cb_code, cr_code),
        "FFV1 must preserve the constructed YCbCr codes"
    );
    let tolerance = 0.25 / 4095.0;

    for (label, domain, expected) in [
        ("default", None, expected_max_rgb),
        ("max-rgb", Some("max-rgb"), expected_max_rgb),
        ("luma", Some("luma"), expected_luma),
    ] {
        let bin = dir.path().join(format!("saturated_{label}.bin"));
        let mut command = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"));
        command
            .arg(&clip)
            .arg("-o")
            .arg(&bin)
            .args(["--disable-optimizer", "--no-crop"]);
        if let Some(domain) = domain {
            command.args(["--peak-source", "max", "--peak-domain", domain]);
        }
        let status = command
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .status()
            .expect("run analyzer");
        assert!(
            status.success(),
            "analyzer failed for {label} configuration"
        );

        let data = std::fs::read(&bin).expect("read measurements");
        let measurements =
            madvr_parse::MadVRMeasurements::parse_measurements(&data).expect("parse measurements");
        assert_eq!(measurements.frames.len(), FRAMES);
        for (i, frame) in measurements.frames.iter().enumerate() {
            let err = (frame.peak_pq_2020 - expected).abs();
            assert!(
                err < tolerance,
                "{label} frame {i}: peak_pq {} != constructed {} (|err| {err})",
                frame.peak_pq_2020,
                expected
            );
        }
        let expected_code = (expected * 4095.0).round() as u16;
        assert_eq!(
            sidecar_frame_codes(&bin, "max_pq_12bit"),
            vec![expected_code; FRAMES],
            "{label}: sidecar frame peaks"
        );
    }
}

/// Runs the analyzer with `flags` and returns its sidecar.
fn analyze_to_sidecar(
    clip: &std::path::Path,
    bin: &std::path::Path,
    flags: &[&str],
) -> serde_json::Value {
    let status = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"))
        .arg(clip)
        .arg("-o")
        .arg(bin)
        .arg("--no-crop")
        .args(flags)
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .status()
        .expect("run analyzer");
    assert!(status.success(), "analyzer failed with {flags:?}");
    serde_json::from_slice(&std::fs::read(sidecar_path(bin)).expect("read L1 sidecar"))
        .expect("parse L1 sidecar")
}

/// 12-bit PQ code of a limited-range 10-bit luma code on neutral chroma.
fn pq_12bit_of(y_code: u16) -> u16 {
    (f64::from(y_code - 64) / 876.0 * 4095.0).round() as u16
}

#[test]
fn sidecar_records_the_applied_peak_source_with_its_frame_peaks() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    // Flat Y 769 is PQ 0.8048, in histogram bin 179 of 256 (64 bins below PQ(100 nits), 192
    // above): the direct peak is code 3296, and histogram99 reads the centre of bin 179 (ROADMAP
    // E8.1; before it, 179 / 255 of 4095 = 2875).
    let clip = encode_clip(dir.path(), 769, 512, 512);
    let direct = pq_12bit_of(769);
    assert_eq!(direct, 3296);
    let sdr_peak_pq = nits_to_pq(100.0);
    let bin_179_centre = sdr_peak_pq + (179.0 - 64.0 + 0.5) * (1.0 - sdr_peak_pq) / 192.0;
    let histogram = (bin_179_centre * 4095.0).round() as u16;
    assert_eq!(histogram, 3292);
    for (flags, applied, expected) in [
        (&["--disable-optimizer"][..], "max", direct),
        (
            &["--disable-optimizer", "--peak-source", "histogram99"][..],
            "histogram99",
            histogram,
        ),
        // Without the histogram pass nothing applies --peak-source.
        (
            &[
                "--disable-optimizer",
                "--peak-source",
                "histogram99",
                "--hist-bin-ema-beta",
                "0",
            ][..],
            "max",
            direct,
        ),
        (
            &["--disable-optimizer", "--peak-source", "bogus"][..],
            "max",
            direct,
        ),
    ] {
        let bin = dir.path().join("recorded.bin");
        let sidecar = analyze_to_sidecar(&clip, &bin, flags);
        assert_eq!(sidecar["peak_source"], applied, "{flags:?}");
        assert_eq!(
            sidecar_frame_codes(&bin, "max_pq_12bit"),
            vec![expected; FRAMES],
            "{flags:?}"
        );
    }
}

#[test]
fn sidecar_frame_peaks_follow_each_frame() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    const BACKGROUND: u16 = 300;
    const BLOCK: usize = 16;
    let block_code = |frame: usize| 400 + 8 * frame as u16;
    let planes: Vec<Vec<u16>> = (0..FRAMES)
        .map(|frame| {
            let mut plane = vec![BACKGROUND; W * H];
            for row in plane.chunks_exact_mut(W).take(BLOCK) {
                row[..BLOCK].fill(block_code(frame));
            }
            plane
        })
        .collect();
    let plane_refs: Vec<&[u16]> = planes.iter().map(Vec::as_slice).collect();
    let clip = encode_tagged_yuv_sequence(
        dir.path(),
        "frame_peaks",
        &plane_refs,
        &vec![512; W * H / 4],
        &vec![512; W * H / 4],
        "smpte2084",
    );
    let expected: Vec<u16> = (0..FRAMES).map(|f| pq_12bit_of(block_code(f))).collect();

    // The optimizer does not touch the frame peaks.
    for flags in [&["--disable-optimizer"][..], &[][..]] {
        let bin = dir.path().join("direct.bin");
        analyze_to_sidecar(&clip, &bin, flags);
        assert_eq!(sidecar_frame_codes(&bin, "max_pq_12bit"), expected);
    }

    // The series is the selected peak: the median pixel, while MaxCLL stays the brightest one.
    let bin = dir.path().join("percentile.bin");
    let sidecar = analyze_to_sidecar(
        &clip,
        &bin,
        &[
            "--disable-optimizer",
            "--peak-estimator",
            "percentile",
            "--peak-percentile",
            "50",
        ],
    );
    assert_eq!(sidecar["peak_estimator"], "percentile");
    let background = pq_12bit_of(BACKGROUND);
    for code in sidecar_frame_codes(&bin, "max_pq_12bit") {
        assert!(code.abs_diff(background) <= 1, "{code} != {background}");
    }
    let brightest = pq_to_nits(f64::from(expected[FRAMES - 1]) / 4095.0);
    let max_cll = sidecar["light_level"]["max_cll_nits"]
        .as_f64()
        .expect("max_cll_nits");
    assert!(
        (max_cll - brightest).abs() <= 1.0,
        "{max_cll} != {brightest}"
    );
}

/// Light level in nits of a flat limited-range 10-bit Y'CbCr colour: the BT.2020 NCL inverse of
/// the codes, each component clamped and through the ST 2084 EOTF, then BT.2020 luminance.
fn flat_luminance_nits(y_code: u16, cb_code: u16, cr_code: u16) -> f64 {
    let y = (f64::from(y_code) - 64.0) / 876.0;
    let cb = (f64::from(cb_code) - 512.0) / 896.0;
    let cr = (f64::from(cr_code) - 512.0) / 896.0;
    let red = y + 1.4746 * cr;
    let blue = y + 1.8814 * cb;
    let green = (y - 0.2627 * red - 0.0593 * blue) / 0.6780;
    0.2627 * pq_to_nits(red) + 0.6780 * pq_to_nits(green) + 0.0593 * pq_to_nits(blue)
}

/// The sidecar's light level `nits` against `expected`: the EOTF table (0.02 %) and the
/// sidecar's 0.001-nit rounding.
fn assert_light(label: &str, nits: f64, expected: f64) {
    assert!(
        (nits - expected).abs() <= 2e-4 * expected + 0.001,
        "{label}: {nits} nits, constructed {expected}"
    );
}

/// The sidecar light level series (v9): one value per frame, PQ only.
fn sidecar_light(sidecar: &serde_json::Value) -> Vec<f64> {
    sidecar["frames"]["luminance_nits"]
        .as_array()
        .expect("frames.luminance_nits")
        .iter()
        .map(|value| value.as_f64().expect("nits"))
        .collect()
}

#[test]
fn sidecar_luminance_matches_constructed_frames() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");

    // Two flat neutral levels, a dark one and a brighter one after a cut at frame 24. Neutral
    // R' = G' = B' = Y', so the light level is the EOTF of Y'.
    let (dark, bright) = (300_u16, 650_u16);
    let planes = [vec![dark; W * H], vec![bright; W * H]];
    let plane_refs: Vec<&[u16]> = (0..FRAMES).map(|f| planes[f / 24].as_slice()).collect();
    let clip = encode_tagged_yuv_sequence(
        dir.path(),
        "light_levels",
        &plane_refs,
        &vec![512; W * H / 4],
        &vec![512; W * H / 4],
        "smpte2084",
    );
    let level = |code: u16| pq_to_nits((f64::from(code) - 64.0) / 876.0);
    let expected: Vec<f64> = (0..FRAMES).map(|f| level([dark, bright][f / 24])).collect();
    let sidecar = analyze_to_sidecar(&clip, &dir.path().join("levels.bin"), &[]);
    assert_eq!(sidecar["version"], 9);
    let light = sidecar_light(&sidecar);
    assert_eq!(light.len(), FRAMES);
    for (frame, (&nits, &want)) in light.iter().zip(&expected).enumerate() {
        assert_light(&format!("frame {frame}"), nits, want);
    }
    // Each scene's value is the mean of its frames, wherever the scene detector cut.
    let scenes = sidecar["scenes"].as_array().expect("scenes");
    assert!(scenes.len() >= 2, "the level change is a cut: {scenes:?}");
    for scene in scenes {
        let (start, end) = (
            scene["start"].as_u64().unwrap() as usize,
            scene["end"].as_u64().unwrap() as usize,
        );
        let want = expected[start..=end].iter().sum::<f64>() / (end - start + 1) as f64;
        let nits = scene["mean_luminance_nits"].as_f64().expect("scene light");
        assert_light(&format!("scene {start}-{end}"), nits, want);
    }

    // A saturated colour (the construction of saturated_peak_matches_constructed_max_rgb_and_luma):
    // its light level is the luminance of all three components, well below the max-RGB frame
    // average that MaxFALL reports.
    let (y_code, cb_code, cr_code) = (530_u16, 400_u16, 684_u16);
    let clip = encode_clip(dir.path(), y_code, cb_code, cr_code);
    let sidecar = analyze_to_sidecar(&clip, &dir.path().join("saturated.bin"), &[]);
    let want = flat_luminance_nits(y_code, cb_code, cr_code);
    for (frame, nits) in sidecar_light(&sidecar).into_iter().enumerate() {
        assert_light(&format!("saturated frame {frame}"), nits, want);
    }
    let scene = sidecar["scenes"][0]["mean_luminance_nits"]
        .as_f64()
        .expect("scene light");
    assert_light("saturated scene", scene, want);
    let max_fall = sidecar["light_level"]["max_fall_nits"]
        .as_f64()
        .expect("max_fall_nits");
    assert!(max_fall > 1.5 * want, "MaxFALL {max_fall} vs light {want}");
}

#[test]
fn crop_probe_ignores_black_and_full_frame_lead_in() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let clip = dir.path().join("crop_lead_in.mkv");
    let encode = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=160x90:r=24:d=0.5",
            "-f",
            "lavfi",
            "-i",
            "color=c=gray:s=160x90:r=24:d=0.5",
            "-f",
            "lavfi",
            "-i",
            "color=c=white:s=160x66:r=24:d=7",
            "-filter_complex",
            "[0:v]format=yuv420p10le[b];[1:v]format=yuv420p10le[l];[2:v]pad=160:90:0:12:black,format=yuv420p10le[m];[b][l][m]concat=n=3:v=1:a=0[out]",
            "-map",
            "[out]",
            "-c:v",
            "ffv1",
            "-level",
            "3",
            "-g",
            "1",
        ])
        .arg(&clip)
        .status()
        .expect("encode crop fixture");
    assert!(encode.success(), "ffmpeg crop fixture encode failed");

    let run = |label: &str, extra_args: &[&str]| {
        let output_path = dir.path().join(format!("{label}.bin"));
        let output = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"))
            .arg(&clip)
            .arg("-o")
            .arg(output_path)
            .args(["--disable-optimizer", "--hist-bin-ema-beta", "0"])
            .args(extra_args)
            .output()
            .expect("run analyzer on crop fixture");
        assert!(
            output.status.success(),
            "analyzer {label} run failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("analyzer output is UTF-8")
    };

    let probed = run("probed", &[]);
    assert!(probed.contains("Committed active video area: 160x66 at offset (0, 12)"));

    let fallback = run("fallback", &["--crop-probes", "0"]);
    assert!(fallback.contains("Fallback active video area: 160x90 at offset (0, 0)"));

    let no_crop = run("no_crop", &["--no-crop"]);
    assert!(no_crop.contains("Crop disabled: using full frame 160x90"));
    assert!(!no_crop.contains("Probing active video area"));
}

#[test]
fn raised_black_minimum_preserves_floor_and_rejects_sparse_dark_noise() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let floor_pq = nits_to_pq(0.05);
    let floor_code = (floor_pq * 876.0 + 64.0).round() as u16;
    let quantized_floor_pq = f64::from(floor_code - 64) / 876.0;
    let fine_floor_pq = (quantized_floor_pq * 4095.0).round() / 4095.0;
    let expected_floor_12bit = (fine_floor_pq * 4095.0).round() as u16;

    let clean = encode_clip(dir.path(), floor_code, 512, 512);
    let clean_bin = dir.path().join("raised_black.bin");
    let clean_status = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"))
        .arg(&clean)
        .arg("-o")
        .arg(&clean_bin)
        .args(["--disable-optimizer", "--no-crop"])
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .status()
        .expect("run raised-black analyzer");
    assert!(clean_status.success());
    assert!(
        sidecar_frame_codes(&clean_bin, "min_pq_12bit")
            .iter()
            .all(|code| *code == expected_floor_12bit),
        "uniform raised black must remain visible"
    );

    let mut noisy_y = vec![floor_code; W * H];
    noisy_y[W / 2] = 64;
    let noisy = encode_y_plane_clip(dir.path(), "raised_black_dark_speckle", &noisy_y, 512, 512);

    let robust_bin = dir.path().join("raised_black_robust.bin");
    let robust_status = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"))
        .arg(&noisy)
        .arg("-o")
        .arg(&robust_bin)
        .args(["--disable-optimizer", "--no-crop"])
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .status()
        .expect("run robust-min analyzer");
    assert!(robust_status.success());
    assert!(
        sidecar_frame_codes(&robust_bin, "min_pq_12bit")
            .iter()
            .all(|code| *code == expected_floor_12bit),
        "default P0.1 minimum must reject a single dark speckle"
    );

    let absolute_bin = dir.path().join("raised_black_absolute.bin");
    let absolute_status = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"))
        .arg(&noisy)
        .arg("-o")
        .arg(&absolute_bin)
        .args(["--disable-optimizer", "--no-crop", "--min-percentile", "0"])
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .status()
        .expect("run absolute-min analyzer");
    assert!(absolute_status.success());
    assert!(
        sidecar_frame_codes(&absolute_bin, "min_pq_12bit")
            .iter()
            .all(|code| *code == 0),
        "absolute minimum must expose the dark speckle"
    );
}

/// DV Profile 8.4 luma curve at a 10-bit code, re-derived independently of the analyzer
/// from the `dolby_vision` crate's Profile 8.4 constants (coefficients int + frac/2^23).
fn dovi84_reference_pq(code: u16) -> f64 {
    const INT: [[f64; 3]; 8] = [
        [-1.0, 1.0, -3.0],
        [-1.0, 1.0, -2.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, 0.0],
        [0.0, -2.0, 1.0],
        [6.0, -14.0, 8.0],
        [13.0, -30.0, 16.0],
        [28.0, -62.0, 34.0],
    ];
    const FRAC: [[f64; 3]; 8] = [
        [7978928.0, 8332855.0, 4889184.0],
        [8269552.0, 5186604.0, 3909327.0],
        [1317527.0, 5338528.0, 7440486.0],
        [2119979.0, 2065496.0, 2288524.0],
        [7982780.0, 5409990.0, 1585336.0],
        [3460436.0, 3197328.0, 615464.0],
        [3921968.0, 6820672.0, 5546752.0],
        [1947392.0, 1244640.0, 6094272.0],
    ];
    const PIVOTS: [f64; 9] = [63.0, 132.0, 362.0, 618.0, 874.0, 911.0, 927.0, 935.0, 942.0];
    let s = f64::from(code) / 1023.0;
    let k = (0..8).rev().find(|&k| s >= PIVOTS[k] / 1023.0).unwrap_or(0);
    let c: Vec<f64> = (0..3)
        .map(|j| INT[k][j] + FRAC[k][j] / 8_388_608.0)
        .collect();
    let y = (c[0] + c[1] * s + c[2] * s * s).clamp(PIVOTS[0] / 1023.0, PIVOTS[8] / 1023.0);
    ((y - 0.0625) * 9574.0 / 8192.0).clamp(62.0 / 4095.0, 3079.0 / 4095.0)
}

#[test]
fn hlg_flat_frame_measures_through_dovi84_curve() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let y_code = 721_u16;
    let clip = encode_tagged_yuv_plane_clip(
        dir.path(),
        "hlg_721",
        &vec![y_code; W * H],
        &vec![512; W * H / 4],
        &vec![512; W * H / 4],
        "arib-std-b67",
    );
    let bin = dir.path().join("hlg_721.bin");
    let output = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"))
        .arg(&clip)
        .arg("-o")
        .arg(&bin)
        .args(["--peak-source", "max", "--disable-optimizer", "--no-crop"])
        // The preset curve, re-derived independently below; bt2100 has its own test.
        .args(["--hlg-composer", "preset"])
        .output()
        .expect("run analyzer");
    assert!(
        output.status.success(),
        "analyzer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Dolby Vision Profile 8.4"),
        "HLG detection message missing"
    );

    let sidecar: serde_json::Value =
        serde_json::from_slice(&std::fs::read(sidecar_path(&bin)).expect("read L1 sidecar"))
            .expect("parse L1 sidecar");
    assert_eq!(sidecar["version"], 9);
    assert_eq!(sidecar["analysis"]["luminance_mapping"], "dovi84-v3");
    assert_eq!(sidecar["peak_domain"], "max-rgb");
    // Sidecar v9 light levels are PQ only: an HLG sidecar has neither key.
    assert!(sidecar["frames"].get("luminance_nits").is_none());
    assert!(sidecar["scenes"][0].get("mean_luminance_nits").is_none());

    // Luma: 721 → ~208.5 nits through the 8.4 curve (BT.2100 OOTF would give ~203).
    let expected_luma = dovi84_reference_pq(y_code) * 4095.0;
    // Max-RGB of the full 8.4 decode: the preset's chroma MMR tints neutral grey slightly blue,
    // so B' exceeds luma. Reference: libplacebo's Dolby Vision render of this exact sample.
    let expected_max_rgb = 2439.1;
    let scenes = sidecar["scenes"].as_array().expect("scenes array");
    assert!(!scenes.is_empty());
    for scene in scenes {
        let max_code = scene["max_pq_12bit"].as_f64().expect("scene max");
        assert!(
            (max_code - expected_max_rgb).abs() <= 1.0,
            "scene max_pq_12bit {max_code} != DV 8.4 max-RGB reference {expected_max_rgb}"
        );
        let avg_rgb = scene["avg_max_rgb_pq_12bit"]
            .as_f64()
            .expect("scene avg max-RGB");
        assert!(
            (avg_rgb - expected_max_rgb).abs() <= 1.0,
            "scene avg_max_rgb_pq_12bit {avg_rgb} != DV 8.4 max-RGB reference {expected_max_rgb}"
        );
        let avg_code = scene["avg_luma_pq_12bit"].as_f64().expect("scene avg");
        assert!(
            (avg_code - expected_luma).abs() <= 1.0,
            "scene avg_luma_pq_12bit {avg_code} != DV 8.4 reference {expected_luma}"
        );
    }

    // A flat frame: MaxCLL and MaxFALL are both the patch's max-RGB light level.
    let expected_nits = pq_to_nits(expected_max_rgb / 4095.0);
    for field in ["max_cll_nits", "max_fall_nits"] {
        let nits = sidecar["light_level"][field].as_f64().expect(field);
        assert!(
            (nits - expected_nits).abs() <= 1.0,
            "light_level.{field} {nits} != {expected_nits:.1} nits"
        );
    }
}

#[test]
fn hlg_flat_frame_measures_through_the_bt2100_composer() {
    if !have_ffmpeg() {
        eprintln!("Skipping: ffmpeg not found in PATH");
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let y_code = 721_u16;
    let clip = encode_tagged_yuv_plane_clip(
        dir.path(),
        "hlg_721_bt2100",
        &vec![y_code; W * H],
        &vec![512; W * H / 4],
        &vec![512; W * H / 4],
        "arib-std-b67",
    );
    let bin = dir.path().join("hlg_721_bt2100.bin");
    let output = Command::new(env!("CARGO_BIN_EXE_hdr_analyzer_mvp"))
        .arg(&clip)
        .arg("-o")
        .arg(&bin)
        .args(["--peak-source", "max", "--disable-optimizer", "--no-crop"])
        .args(["--hlg-composer", "bt2100"])
        .output()
        .expect("run analyzer");
    assert!(
        output.status.success(),
        "analyzer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let sidecar: serde_json::Value =
        serde_json::from_slice(&std::fs::read(sidecar_path(&bin)).expect("read L1 sidecar"))
            .expect("parse L1 sidecar");
    assert_eq!(sidecar["version"], 9);
    assert_eq!(
        sidecar["analysis"]["luminance_mapping"],
        "dovi84-bt2100-v1-spec420"
    );

    // The fitted composer decodes 75% neutral grey to 2378.6 on all three channels
    // (BT.2100 reference 2378.24, about 203 nits), so luma and max-RGB agree.
    let expected = 2378.6;
    let scenes = sidecar["scenes"].as_array().expect("scenes array");
    assert!(!scenes.is_empty());
    for scene in scenes {
        for field in ["max_pq_12bit", "avg_max_rgb_pq_12bit", "avg_luma_pq_12bit"] {
            let code = scene[field].as_f64().expect(field);
            assert!(
                (code - expected).abs() <= 1.0,
                "scene {field} {code} != BT.2100 composer value {expected}"
            );
        }
    }
}
