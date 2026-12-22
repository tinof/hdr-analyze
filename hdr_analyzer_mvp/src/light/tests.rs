use clap::Parser;

use super::*;

fn parse(extra: &[&str]) -> Cli {
    let arguments = ["hdr_analyzer_mvp", "in.mkv", "--light"];
    Cli::try_parse_from(arguments.iter().chain(extra)).unwrap()
}

#[test]
fn options_the_light_measurement_cannot_follow_are_refused() {
    for (extra, named) in [
        (&["--hwaccel", "cuda"][..], "--hwaccel"),
        (&["--require-gpu"], "--require-gpu"),
        (&["--downscale", "2"], "--downscale"),
        (&["--sample-rate", "2"], "--sample-rate"),
        (&["--no-crop"], "--no-crop"),
        (&["--crop-probes", "0"], "--crop-probes 0"),
        (&["--pre-denoise", "median3"], "--pre-denoise"),
        (&["--peak-domain", "luma"], "--peak-domain luma"),
        (&["--peak-source", "max"], "--peak-source"),
        (&["--peak-estimator", "robust"], "--peak-estimator"),
        (&["--transfer", "hlg"], "--transfer hlg"),
        (&["--au-table-only"], "--au-table-only"),
        (&["--dump-frame-stats", "s.csv"], "--dump-frame-stats"),
        (&["--dump-pq-hist", "h.bin"], "--dump-pq-hist"),
        (&["--read-url", "http://127.0.0.1:1/f.mkv"], "--read-url"),
        (&["--au-table", "--live-log", "l.jsonl"], "--live-log"),
    ] {
        let error = check_options(&parse(extra)).unwrap_err().to_string();
        assert!(
            error.ends_with(&format!("combined with {named}")),
            "{error}"
        );
    }
}

#[test]
fn options_with_their_neutral_value_and_the_measurements_own_are_accepted() {
    for extra in [
        &[][..],
        &["--downscale", "1", "--sample-rate", "1"],
        &["--pre-denoise", "off", "--peak-estimator", "max"],
        &["--peak-domain", "max-rgb", "--transfer", "pq"],
        &["--au-table", "--analysis-threads", "2"],
        &["--crop-probes", "5", "--min-percentile", "0"],
    ] {
        check_options(&parse(extra)).unwrap_or_else(|error| panic!("{extra:?}: {error}"));
    }
}

#[test]
fn only_pq_is_measured() {
    assert!(check_transfer(TransferFunction::Pq).is_ok());
    assert!(check_transfer(TransferFunction::Unknown).is_ok());
    let hlg = check_transfer(TransferFunction::Hlg)
        .unwrap_err()
        .to_string();
    assert!(hlg.contains("HLG") && hlg.contains("still works"), "{hlg}");
    let sdr = check_transfer(TransferFunction::Unsupported("bt709")).unwrap_err();
    assert!(sdr.to_string().contains("not an HDR transfer"), "{sdr}");
}

/// A full measurement is no way out for a stream that loses pictures in every decoder.
#[test]
fn a_refusal_names_the_full_measurement_only_where_it_works() {
    let works = refusal(anyhow::anyhow!("picture 3 has no L4 metadata")).to_string();
    assert_eq!(
        works,
        "--light cannot measure this file: picture 3 has no L4 metadata. A full measurement (without --light) still works"
    );
    let lost = anyhow::Error::new(LosesPictures("the video is cut".into()));
    assert_eq!(
        refusal(lost).to_string(),
        "--light cannot measure this file: the video is cut"
    );
}
