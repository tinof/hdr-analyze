//! Films as a studio graded them, for the light measurement (`--light`): Profile 8.1 with CM v2.9
//! RPUs whose L1 and L4 follow a shot list. Included by path from `tests/manifest_light.rs` and
//! `tests/light_live.rs`.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

use crate::playback::*;

/// `<dir>/clip.mkv` from `raw` with the RPUs of `shots`: the length of each and its mean as a
/// 12-bit PQ code.
pub fn grade(dir: &Path, raw: &Path, shots: &[(u32, u16)]) -> PathBuf {
    let mut length = 0;
    let shots: Vec<Value> = shots
        .iter()
        .map(|&(duration, avg)| {
            let start = length;
            length += duration;
            json!({
                "start": start,
                "duration": duration,
                "metadata_blocks": [
                    {"Level1": {"min_pq": 0, "max_pq": (avg + 400).min(4095), "avg_pq": avg}},
                    {"Level4": {"anchor_pq": avg, "anchor_power": 100}},
                ],
            })
        })
        .collect();
    let config = dir.join("generate.json");
    let settings = json!({"cm_version": "V29", "length": length, "profile": "8.1", "shots": shots});
    std::fs::write(&config, settings.to_string()).unwrap();
    let (rpu, injected) = (dir.join("RPU.bin"), dir.join("injected.hevc"));
    run(Command::new("dovi_tool")
        .args(["generate", "-j"])
        .arg(&config)
        .arg("-o")
        .arg(&rpu));
    run(Command::new("dovi_tool")
        .args(["inject-rpu", "-i"])
        .arg(raw)
        .arg("--rpu-in")
        .arg(&rpu)
        .arg("-o")
        .arg(&injected));
    mux(dir, SOURCE, &injected, &[])
}
