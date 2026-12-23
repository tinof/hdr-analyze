//! The look advisor's reference look and limits (`scripts/look-advisor/bounds.json`, ROADMAP
//! WS4.4, WS4.15) against the look file rules: the advisor is shown `auto` and may only write a
//! file that `file::parse` takes. The limits are the owner's safety net of 2026-12-10, written out
//! here.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{json, Value};

use super::*;

/// Every number of a version 1 look file, by its path.
const CONTROLS: [&str; 10] = [
    "dark_weight.full_at_nits",
    "dark_weight.none_at_nits",
    "target_100.gamma.bright",
    "target_100.gamma.dark",
    "target_100.saturation.bright",
    "target_100.saturation.dark",
    "target_600.gamma.bright",
    "target_600.gamma.dark",
    "target_600.saturation.bright",
    "target_600.saturation.dark",
];

fn bounds_file() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/look-advisor/bounds.json");
    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
}

fn at<'a>(value: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(value, |node, key| &node[key])
}

fn set(value: &mut Value, path: &str, number: f64) {
    let node = path.split('.').fold(value, |node, key| &mut node[key]);
    *node = json!(number);
}

/// The leaves of `value` (objects only), by path.
fn leaves(value: &Value, prefix: &str, found: &mut Vec<String>) {
    match value.as_object() {
        Some(object) => {
            for (key, child) in object {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                leaves(child, &path, found);
            }
        }
        None => found.push(prefix.to_owned()),
    }
}

/// The `[min, max]` of a control.
fn limits(bounds: &Value, control: &str) -> (f64, f64) {
    let limit = at(&bounds["bounds"], control);
    (
        limit["min"].as_f64().unwrap(),
        limit["max"].as_f64().unwrap(),
    )
}

/// The limits the owner set for a control (2026-12-10), the same on both targets.
fn allowed(control: &str) -> (f64, f64) {
    match control {
        "dark_weight.full_at_nits" => (1.0, 20.0),
        "dark_weight.none_at_nits" => (10.0, 100.0),
        gamma if gamma.contains(".gamma.") => (-0.15, 0.40),
        _ => (-0.15, 0.25),
    }
}

#[test]
fn the_advisor_anchor_is_the_built_in_look() {
    let bounds = bounds_file();
    let auto = serde_json::to_vec(&bounds["auto"]).unwrap();
    assert_eq!(file::parse(&auto).unwrap(), LookParams::AUTO);
}

#[test]
fn the_advisor_bounds_are_the_owner_s_safety_net() {
    let bounds = bounds_file();
    let mut found = Vec::new();
    leaves(&bounds["bounds"], "", &mut found);
    let expected: BTreeSet<String> = CONTROLS
        .iter()
        .flat_map(|control| [format!("{control}.min"), format!("{control}.max")])
        .collect();
    assert_eq!(found.len(), expected.len(), "{found:?}");
    assert_eq!(found.into_iter().collect::<BTreeSet<_>>(), expected);

    for control in CONTROLS {
        let auto = at(&bounds["auto"], control).as_f64().unwrap();
        let (min, max) = limits(&bounds, control);
        assert!(min <= auto && auto <= max, "{control}: {min} {auto} {max}");
        assert_eq!((min, max), allowed(control), "{control}");
    }
}

/// Every corner of the bounds box (each control at its min or its max) is a look file mkvdovi
/// reads, except where `full_at_nits` is at its maximum (20) and `none_at_nits` at its minimum
/// (10), which `file::parse` refuses and the advisor refuses too.
#[test]
fn every_corner_of_the_advisor_bounds_is_a_look_file_mkvdovi_reads() {
    let bounds = bounds_file();
    let (mut accepted, mut refused) = (0, 0);
    for corner in 0..1u32 << CONTROLS.len() {
        let mut look = bounds["auto"].clone();
        for (bit, control) in CONTROLS.iter().enumerate() {
            let (min, max) = limits(&bounds, control);
            set(
                &mut look,
                control,
                if corner >> bit & 1 == 1 { max } else { min },
            );
        }
        let full_at = at(&look, "dark_weight.full_at_nits").as_f64().unwrap();
        let none_at = at(&look, "dark_weight.none_at_nits").as_f64().unwrap();
        let parsed = file::parse(&serde_json::to_vec(&look).unwrap());
        if full_at < none_at {
            assert!(parsed.is_ok(), "{look}: {parsed:?}");
            accepted += 1;
        } else {
            let error = parsed.unwrap_err();
            assert!(
                error.starts_with("needs 0 <= dark_weight.full_at_nits <"),
                "{error}"
            );
            refused += 1;
        }
    }
    // full_at 20 with none_at 10 is a quarter of the corners.
    assert_eq!((accepted, refused), (768, 256));

    // A gamma far outside the bounds gives no code: the check above can fail.
    let mut look = bounds["auto"].clone();
    set(&mut look, "target_100.gamma.dark", 3.0);
    let error = file::parse(&serde_json::to_vec(&look).unwrap()).unwrap_err();
    assert!(
        error.contains("target_100.gamma.dark = 3 gives no code"),
        "{error}"
    );
}

/// The number the advisor script assigns to `name` at the start of a line (`NAME = 9`).
fn script_constant(name: &str) -> f64 {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/look-advisor/look-advisor.py");
    let script = std::fs::read_to_string(&path).unwrap();
    let prefix = format!("{name} = ");
    let lines: Vec<&str> = script
        .lines()
        .filter_map(|line| line.strip_prefix(&prefix))
        .collect();
    assert_eq!(lines.len(), 1, "{name} must be assigned once: {lines:?}");
    lines[0].trim().parse().unwrap()
}

#[test]
fn the_advisor_script_mirrors_the_sidecar_version_and_the_dark_weight() {
    // The script reads the L1 sidecar and groups shots by the dark weight mkvdovi applies, from
    // its own copies of these values; a change on this side must reach the script.
    assert_eq!(
        script_constant("SIDECAR_VERSION"),
        f64::from(crate::metadata::L1_SIDECAR_MAX_VERSION)
    );
    use crate::metadata::{L1_SIDECAR_LIGHT_VERSION, LIGHT_SAMPLING};
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/look-advisor/look-advisor.py");
    let light = format!("LIGHT_SIDECAR = ({L1_SIDECAR_LIGHT_VERSION}, \"{LIGHT_SAMPLING}\")");
    let script = std::fs::read_to_string(&path).unwrap();
    assert_eq!(script.lines().filter(|line| *line == light).count(), 1);
    assert_eq!(script_constant("LOOK_VERSION"), f64::from(file::VERSION));
    assert_eq!(script_constant("APL_FLOOR_NITS"), APL_FLOOR_NITS);
    assert_eq!(
        script_constant("WEIGHT_NEIGHBOURS"),
        WEIGHT_NEIGHBOURS as f64
    );
}
