//! What a playback manifest rests on in MediaInfo's answer (ROADMAP P15.8). The manifest of a film
//! that is still arriving starts from the quick answer, so once the film is complete both answers
//! must say the same here.

use serde_json::Value;

use super::format::{
    append_mediainfo_video_hints, classify_hdr_hints, hlg_colour_contract, pq_range_contract,
};
use super::probe::first_video_track;
use super::static_metadata::{detect_source_primaries_from_mediainfo, mediainfo_static_metadata};
use super::HdrFormat;

/// A name and what the answer says about it, in the words of a message.
type Fact = (&'static str, String);

/// The facts, in a fixed order: the decisions the pipeline takes from the answer, not its text.
fn facts(json: &Value) -> Vec<Fact> {
    let mut hints = String::new();
    append_mediainfo_video_hints(json, &mut hints);
    let mut facts = vec![
        ("HDR format", hdr_format(&hints).to_owned()),
        ("Dolby Vision", dolby_vision(&hints).to_owned()),
        // On its own: the HDR format can rest on another field and stay the same.
        ("transfer", transfer(json)),
    ];

    let stated = mediainfo_static_metadata(json);
    for (name, key) in [
        ("mastering peak", "max_dml"),
        ("mastering minimum", "min_dml"),
        ("MaxCLL", "max_cll"),
        ("MaxFALL", "max_fall"),
    ] {
        let value = stated.get(key).map(|nits| format!("{nits} nits"));
        facts.push((name, value.unwrap_or_else(none)));
    }
    let primaries = first_video_track(json)
        .and_then(|track| track.get("MasteringDisplay_ColorPrimaries")?.as_str())
        .map_or_else(none, str::to_owned);
    facts.push(("mastering primaries", primaries));
    let index = detect_source_primaries_from_mediainfo(json);
    facts.push((
        "L9 primaries",
        index.map_or_else(none, |index| index.to_string()),
    ));

    // Each contract reads more fields than one format needs; which applies does not matter here.
    let accepted = || "accepted".to_owned();
    let hlg = hlg_colour_contract(Some(json), None).map_or_else(|refusal| refusal, |_| accepted());
    let pq = pq_range_contract(Some(json), None).map_or_else(|refusal| refusal, |()| accepted());
    facts.extend([("colour for HLG", hlg), ("range for PQ", pq)]);
    facts
}

/// `transfer_characteristics` and its `_Original`, in that order. Where MediaInfo found them
/// (`_Source`) does not matter.
fn transfer(json: &Value) -> String {
    let track = first_video_track(json);
    let fields = [
        "transfer_characteristics",
        "transfer_characteristics_Original",
    ];
    let stated = fields.map(|field| track.and_then(|track| track.get(field)?.as_str()));
    match stated {
        [None, None] => none(),
        [stated, None] => stated.unwrap_or_default().to_owned(),
        [stated, Some(original)] => {
            format!("{} (originally {original})", stated.unwrap_or("none"))
        }
    }
}

fn none() -> String {
    "none".to_owned()
}

fn hdr_format(hints: &str) -> &'static str {
    match classify_hdr_hints(hints, false) {
        Some(HdrFormat::Hdr10Plus) => "HDR10+",
        Some(HdrFormat::Hlg) => "HLG",
        Some(_) => "HDR10",
        None => "none",
    }
}

/// What `format::hdr_format_from_probes` looks for in the same text.
fn dolby_vision(hints: &str) -> &'static str {
    let hints = hints.to_lowercase();
    if !(hints.contains("dvhe") || hints.contains("dolby vision")) {
        "none"
    } else if hints.contains("dvhe.08") || hints.contains("profile 8") {
        "Profile 8"
    } else if hints.contains("dvhe.07") || hints.contains("profile 7") {
        "Profile 7"
    } else {
        "another profile"
    }
}

/// What the full answer says differently from the quick one, as `MaxCLL: none at first, 1000 nits
/// in full`; empty when a manifest made from either is the same.
pub fn contradictions(quick: &Value, full: &Value) -> Vec<String> {
    facts(quick)
        .into_iter()
        .zip(facts(full))
        .filter(|((_, quick), (_, full))| quick != full)
        .map(|((name, quick), (_, full))| format!("{name}: {quick} at first, {full} in full"))
        .collect()
}
