//! Sources and the conversion run shared by the integration tests of the output checks of every
//! mux (`mux_timing.rs`, `rpu_count.rs`). Declared after `support/playback.rs`, whose helpers
//! it uses.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::json;

use super::playback::*;

/// A PQ source of 48 frames with B-frames, muxed by mkvmerge with `timing` (options for the
/// video file) and a FLAC audio track that starts at 0.
pub fn pq_source(dir: &Path, timing: &[&str]) -> PathBuf {
    let raw = encode(
        dir,
        "pq",
        STEP,
        48,
        &format!("keyint=24:min-keyint=24:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    with_audio(dir, &raw, timing)
}

/// `<dir>/clip.mkv`: `video` (Annex B) muxed with `timing`, plus four seconds of FLAC.
pub fn with_audio(dir: &Path, video: &Path, timing: &[&str]) -> PathBuf {
    let audio = dir.join("audio.flac");
    run(Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi"])
        .args(["-i", "sine=frequency=440:duration=4", "-c:a", "flac", "-y"])
        .arg(&audio));
    let source = dir.join(SOURCE);
    run(Command::new("mkvmerge")
        .arg("-q")
        .arg("-o")
        .arg(&source)
        .args(timing)
        .arg(video)
        .arg(&audio));
    source
}

/// Converts a copy of `source` in `<dir>/run` with `flags` and `path` (PATH) when given;
/// returns the run's output, the copy and the converted file's path.
pub fn convert_copy(
    dir: &Path,
    source: &Path,
    flags: &[&str],
    path: Option<&str>,
) -> (Output, PathBuf, PathBuf) {
    let work = dir.join("run");
    std::fs::create_dir_all(&work).unwrap();
    let copy = work.join(SOURCE);
    std::fs::copy(source, &copy).unwrap();
    let mut command = mkvdovi_cmd();
    command
        .current_dir(&work)
        .arg(SOURCE)
        .args(["--hwaccel", "none"])
        .args(flags);
    if let Some(path) = path {
        command.env("PATH", path);
    }
    (command.output().unwrap(), copy, work.join(OUTPUT))
}

/// A Profile 7 MEL clip of 48 frames from 2000 ms: a generated 8.1 RPU turned MEL by
/// `dovi_tool editor` mode 1, injected, muxed by mkvmerge (as `metadata/tests.rs`
/// `profile7_clip`).
pub fn profile7_mel_source(dir: &Path) -> PathBuf {
    profile7_mel_source_cm(dir, "V40")
}

/// [`profile7_mel_source`] with RPUs of CM version `cm_version` (`"V29"` or `"V40"`). The injected
/// stream stays as `<dir>/injected.hevc`; [`with_audio`] with `--sync 0:2000` muxes another
/// stream the same way.
pub fn profile7_mel_source_cm(dir: &Path, cm_version: &str) -> PathBuf {
    let raw = encode(
        dir,
        "p7",
        STEP,
        48,
        &format!("keyint=24:min-keyint=24:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    let config = dir.join("generate.json");
    std::fs::write(
        &config,
        json!({"cm_version": cm_version, "length": 48, "profile": "8.1"}).to_string(),
    )
    .unwrap();
    let (rpu, p7, edit) = (
        dir.join("RPU.bin"),
        dir.join("P7_RPU.bin"),
        dir.join("edit.json"),
    );
    run(Command::new("dovi_tool")
        .arg("generate")
        .arg("-j")
        .arg(&config)
        .arg("-o")
        .arg(&rpu));
    std::fs::write(&edit, json!({"mode": 1}).to_string()).unwrap();
    run(Command::new("dovi_tool")
        .arg("editor")
        .arg("-i")
        .arg(&rpu)
        .arg("-j")
        .arg(&edit)
        .arg("-o")
        .arg(&p7));
    let injected = dir.join("injected.hevc");
    run(Command::new("dovi_tool")
        .arg("inject-rpu")
        .arg("-i")
        .arg(&raw)
        .arg("--rpu-in")
        .arg(&p7)
        .arg("-o")
        .arg(&injected));
    with_audio(dir, &injected, &["--sync", "0:2000"])
}

/// A Profile 8.1 clip on `p8_record.rs` `p8_clip`'s recipe (x265, a generated 8.1 RPU of CM
/// version `cm_version` injected by dovi_tool, mkvmerge, which writes the configuration record),
/// with 48 frames, B-frames and two shots: `<dir>/clip.mkv`. The injected stream stays as
/// `<dir>/injected.hevc`.
pub fn profile8_source(dir: &Path, cm_version: &str) -> PathBuf {
    let raw = encode(
        dir,
        "p8",
        STEP,
        48,
        &format!("keyint=24:min-keyint=24:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    let config = dir.join("generate.json");
    std::fs::write(
        &config,
        json!({
            "cm_version": cm_version,
            "length": 48,
            "profile": "8.1",
            "shots": [{
                "start": 0,
                "duration": 48,
                "metadata_blocks": [{"Level1": {"min_pq": 0, "max_pq": 2800, "avg_pq": 1500}}],
            }],
        })
        .to_string(),
    )
    .unwrap();
    let rpu = dir.join("RPU.bin");
    run(Command::new("dovi_tool")
        .arg("generate")
        .arg("-j")
        .arg(&config)
        .arg("-o")
        .arg(&rpu));
    let injected = dir.join("injected.hevc");
    run(Command::new("dovi_tool")
        .arg("inject-rpu")
        .arg("-i")
        .arg(&raw)
        .arg("--rpu-in")
        .arg(&rpu)
        .arg("-o")
        .arg(&injected));
    mux(dir, SOURCE, &injected, &[])
}

/// `<dir>/injected.hevc` without its RPUs (`dovi_tool remove`), written to
/// `<twin>/base_layer.hevc`: the base layer of a source built by [`profile8_source`] or
/// [`profile7_mel_source_cm`].
pub fn rpu_stripped_base_layer(dir: &Path, twin: &Path) -> PathBuf {
    std::fs::create_dir_all(twin).unwrap();
    let base_layer = twin.join("base_layer.hevc");
    run(Command::new("dovi_tool")
        .arg("remove")
        .arg("-i")
        .arg(dir.join("injected.hevc"))
        .arg("-o")
        .arg(&base_layer));
    base_layer
}

/// A Profile 7 FEL clip as a single-track file carries one: [`profile7_mel_source_cm`]'s base
/// layer and timing, and an enhancement layer (a 128x72 x265 stream) that carries the RPUs,
/// interleaved by `dovi_tool mux` as UNSPEC63 NAL units. The RPU is the MEL one with a non-zero NLQ
/// offset, a residual a MEL cannot carry (as `metadata/tests.rs` `profile7_clip`). The muxed
/// stream stays as `<dir>/injected.hevc`; [`demuxed_base_layer`] gives its base layer.
pub fn profile7_fel_source(dir: &Path, cm_version: &str) -> PathBuf {
    let base_layer = encode(
        dir,
        "p7",
        STEP,
        48,
        &format!("keyint=24:min-keyint=24:bframes=2:b-adapt=0:{PQ_TAGS}:{MASTERING}"),
    );
    let enhancement = encode(
        dir,
        "el",
        "nullsrc=s=128x72:r=24,format=yuv420p10le,geq=lum='512+mod(X*7+N*5\\,256)':cb='512':cr='512'",
        48,
        "keyint=24:min-keyint=24:bframes=2:b-adapt=0",
    );
    let config = dir.join("generate.json");
    std::fs::write(
        &config,
        json!({"cm_version": cm_version, "length": 48, "profile": "8.1"}).to_string(),
    )
    .unwrap();
    let (rpu, mel, edit) = (
        dir.join("RPU.bin"),
        dir.join("P7_MEL_RPU.bin"),
        dir.join("edit.json"),
    );
    run(Command::new("dovi_tool")
        .arg("generate")
        .arg("-j")
        .arg(&config)
        .arg("-o")
        .arg(&rpu));
    std::fs::write(&edit, json!({"mode": 1}).to_string()).unwrap();
    run(Command::new("dovi_tool")
        .arg("editor")
        .arg("-i")
        .arg(&rpu)
        .arg("-j")
        .arg(&edit)
        .arg("-o")
        .arg(&mel));
    // The RPU.bin layout dovi_tool writes: a 4-byte start code, then the NAL without its header.
    let mut fel = Vec::new();
    for mut rpu in dolby_vision::rpu::utils::parse_rpu_file(&mel).unwrap() {
        rpu.modified = true;
        let nlq = rpu.rpu_data_mapping.as_mut().unwrap().nlq.as_mut().unwrap();
        nlq.nlq_offset[0] = 64;
        fel.extend_from_slice(&[0, 0, 0, 1]);
        fel.extend_from_slice(&rpu.write_hevc_unspec62_nalu().unwrap()[2..]);
    }
    let fel_rpu = dir.join("P7_FEL_RPU.bin");
    std::fs::write(&fel_rpu, fel).unwrap();
    let enhancement_rpu = dir.join("el_rpu.hevc");
    run(Command::new("dovi_tool")
        .arg("inject-rpu")
        .arg("-i")
        .arg(&enhancement)
        .arg("--rpu-in")
        .arg(&fel_rpu)
        .arg("-o")
        .arg(&enhancement_rpu));
    let injected = dir.join("injected.hevc");
    run(Command::new("dovi_tool")
        .arg("mux")
        .arg("--bl")
        .arg(&base_layer)
        .arg("--el")
        .arg(&enhancement_rpu)
        .arg("-o")
        .arg(&injected));
    with_audio(dir, &injected, &["--sync", "0:2000"])
}

/// The base layer of `<dir>/injected.hevc` as `dovi_tool demux` splits it from a dual-layer
/// stream ([`profile7_fel_source`]), without RPU or enhancement-layer NAL units, written to
/// `<twin>/base_layer.hevc`.
pub fn demuxed_base_layer(dir: &Path, twin: &Path) -> PathBuf {
    std::fs::create_dir_all(twin).unwrap();
    let base_layer = twin.join("base_layer.hevc");
    run(Command::new("dovi_tool")
        .arg("demux")
        .arg("-i")
        .arg(dir.join("injected.hevc"))
        .arg("--bl-out")
        .arg(&base_layer)
        .arg("--el-out")
        .arg(twin.join("enhancement_layer.hevc")));
    base_layer
}

/// A copy of mkvdovi in `dir` with a stand-in analyzer beside it, which prints `help` for `--help`,
/// writes the arguments of any analysis to `<dir>/calls` and fails. No GPU is needed to see what a
/// GPU run asks for.
#[cfg(unix)]
pub fn mkvdovi_with_stand_in_analyzer(dir: &Path, help: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    std::fs::create_dir(dir).unwrap();
    let mkvdovi = dir.join("mkvdovi");
    #[allow(deprecated)]
    std::fs::copy(assert_cmd::cargo::cargo_bin("mkvdovi"), &mkvdovi).unwrap();
    let analyzer = dir.join("hdr_analyzer_mvp");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n\
         --help) echo '{help}' ;;\n\
         --version) echo 'hdr_analyzer_mvp 0.0.0 (+cuda)' ;;\n\
         *) echo \"$@\" >> '{}'; exit 1 ;;\n\
         esac\n",
        dir.join("calls").display()
    );
    std::fs::write(&analyzer, script).unwrap();
    std::fs::set_permissions(&analyzer, std::fs::Permissions::from_mode(0o755)).unwrap();
    mkvdovi
}
