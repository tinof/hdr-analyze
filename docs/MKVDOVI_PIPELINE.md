# mkvdovi pipeline internals

Reference for changing `mkvdovi`. `CLAUDE.md` keeps the rules in one line each and points here for
the reasons and the code paths. What users see: [FORMAT_COMPATIBILITY.md](FORMAT_COMPATIBILITY.md)
(accepted, refused and converted inputs; the L1 sidecar schema per version) and
[CLI_REFERENCE.md](CLI_REFERENCE.md) (flags).

## Code map

- `mkvdovi/src/main.rs`: file discovery and sorting, early `inspect` dispatch, per-file
  orchestration through `pipeline::convert_file`.
- `rpu_check.rs`: MEL/FEL/P8 classification and RPU diagnostics; it is what detects FEL.
- `rpu_guard.rs`: `parse_source_rpu_file`, the guarded parse of source RPUs (`rpu_check.rs`). It walks each
  RPU's header, data mapping, Profile 7 NLQ data and DM payload before `parse_rpu_file` and returns
  `UnparseableRpu` for a linear-interpolation polynomial piece, a pivot/piece count larger than the
  RPU, a CM v2.9/v4.0 extension-block count above a ninth of the bits left, or a CM v4.0 L8/L9/L10
  block length the crate does not know (L8 10/12/13/19/25, L9 1/17, L10 5/21), where
  `dolby_vision` 3.4 would abort the process under `panic = "abort"` (ROADMAP E15). The format
  sniff refuses such a file as unsupported with a warning instead of detecting it as HDR10.
  `parse_source_rpu_bytes` applies the same guard to an `RPU.bin` already in memory and returns
  each RPU with the exact slice it parsed; it is stricter (bytes before the first start code, an
  empty file and any refused RPU are errors). The `manifest --rpu` import uses it.
- `external.rs`: tool checks and invocation.
- `film.rs`: a film's path and, with `manifest --read-url`, the loopback address its bytes come from
  (ROADMAP P15.8). The probes take `impl Into<Film>`, so a plain path gives the calls it always gave.
  `Address::run` records a failed read. `admission::admit_input` asks for it before any verdict.
- `inject/`: the in-process RPU injection (ROADMAP E20.1, "RPU injection" below). `inject::inject`
  writes an `RPU.bin` into a raw HEVC stream byte for byte as `dovi_tool inject-rpu` 2.3.4 does,
  on the same parser (`hevc_parser`, pinned `=0.6.12` in `mkvdovi/Cargo.toml`) and the same
  100,000-byte chunks. Pass 1 reads the frame order (`frame_index.rs`); pass 2 writes each access
  unit with an AUD first and its RPU last (`interleave.rs`, a port of dovi_tool's
  `rpu_injector.rs`). `source.rs` reads an ffmpeg pipe or a raw file through a fill-reader, so a
  pipe gives the parser the chunks a file read gives. It has no fallback;
  `pipeline::deliver::inject_base_layer` chooses the path.
- `metadata/`: `CmV40Config`, L2/L5/L9/L11 generation; submodules `format`, `probe`, `rpu_config`,
  `sidecar`, `static_metadata`.
- `look/`: the look of a generated 8.1 RPU (ROADMAP WS4.3, [LOOK.md](LOOK.md)), pure:
  `look::plan` turns the settled sidecar's scenes into per-shot L3, L8 and L2 (`ShotTrims`),
  `file.rs` reads a look file (version 1), `record.rs` writes the conversion record.
- `pipeline/`: `convert_file` in `mod.rs`; by phase `temp_dir`, `measure`, `config`, `deliver`;
  plus `analyzer`, `measure_policy` (where a run may measure, ROADMAP E19), `dovi_steps`,
  `hdr10plus`, `hdr10plus_coverage` (the HDR10+ payload count, ROADMAP
  P9.4), `look` (which look a file gets and its plan, "RPU generation" below), `timing` (the source's video timestamps in the mux
  and the check of the output's, ROADMAP E7.3), `rpu_count` (the output's RPU count against its
  video frames, E7.2), and `manifest/` (`mkvdovi manifest`: the AU table
  reader, the manifest build, `import.rs` for `--rpu`, `admission.rs` for the checks before the
  analysis and MediaInfo's second answer after it, `dolby_vision.rs` for the admission of a
  Dolby Vision file (WS4.9), `live/` for `--live-dir`, no temp dir;
  [PLAYBACK_MANIFEST.md](PLAYBACK_MANIFEST.md), [LIVE_MANIFEST.md](LIVE_MANIFEST.md)).
- `verify.rs` (with `verify/look.rs`, the look check), `progress.rs`.

## External tools

- `external::check_dependencies` checks the tools at runtime: `ffmpeg`, `mkvmerge`, `dovi_tool`, and
  either `mediainfo` or `ffprobe`. HDR10+ processing also runs `hdr10plus_tool`; keep it in `PATH`
  for HDR10+ inputs. It runs `hdr_analyzer_mvp` too, unless `--hdr10plus-l1 hdr10plus` is given. `inspect` dispatches before the dependency checks.
- `dovi_tool` 2.3.2 is the floor: `--dovi-inject external` relies on its `inject-rpu` padding
  fix. dovi_tool stays required with the default in-process injection: it generates every RPU and
  extracts and counts them. 2.3.4+ lets mkvdovi pass the MKV directly to remove/convert/demux
  (`--dovi-input auto|raw|mkv`; auto = on when `dovi_tool --version` reports 2.3.4+), with an
  automatic per-step fallback to ffmpeg extraction. A direct output is accepted only when its
  access units (ffprobe `-count_packets` on the raw HEVC, `dovi_steps::count_access_units`) equal
  the source's video packets (`timing::read_video_times`); a mismatch or an unreadable output
  count removes it and falls back with a warning, and a source whose packets cannot be counted
  skips the direct read (ROADMAP E7.1). Direct attempts log to `*_mkv.log` in the temp dir.
- **RPU injection** (`--dovi-inject`, ROADMAP E20.1). By default the base layer is read twice
  from ffmpeg's stdout (the arguments of the external extraction, with the HLG VUI edit, without
  `-stats`; stderr goes to `ffmpeg_inject_pass{1,2}.log`), so the full-size `BL.hevc` is never
  written. A raw `.hevc` base layer (the `--mdfix` paths) and a sealed `BL.hevc` of a resumed run
  are read as files. A temp-dir input is removed after the injection with its `.done` sentinel
  (`deliver::remove_superseded`, both modes), so a later partial rewrite is never taken as sealed.
  - `RPU.bin` is parsed behind `rpu_guard` and every RPU is serialised before pass 1. A file that
    fails either falls back to the external path with a warning.
  - A measured RPU whose length differs from the pictures is refused after pass 1, before anything
    is written ("RPU injection: mismatched lengths. …"). A metadata RPU follows dovi_tool's rule
    (the last RPU repeats, or the extra ones are dropped) with a warning.
  - `BL_RPU.hevc` is sealed only when both passes read the same bytes (length and SHA-256), NAL
    units and pictures, ffmpeg exited 0 both times and every picture got one RPU. Any failure
    removes it and fails the file with a message that names `--dovi-inject external`.
  - A panic in `hevc_parser` aborts the whole run (`panic = "abort"`), where it only ended the
    dovi_tool child before; `--dovi-inject external` is the escape. The parser keeps a record of
    every NAL unit, as dovi_tool does: about 290 MB on a 99,175-frame 4K episode.
  - `--dovi-inject external` keeps the previous path for one release: ffmpeg extracts `BL.hevc`,
    `dovi_tool inject-rpu` writes `BL_RPU.hevc` (`deliver::extract_base_layer`, `inject_rpu`).
  - The equivalence tests (`inject::tests`, `inject::tests::equivalence`) compare both injectors on
    x265 streams and a committed dovi_tool golden; a `hevc_parser` or dovi_tool bump must pass them
    unchanged ([TESTING.md](TESTING.md) §6).
- FFmpeg 9's `dovi_split`/`dovi_rpu` filters do not replace `dovi_tool`: they have no profile
  conversion, injection or generation; `dovi_split=mode=bl` is slower than `remove` on the
  direct-MKV path and changes the bytes; `dovi_rpu=strip` misses RPUs before EOS. Evaluation and
  measurements: [FFMPEG9_DOVI_EVALUATION.md](FFMPEG9_DOVI_EVALUATION.md) (2026-10-13).
- `dovi_tool` 2.3.4 parses Level 253 ext-metadata blocks, but the `dolby_vision` crate 3.4.0 used
  in-process (inspect sampling, MEL/FEL classification) does not yet. Bump the crate again when it
  releases L253 support.
- The `dolby_vision` crate (3.4.0) stores reshaping pivots delta-coded, as read from the bitstream;
  accumulate them before comparing with sample values.
- **Runners** (`external.rs`): `run_command`/`run_command_with_spinner` must leave the child's pipes
  attached and let `wait_with_output` drain them. Taking `child.stdout`/`stderr` out first
  deadlocks once a tool writes more than 64 KB (this hung `--verify` on a 1,263-scene episode until
  0.5.1). Long-running steps use `run_command_with_progress`/`run_command_live`, which drain on
  threads.

## Inputs and the source file

- With no input arguments, mkvdovi recursively processes `.mkv` files from the current directory.
  It skips `mkvdovi_temp_*` and legacy `mkvdolby_temp_*` paths and files already ending in
  `.DV.mkv`. Explicit `--mdfix` allows a DV input and writes a distinct `*.mdfix.DV.mkv` candidate.
- **A successful conversion deletes the source input by default**; `--keep-source` prevents it.
  All DV and repair inputs keep their source by default.
  A non-DV source is also kept when the output's video timing was not checked
  (`finish_success` `timing_checked` in `pipeline/mod.rs`).
- **Video timestamps (`pipeline/timing.rs`, E7.3).** Both mux sites (`deliver::mux_output` and the
  MEL fast path's `mux_hevc_with_original` in `dovi_steps.rs`) go through `timing::deliver`. It
  reads the source's video frame times with ffprobe, Matroska only (mkvmerge may read another
  container's start differently). A constant-rate source is muxed with the stream's timing and a
  late start kept by `--sync`, unless the stream states another rate (E7.4): `mkvmerge -J` on the
  raw HEVC gives its `default_duration` (none means mkvmerge's 25 fps, `MKVMERGE_DEFAULT_FRAME_MS`),
  and when the source's measured mean frame interval (not ffprobe `avg_frame_rate`) would drift
  more than 3 ms (`STREAM_DRIFT_MS`) from it by the last frame, `timing::first_timing` picks the
  timestamps file for the first mux and prints both rates. A variable-rate source gets
  `--timestamps` with a timestamps v2 file (`video.timestamps.txt`) whose on-grid frames sit at exact times on the source's frame-rate grid
  (ffprobe `avg_frame_rate`). mkvmerge takes the default duration from the file's first intervals
  and `--default-duration` does not override it, so whole milliseconds would turn 23.976 fps into
  42 ms (23.81 fps). The output's frame times are then checked against the source's (1 ms
  tolerance, `TOLERANCE_MS`); a mismatch removes the output, and a constant-rate mux is retried
  once with the timestamps file; a mismatch with the timestamps file fails the run, so the source
  is kept. A reused mux of an interrupted run is checked too, and remuxed with the chosen timing
  when it fails. When the source's times cannot be read (no
  ffprobe, not Matroska, unreadable), the mux uses the stream's timing, warns and is not checked.
- **RPU count (`pipeline/rpu_count.rs`, E7.2).** After `timing::deliver`, both mux sites call
  `rpu_count::check`: the output must carry one RPU per video frame. The frame count comes from the
  timing check's packet read, else ffprobe or MediaInfo on the output. The RPUs are extracted with
  `dovi_tool extract-rpu` into `output_rpu.bin` and counted by start code (`rpu_guard::count_rpus`),
  never parsed. Under `--dovi-input mkv` the direct read of the output decides only when it matches;
  otherwise, and under `raw`, the output's video stream is extracted by ffmpeg
  (`output_video.hevc`, removed after the count) and that count decides. dovi_tool's "No RPU was
  found" is a count of 0. The check fails closed: a differing or unreadable count removes the
  output and `mux.done` (`timing::discard_output`) and fails the run, so the source is kept. It also
  withdraws the stream the mux took (`BL_RPU.hevc`, or the MEL path's `P81_discard.hevc`): its
  `.done` sentinel and the file, only inside the temp dir. A resumed run rebuilds that stream,
  muxes and counts again. `--verify` still makes its own count.
- **mkvdovi never encodes video.** Every path copies the video stream bit-exactly. There is no
  compositor, no `composite-pipe`, no `--fel-*`/`--encoder` flag and no Modal/NVENC/libx265/
  VideoToolbox encode; do not add one back.
- **Profile 7 FEL is refused**, with or without `--mdfix`: a per-file hard error before any temp
  work. The source is never deleted, and a multi-file run continues with the next file. The BL+EL
  compositor was removed because it did not match ETSI GS CCM 001 on real discs (measured mean
  chroma error 69 to 534 10-bit codes on seven of eight FEL test cuts). The plan for FEL without a
  re-encode is [FEL_PLAN.md](FEL_PLAN.md). `inspect` still reports FEL.
- **Profile 8 record vs. RPU (P6.3).** When MediaInfo reports a Profile 8 configuration record,
  `metadata::check_hdr_format` samples the RPU (`probe_rpu_kind`) and `route_profile8_record`
  decides. The RPU wins, as for Profile 7: a Profile 7 FEL RPU is refused, MEL takes the MEL path,
  another profile is unsupported. Each mismatch warns "the RPU decides". An unreadable RPU keeps
  Profile 8; one the E15.1 guard refuses warns that the record's Profile 8 is kept.
- **Profile 8 compatibility ID (P6.3).** `reject_unsupported_input` (`pipeline/mod.rs`, before any
  temp work) reads the record of a Profile 8 or MEL input with ffprobe (`verify/dv_record.rs`
  `probe_input`). A Profile 8 record with compatibility ID 0 or 2 is refused by name
  (`dv_record::profile8_compatibility_refusal`): mkvdovi delivers only 8.1 (ID 1) and 8.4 (ID 4),
  so a `--mdfix` rebuild would misdescribe the base layer. An ID 2 on a stream that signals HLG is
  named as a contradiction, not as an SDR base. An unreadable or missing record passes.
- Profile 7 MEL uses a fast metadata-only discard path unless `--mdfix` is requested. MEL/Profile 8
  `--mdfix` rebuilds metadata from a clean base layer.
- **PQ range contract.** PQ inputs tagged full range (range only) are refused for every input whose
  8.1 RPU mkvdovi generates: HDR10, HDR10+, MEL/P8 under `--mdfix`
  (`metadata::check_pq_range_contract`, before any temp work). Its sources include the first
  decoded frame of a video-only ffprobe call, because an MKV can tag a full-range stream as limited.
  Untagged passes. The MEL fast path is not checked.

## Interruption and resume

- Extract, inject and mux show a live byte-progress bar (throughput and ETA) and warn after
  `--stall-timeout` (default 300 s, `0` disables) when the step stops making progress: its output
  file stops growing, or, for the in-process injection, no byte of the base layer is read.
- An interrupted run (for example SSH `SIGHUP`) keeps `mkvdovi_temp_*` and prints a resume hint. A
  re-run **auto-resumes** by reusing completed steps, gated by `<artifact>.done` sentinels plus a
  `resume.json` fingerprint (input name/size/mtime, mkvdovi version, and the artifact-affecting
  settings from `pipeline::resume_settings`) (`resume.rs`).
  - A temp dir with a different fingerprint is discarded. One with no fingerprint (older mkvdovi,
    legacy `mkvdolby_temp_*`) resumes with a warning, except under a non-preset `--hlg-composer`,
    where it is discarded.
  - A non-preset HLG composer adds ` hlg_composer=<luminance_mapping>` to the settings string (only
    then, so default fingerprints are unchanged); likewise ` hdr10plus_l1=hybrid` only for an
    HDR10+ input that `measure::resolve_hdr10plus_mode` sets to the hybrid, by default or by the
    flag. That resolution runs before the fingerprint. A fallback after it (HDR10+ structure, a
    failed analysis, the sidecar, the frame count) keeps the token and relies on the `extra.json`
    comparison below. ` dovi_inject=external` is appended only under `--dovi-inject external`,
    so the escape hatch never reuses a `BL_RPU.hevc` the in-process injector wrote.
    ` peak_estimator=<value>` is appended only for a `--peak-estimator` other than `max`.
    ` look=auto`, ` look=l3` or ` look=file:<12 hex digits of its SHA-256>` is appended when the
    file gets a look (`pipeline::look::settle`, before the fingerprint, also for an HDR10+ input
    whose L1 later takes the metadata path). `--look off`, the default under `--cm-version v29` or
    `--legacy-madvr-l1`, and HLG and Dolby Vision inputs keep the earlier fingerprint, so a
    same-version temp dir without the token is discarded under the default look and resumes under
    `--look off`.
    **Add any new artifact-affecting flag to `resume_settings`.**
  - The HDR10+ payload count (`hdr10plus_coverage.json`) is sealed with `video.hevc` and changes no
    artifact, so it adds no token.
  - The fingerprint does not cover the measurements. `config::withdraw_stale_rpu` (called from
    `prepare_configuration`) compares the regenerated `extra.json` (written beside it as `extra.json.next`, renamed only after the
    comparison, so an interruption cannot hide a change) with the one in the temp dir and,
    when they differ, withdraws the `RPU.bin`/`BL_RPU.hevc` sentinels (`resume::invalidate`) and the
    `mux.done` marker, so a re-analysis is never paired with a stale RPU.
- `--no-resume` forces a clean run. Run long conversions under `tmux`/`nohup`.

## Measurements and the analyzer

- **Finding the analyzer** (`pipeline::analyzer_executable`): next to the mkvdovi executable, then
  `target/release/hdr_analyzer_mvp` relative to the current directory, then `PATH`.
- **Reusing measurements.** For HDR10 without valid measurements, mkvdovi runs `hdr_analyzer_mvp`.
  Every existing candidate is tried in turn (the analyzer's own `<stem>_measurements.bin` first, a
  shared `measurements.bin` last). The first whose `.l1.json` sidecar validates against the input
  is reused: name, size, contiguous scenes, and the MediaInfo frame count within
  `metadata::frame_count_tolerance` (MediaInfo estimates counts from duration for untagged MKVs).
  Otherwise analysis runs again. Scenes outside min <= avg <= max are a warning, not a rejection:
  `--peak-domain luma` and the percentile/robust estimators legitimately produce them.
- **Where a run may measure** (`pipeline/measure_policy.rs`, ROADMAP E19.1 and E19.2), so that one
  host measures a file and another converts it:
  - `--require-gpu` is passed on to the analyzer, also for the `--au-table-only` pass of
    `manifest --rpu`. `gpu_refusal` refuses the run up front unless `--hwaccel` resolved to `cuda`
    and the analyzer's `--help` names the flag. Reused measurements pass, whichever device made
    them.
  - `--require-measurements`: `allow_analysis` stands before every fresh analysis and returns
    `MeasurementsRequired`. `main.rs` exits with status 66 when every failure was one. Under
    `--mdfix`, which otherwise always measures afresh, `reuse_for_mdfix` validates the
    measurements beside the input.
  - A `--require-measurements` refusal removes the temp dir this run created (`after_refusal`),
    which can hold a full-size HEVC copy of an HDR10+ input. A resumed temp dir stays. The
    warnings that name the reason print under `--quiet` too (`progress::set_warn_when_quiet`).
  - With `--require-measurements` or `--measure-only` the sidecar decides about the HDR10+ hybrid
    and the look (`sidecar_decides`). The local analyzer's `--help` does not, so a converting host
    needs no analyzer. Only `--require-gpu` still probes it.
  - `--measure-only` returns after `acquire_measurements`. `finish_measured` checks new files with
    `config::load_fresh_sidecar`, as a conversion that has just analyzed does. It then reads them
    back through `find_reusable_measurements`, so a success is one the conversion can reuse.
    A Profile 7 MEL fast path and an L1 from HDR10+ metadata have nothing to measure.
  - `--measure-only` measures although a converted file exists (`output_ends_run`). With
    `--require-measurements` it only checks, and stops at an existing output as a conversion does.
  - With `--require-gpu` or `--measure-only`, a failed analysis fails the default HDR10+ mode too,
    instead of falling back to the metadata.
  - A reused sidecar from another analyzer version warns (`foreign_analyzer_version`); ` (+cuda)`
    is no difference.
  - None of the three is in the resume fingerprint: a changed measurement changes `extra.json`,
    and `withdraw_stale_rpu` acts on that.
  - Known limit: statistics tags can carry the frame count of a longer original, for example in a
    cut file. Such a file converts in one run, because the check of a fresh sidecar ignores
    MediaInfo's count. Reuse compares that count and refuses the measurements, so `--measure-only`
    fails on the file and `--require-measurements` refuses it.
- `--legacy-madvr-l1` is the only way to reach the old `--madvr-file --use-custom-targets` L1
  (optimizer targets as max, placeholder avg). It is HDR10-only and refused for HLG.
- **`--analysis-quality`** controls sampling (downscale/sample-rate): `auto` (default) = `accurate`
  on every host (P1.1: `balanced` misreads small highlights, high and low); `fast` = half resolution, every 3rd frame;
  `balanced` = half resolution, every frame; `accurate` = full resolution, every frame. CUDA is the
  main pipeline: `accurate` is the only preset where CPU and CUDA give identical output (above
  downscale 1 CUDA strides while the CPU resizes), and on CUDA every preset runs at NVDEC speed, so
  `resolve_auto_settings` warns on an explicit `balanced`/`fast` with GPU analysis. Under
  `accurate`, a candidate whose sidecar records coarser sampling is rejected and re-analyzed
  (`rejects_coarser_sidecar`); other presets reuse it with a warning. After a fresh analysis,
  `warn_if_gpu_analysis_missing` warns when `--hwaccel cuda` with a `+cuda` analyzer produced
  `analysis.gpu: false`.
- **`--peak-estimator`** (ROADMAP WS1.7, `pipeline/estimator.rs`) passes `max` (default, no
  flag), `st2094-10` or `percentile` to every fresh analysis, the `--mdfix` rebuilds included.
  - `estimator::preflight_refusal` runs before the fingerprint and any temp work. It refuses
    `st2094-10` on HLG input, at downscale 2 (`balanced`, `fast`) and when the analyzer's
    `--help` does not name it. A refusal there never discards a resumable temp dir.
  - `--hdr10plus-l1 hybrid` with another estimator than `max` is refused
    (`measure::resolve_hdr10plus_mode`). The default HDR10+ mode falls back to the metadata path
    with a notice, because hybrid L1 takes its peaks from HDR10+.
  - Reuse: `estimator::rejects_other_estimator` re-analyzes a candidate measured with another
    estimator. A sidecar without `peak_estimator` counts as `max`. A `percentile` sidecar counts
    only at `peak_percentile` 99.99, the analyzer default mkvdovi measures with.
  - After a fresh analysis, `estimator::check_fresh` refuses a sidecar that names another
    estimator than asked, with "update hdr_analyzer_mvp". mkvdovi's `L1Sidecar` reads
    `peak_percentile` for this.
  - Why: on an SDR-to-HDR upconverted 4K HDR10 episode the scene max read 2971–3347 PQ codes
    with `max`, 2878–3005 with `st2094-10` and 2763–2792 with `percentile`. The picture's
    99.99th percentile is about 2771 (500 nits). WS1's gate still governs any default change.
- **`--hwaccel`** defaults to `auto`: `pipeline::resolve_auto_settings` (called once from
  `main.rs`) probes `nvidia-smi` (also `/usr/lib/wsl/lib/nvidia-smi` on WSL2) and resolves to `cuda`
  or `none` before any file is processed, so downstream code only sees concrete values. GPU
  analysis availability is probed through `hdr_analyzer_mvp --version` containing `+cuda` (set from
  the analyzer's `cuda` feature in its `cli.rs` `VERSION` const; keep that contract on both sides).
  `--hwaccel` only selects GPU decode and analysis in the analyzer; it never selects an encoder.
  An explicit `mkvdovi --hwaccel cuda` is forwarded to the spawned analyzer (GPU analysis when that
  binary was built with `--features cuda`).
- **HLG analyzer contract.** mkvdovi always passes `--transfer hlg` for inputs MediaInfo classifies
  as HLG and hard-fails on an analyzer without the flag, a cross-binary contract like the `+cuda`
  probe. For HLG it requires the analyzer's `--help` to contain the selected composer's
  `Composer::luminance_mapping()` name, for every composer including preset
  (`mkvdovi/src/pipeline/measure.rs` `run_fresh_analysis`, `external::analyzer_lists_option`), and
  then always passes `--hlg-composer`. An analyzer that does not name it (pre-P8) is refused before
  any analysis. The analyzer's help text is therefore a cross-binary contract too. Unless the
  sidecar decides ("Where a run may measure" above), a hybrid
  needs the analyzer's `--help` to contain the capability
  `l1-sidecar-frame-peak` (`ANALYZER_FRAME_PEAK_CAPABILITY`, printed in `hdr_analyzer_mvp/src/cli.rs`):
  without the flag, an analyzer without it takes the file to the metadata path with a warning;
  under an explicit `--hdr10plus-l1 hybrid`, a fresh analysis
  by an analyzer that writes sidecars older than v6 is refused before it runs, so it cannot replace
  existing measurements. The name is a capability, not a version, and stays for later sidecars.

## L1 sidecar contract

The field-by-field schema per version is in FORMAT_COMPATIBILITY.md ("L1 measurement sidecar").
This section covers the code on each side.

- The analyzer writes per-scene L1 stats to `<measurements>.l1.json`
  (`hdr_analyzer_mvp/src/l1_sidecar.rs`, currently `version: 9`); mkvdovi reads it through
  `metadata::load_l1_sidecar` for source-honest per-scene L1. Version 2's full-resolution `crop`
  becomes mkvdovi's L5 offsets. `hdr_analyzer_mvp --light` writes `version: 10`, which only
  `mkvdovi manifest --light` reads (`metadata/sampling.rs`, `SidecarExpectation::light`; the live
  header calls the same check).
- **Versions accepted:** mkvdovi and `tools/l1_diff` accept 1–9 (`metadata::L1_SIDECAR_MAX_VERSION`).
  mkvdovi reuses a pre-v4 sidecar with an advisory about smoothed averages, and a pre-v5 sidecar
  only on an exact MediaInfo frame count. A missing, invalid or unknown-version sidecar produces a
  visible warning and re-analysis, never a silent fallback. A schema change must bump the version
  on both sides.
- **Averages (v4):** frame and scene averages are unfiltered (`FrameL1Measurement::avg_luma_pq` /
  `avg_max_rgb_pq`); only `MadVRFrame::avg_pq` in the `.bin` still goes through the histogram EMA.
- **Light levels (v4, max-RGB runs):** the optional `light_level` block (MaxCLL/MaxFALL in nits
  over the crop; FALL is a linear-light mean of the 4096-bin PQ histogram) fills the L6 fields the
  source does not state (`metadata::resolve_light_levels`). It needs `sample_rate` 1, and
  `downscale` 1 for MaxCLL; it never changes a source-stated value; HLG MaxCLL is capped at 1000.
- **Frame peak (v6):** `frames.max_pq_12bit` is `MadVRFrame::peak_pq_2020` after `select_peak_pq`, the
  value each scene's `max_pq_12bit` folds, and `peak_source` is the source that pass applied
  (`pipeline::scenes::applied_peak_source_for`). `hybrid::check_measurements` needs v6 and `max`, so
  older measurements are re-analyzed for the hybrid and reused otherwise. The sidecar's
  `peak_source` is the analyzer's flag, not mkvdovi's `--peak-source`, which selects an HDR10+ statistic.
- **Decode route (v7):** the layout is v6's. From v7 the analyzer's CPU analysis at downscale 1
  repacks NVDEC P010 frames (`pipeline::analyze::scale_to_yuv420p10`) instead of converting them
  with swscale, so `--hwaccel cuda` without GPU analysis measures what software decode measures.
  Under `--hwaccel cuda`, `SidecarExpectation::nvdec_route` makes `validate_l1_sidecar` reject an
  older sidecar with `analysis.gpu: false` at downscale 1 (`SidecarError::InexactNvdecRoute`),
  after the HLG mapping check. The two reuse paths (`measure::find_reusable_measurements`, the
  manifest's `checked_pair`) re-analyze. `config::load_fresh_sidecar` refuses such a fresh sidecar
  from an analyzer without the repack (the default HDR10+ hybrid falls back to the metadata) and
  removes the `.bin`, `.l1.json` and `.au.json` that run wrote, so a retry with `--hwaccel none`
  cannot reuse them. `verify.rs` never sets the route. The resume fingerprint does not cover the
  measurements; `withdraw_stale_rpu` withdraws an RPU built before a re-analysis changed
  `extra.json`.
- **Bin edges (v8):** the layout is v7's. From v8 the analyzer's histogram readers take a bin at
  its centre's PQ through `analysis::histogram::LumBins`, the edges the writer uses; before, they
  read bin `b` as PQ `b / 255`. `validate_l1_sidecar` rejects an older sidecar whose `peak_source`
  is `histogram99` or `histogram999` (`SidecarError::StaleHistogramPeaks`), so existing
  measurements are re-analyzed instead of reused (mkvdovi's own analyses pass no `--peak-source`). A pre-v8 sidecar with no `peak_source` (before v6) passes with an advisory
  (`metadata::L1_SIDECAR_BIN_EDGES_VERSION`). `--legacy-madvr-l1` reuses the `.bin` unvalidated,
  so `measure::legacy_targets_notice` only warns when the sidecar beside it is missing, unreadable
  or older than v8: its optimizer targets came from the old reading.
- **Light levels (v9, PQ only):** `frames.luminance_nits` and `scenes[].mean_luminance_nits`
  (`metadata::L1_SIDECAR_LUMINANCE_VERSION`). `metadata/luminance.rs` holds both checks.
  `check_luminance_values` rejects a v9 PQ sidecar with a missing or out-of-range value (0 to
  10000 nits). `SidecarExpectation::luminance` (`with_luminance`) marks a run that needs the light
  level. Such a run re-analyzes an older sidecar (`SidecarError::NoLuminance`) and refuses an HLG
  one (`SidecarError::HlgLuminance`). The look sets it (`Measured::needs_light`, true for `auto`
  and a look file): `measure::find_reusable_measurements` re-analyzes older measurements, and
  `config::load_fresh_sidecar` refuses a fresh sidecar without the light levels from an analyzer
  that named them, under the hybrid too. `hybrid::apply` gives each piece the mean of its frames'
  light levels (`piece_luminance`). The analyzer's `--help` names the capability
  `l1-sidecar-luminance`, which `pipeline::look::settle` probes.
- **Stream frames (v5):** an open-GOP cut at a CRA starts with RASL pictures that no decoder
  outputs, but the injection (`dovi_tool inject-rpu`, and its in-process port) maps RPU `n` to
  presentation picture `n`, and those pictures come first. The analyzer counts them from the packets' NAL types (`leading_pictures.rs`) and fails
  on any other difference between decoded frames and pictures (packets that carry a slice)
  (`pipeline::account_stream_frames`). `metadata::sidecar_shots` shifts the shots by the count
  (`L1Sidecar::stream_frame_count` = RPU length), `verify.rs` compares in stream frames, and
  `tools/l1_diff` shifts our frames by the count against a stream-frame reference and labels
  `--export-reference` rows in stream frames. A length mismatch at injection is a hard failure for
  a measured RPU: the in-process injector refuses it after its first pass, and under
  `--dovi-inject external` dovi_tool's "mismatched lengths" output is refused.
- **HLG names:** HLG inputs require v3 or later and exactly the selected composer's name in
  `analysis.luminance_mapping` (`metadata::check_luminance_mapping`). A sidecar of the other
  composer, an unknown `dovi84-*` name or the luma-only `dovi84-v1` (pre-release builds) is
  re-analyzed with a visible message. A legacy name (`dovi84_composer::LEGACY_LUMINANCE_MAPPINGS`:
  `dovi84-v2`, `dovi84-bt2100-v1`, the per-pixel chroma decodes before P8) is re-analyzed with a
  "pre-spec 4:2:0" message. Each new name of an existing field kept the version number (`dovi84-v2`
  kept 3, `dovi84-bt2100-v1` kept 4, the P8 names `dovi84-v3` and `dovi84-bt2100-v1-spec420` kept
  5). The names come from `Composer::luminance_mapping`.

## HDR10+

- By default the analyzer runs and L1 comes from union pieces (HDR10+ starts ∪ analyzer cuts;
  HDR10+ peak with a reported fallback to the measured peak of the piece's own frames; measured
  average and minimum; `pipeline/hybrid.rs`). Under `--hdr10plus-l1 hdr10plus` L1 comes from the
  source HDR10+ metadata alone.
- `measure::Hdr10PlusMode` keeps three states, because only a hybrid the user named may refuse: an
  HDR10+ file that converted before the default changed must still convert without the flag. It
  falls back with a warning, through `Hdr10PlusMode::after_failure` and
  `config::fall_back_to_hdr10plus`, at every point the hybrid can fail. The frame count is checked
  late on purpose: only the analyzer's demuxed count is reliable. A proof against baselines
  captured before this default (E13) passes `-- --hdr10plus-l1 hdr10plus` for an HDR10+ input.
- **Payload coverage** (`pipeline/hdr10plus_coverage.rs`, ROADMAP P9.4): `hdr10plus_tool extract`
  gives a frame without its own HDR10+ payload the previous frame's, and FFmpeg's decoder carries
  the last payload forward too, so neither shows a gap. mkvdovi scans the `video.hevc` it extracts
  for the HDR10+ path, streaming and std-only: a picture counts when a prefix SEI before its first
  slice holds a T.35 message with the HDR10+ identity (the message `hdr10plus_tool` picks). The
  count is sealed as `hdr10plus_coverage.json` (version 1) and reused on resume; a fresh extraction
  withdraws it. Next to the extracted metadata, partial coverage warns with the counts under the
  default and `hdr10plus` and refuses an explicit hybrid before analysis; it never goes through
  `after_failure`, so the default stays on the hybrid. When `hdr10plus_tool` extracts nothing from
  a stream with payloads (a gap at the start, two payload NAL units in one picture, a payload
  after the first slice), the warning names the counts instead of "no dynamic metadata", and an
  explicit hybrid refuses. Next to the extracted metadata, a scan that fails (an SEI NAL unit over
  the 256 KiB cap, a malformed stream) warns under the default and `hdr10plus` and refuses an
  explicit hybrid before analysis (P9.5). When `hdr10plus_tool` extracted nothing, a scan that
  fails refuses an explicit hybrid too (P9.6), and the default and `hdr10plus` fall back with the
  "no dynamic metadata" warning. A count it cannot trust otherwise (a frame count other than the
  metadata's, no payload) only warns.
- **`--skip-reorder` fallback** (`pipeline/hdr10plus.rs`, ROADMAP P5.1): only after the normal
  `hdr10plus_tool extract` fails, mkvdovi runs it again with `--skip-reorder`, logged to
  `hdr10plus_tool_skip_reorder.log` so `hdr10plus_tool.log` keeps the first failure. A JSON from the
  retry gets the marker `hdr10plus_metadata.skip_reorder`; each extraction run removes the old JSON
  and marker first, so only the retry leaves one. A resumed run that reuses the JSON warns again,
  and `measure::acquire_measurements` refuses an explicit hybrid on the marker before the count or
  analysis; the default and `hdr10plus` proceed with the warning.
- The panel peak is **not** passed as a `--trim-targets` override.
- HDR10+ scene peaks above 3× the mastering-display peak produce advisory warnings only. **Never
  add a silent clamp.**
- Use `mkvdovi` directly for HDR10+ sources. `scripts/mkvdovi_hifi_workflow.sh` is a specialist
  comparison helper for inputs that **already** contain DV metadata.

## HLG → Profile 8.4 (no re-encode)

- The HLG stream is copied bit-exactly and gets an 8.4 RPU (`metadata::dv_profile_for`). L1 comes
  from the analyzer's 8.4-decode measurement through the selected composer. There is no HLG→PQ
  encode path any more. `--mdfix` on an 8.4 input is refused.
- `--hlg-composer bt2100` is the default, switched by owner decision before the playback test. The
  P8 playback test of 2026-10-13 (part of WS6, whose `code / 1023` question the
  WS6.6 canary answered for the C9 on 2026-10-29: `code / 1023`) showed that
  an LG OLED C9, through the TV's own player and through a Shield, applies the RPU composer: a
  deliberately green canary composer rendered green, and the preset's tint was visible next to a
  neutral bt2100. `preset` keeps the RPU exactly as `dovi_tool generate` writes it and is the
  fallback. Design: [HLG_COMPOSER.md](HLG_COMPOSER.md).
- For bt2100, `generate_rpu` rewrites the composer with `dovi84_composer::rewrite_rpu_file` before
  the `RPU.bin` sentinel. The rewrite refuses an RPU whose frames do not carry the preset mapping or
  that does not round-trip byte for byte through the `dolby_vision` crate, and writes atomically.
- **Colour contract:** every HLG input (any composer) tagged full range, with a matrix other than
  BT.2020 NCL (BT.2020 CL included) or primaries other than BT.2020 in MediaInfo or ffprobe is
  refused before any temp work (`metadata::check_hlg_colour_contract`). Untagged fields pass with a
  warning.

## `--verify`

- Resolves tools from `PATH`, validates structured RPU frame JSON, and hard-fails: malformed
  Profile 8 / L1 / L6 / CM v4.0 L9/L11/L254 metadata; a frame 0 whose CM version differs from
  `--cm-version` (`pipeline::expected_cm_version`: CM v4.0 metadata under v29, none under v40); an
  RPU frame count that differs from the muxed video track (MediaInfo `FrameCount`) or the L1
  sidecar. L6 MaxCLL/MaxFALL 0 in a passed-through Profile 7 MEL RPU is only a warning.
- Dolby Vision configuration record (`verify/dv_record.rs`, every output): ffprobe reads the
  record of the first video stream; a Profile other than 8, a missing level, a missing RPU or base
  layer, an enhancement layer, or a compatibility ID other than 1 (PQ) or 4 (HLG) fails. For a PQ
  output with another ID it also prints a hint: mkvmerge derives the ID from the HEVC bitstream, so
  the source VUI probably lacks transfer_characteristics 16. An ffprobe that cannot run, or that
  reads the stream but shows no record (an older ffprobe does not read it from Matroska), warns and
  skips the check; `dovi_tool info` and the RPU count still show the output carries Dolby Vision.
- HLG output: hard-fails when there are no measurements or the sidecar does not load, and checks
  that **every** RPU frame carries the composer the sidecar names (`dovi84_composer::check_rpu_file`).
- Authored L8 and L10 blocks (`verify/authored_blocks.rs`, every frame, generated and passed-through
  RPUs): fails two L8 blocks for one `target_display_index`, two L10 blocks for one target index,
  or an L8 target that is neither a preset (`PRESET_TARGET_DISPLAYS` plus 24 and 25) nor an L10
  block of the same frame. A generated RPU reuses the parse below; the MEL passthrough RPU is
  parsed through `rpu_guard::parse_source_rpu_file`. Any parse failure (a guard refusal, or a crate
  error such as L253) warns and skips these checks. There is no separate L8 field-presence check:
  the parser reads exactly the fields of the block length, and the guard refuses a length without a
  layout. A clean run prints "L8 and L10 blocks: consistent on all N frames."
- Generated RPU (`verify::DeliveryExpectation`; not the MEL passthrough, whose RPU can carry levels
  the crate cannot parse, such as L253, and gets only the L8/L10 parse above): parses the extracted RPU in-process (frame count from the
  parse) and hard-fails a frame whose source range differs from `metadata::expected_source_range`,
  or whose L1 differs from the sidecar scene's L1 after the generator's clamp
  (`ExtMetadataBlockLevel1::from_stats_cm_version(.., V29)`). The clamps themselves are only
  reported.
- The pipeline passes no sidecar for HDR10+ on the metadata path and under
  `--legacy-madvr-l1`, because then the RPU's L1 does not come from it.
- The look (`verify/look.rs`, `DeliveryExpectation::look`): with a look, every frame must carry
  its shot's planned L3, exactly its planned L8, the planned L2 for the 100- and 600-nit targets
  and neutral L2 for any other target, compared in RPU frames (the first shot covers the
  undecodable leading pictures, as in `extra.json`). A CM v4.0 RPU from the measured shots of an
  HDR10 or HDR10+ input without a look must carry no L8, a neutral (or no) L3 and neutral L2.
  CM v2.9, HLG, Dolby Vision inputs and L1 from HDR10+ metadata are not checked
  (`pipeline::look::expectation`). A clean run prints "Look: the planned L3, L8 and L2 on all N
  frames (S shots)." or "No look: ...".
- RPU extraction (E7.4): ffmpeg writes the output's raw HEVC to stdout and `dovi_tool
  extract-rpu -` reads it into `verify_rpu.bin` (`external::run_piped_commands`); no full-size
  `verify_video.hevc` is written. A stale `verify_rpu.bin` is removed first. A consumer that exits
  early gives ffmpeg a broken pipe, so the pair cannot hang. About 17 s on a 99,175-frame 4K episode.

## RPU generation

- **Generator clamps:** `dovi_tool generate` clamps L1. Min is written as at most 12 codes, max as
  at least 2081 (100 nits), and avg as at least 819, because mkvdovi sets
  `l1_avg_pq_cm_version: V29` under CM v4.0 too (`metadata::rpu_params`). A measured value
  outside those limits does not reach the RPU unless the look's L3 carries it (below).
- **Source range, 8.1:** mkvdovi passes `source_min_pq`/`source_max_pq` explicitly in `extra.json`
  (`metadata::source_range_pq_81`: `dolby_vision::utils::nits_to_pq_12_bit` of the mastering
  min/max, the crate's CM XML convention). Without them `dovi_tool generate` falls back to a coarse
  L6 lookup (mastering max other than 1000/2000/4000/10000 nits → 3079; mastering min other than
  ≤0.001 or exactly 0.005 nits → 0). That fallback still applies to implausible mastering values
  (peak outside `dovi_rpu_builder::MASTERING_PEAK_NITS` 100–10000, min outside
  `MASTERING_MIN_NITS` 0–1), with a warning, because a wrong-units SEI would otherwise set a
  0.1-nit source range.
- **Source range, 8.4: never pass it.** `change_source_levels` overrides on any value, and both HLG
  composers and the HLG measurement assume the preset's 62/3079 (`metadata::source_range_pq_84`).
- `extra.json` itself comes from `dovi_rpu_builder` (`RpuParams::extra_json`,
  `metadata::write_extra_json`); mkvdovi still runs `dovi_tool generate`.
- **The look** (`--look`, ROADMAP WS4.3, [LOOK.md](LOOK.md)). `pipeline::look::settle` decides
  per file, before the fingerprint and any temp work: HDR10 and HDR10+ inputs only (keyed on the
  detected type, so a Dolby Vision input rebuilt under `--mdfix` gets none); off by default under
  `--cm-version v29` and `--legacy-madvr-l1`; a missing or
  unusable look file is refused, because a conversion deletes its source and the look could not be
  made again from the output (an input that gets no look never reads the file); an
  analyzer whose `--help` lacks `l1-sidecar-luminance` turns the default into `l3` with a warning
  and refuses an explicit `auto` or look file (not probed when the sidecar decides, "Where a run
  may measure" above); more than 8 distinct L2 targets with
  `--trim-targets` do the same. `config::prepare_configuration` then plans the settled sidecar's
  scenes (the hybrid pieces for HDR10+) with `look::plan`, puts each shot's trims into the
  `extra.json` shots (`look::apply`) and writes them (`metadata::write_extra_json`). L3 offsets
  are the measured L1 minus `L1::clamped(V29)` with the average at `max(avg, 595 + 0.51 × avg)`,
  limited to -2048..2047 (the limited shots are counted in a warning). The dark weight reads
  `frames.luminance_nits` at each scene's middle frame, in measured frames. HDR10+ on the
  metadata path has no shots and gets no look. `mkvdovi manifest` runs the same `settle` (before
  its analysis) and `apply` on the sidecar's shots, and puts their trims into the manifest's `look`
  (`pipeline/manifest/mod.rs`, `measured_manifest`); its record goes beside the manifest.
- **The record** (`look/record.rs`, `pipeline::look::write_record`): after a successful
  conversion with a look, before the temp dir and the source go, `<output stem>.look.json` beside
  the output, or `$MKVDOVI_RECORD_DIR/<output stem>.<first 8 hex digits of the SHA-256 of the
  output's absolute path>.look.json`. Per shot: start and frames (RPU frames), measured and written
  L1, L3, middle-frame and scene light levels, the median and the dark weight, the L8 power and
  saturation and the L2 saturation; above them the look, its controls in look-file form, the
  mapping constants and counts. No file name or path. A failed write only warns.
- **`--mdfix`** regenerates the RPU with `dovi_tool generate`: authored L2 trims are replaced by
  neutral ones, L3 becomes neutral, L4/L8/L10 are dropped (the generator emits none), L5 is one
  sampled value, and L6 takes the mastering display from the container, else from the sampled
  source RPU's L6, else the defaults (P12.1); MaxCLL/MaxFALL still come from the container or the
  measurements. The source L6 is used only when plausible, by the 8.1 source-range rule (peak
  `dovi_rpu_builder::MASTERING_PEAK_NITS` 100..=10000 nits, minimum `MASTERING_MIN_NITS` 0..=1 nit);
  otherwise a warning names its values and the defaults apply
  (`config::fill_mastering_from_source_l6`). Under
  `--cm-version v29` the rebuild is a CM v2.9 RPU: authored L2 is dropped too, and L3, L9, L11 and L254 are
  dropped, not rebuilt. After each "Rebuilding … (--mdfix)." line it prints which authored levels
  it replaces or drops (`pipeline/mdfix_notice.rs`; `-q` hides it). Under v29 the notice names L3,
  L9, L11 and L254 as dropped ("a CM v2.9 RPU has no CM v4.0 levels").

### Generated DV metadata levels (CM v4.0 by default)

- **L1** per-frame luminance (from HDR10+ or the analyzer) · **L2** trims for 100/600/1000-nit
  targets (neutral; the look sets the saturation at 100 and 600 nits) · **L3** the look's offsets
  (neutral under `--look off`) · **L6** static mastering metadata (MaxCLL/MaxFALL) · **L8** the
  look's trims at 100 and 600 nits (`auto` and a look file) · **L9** source primaries
  (auto-detected) · **L11** content type + reference mode.
- `--cm-version v29` writes `"cm_version": "V29"` (`RpuParams::extra_json`; without it
  `dovi_tool generate` defaults to CM v4.0, which was ROADMAP P13). The RPU then carries L1, L5 and
  L6 only: no L2 and no CM v4.0 levels (L3, L9, L11, L254).
- Defaults: `--cm-version v40` (or `v29`); `--content-type movies` (valid: `default`, `movies`,
  `game`, `sport`, `user-generated-content`; `cinema`/`film` alias `movies`, `gaming` aliases
  `game`); `--reference-mode false`; `--source-primaries` auto (`0=P3-D65, 1=BT.709, 2=BT.2020`).
  `-v/--verbose` shows raw tool output; `-q/--quiet` is minimal.
- Progress uses `indicatif` spinners with TTY detection (disabled automatically in CI and
  non-interactive runs).

## What a libplacebo render can test

libplacebo (mpv, VLC, ffmpeg) reads only L1 max/avg and `source_min_pq`/`source_max_pq` from an RPU
for display mapping, plus the reshaping/NLQ. It ignores L1 min, L2, L3, L5, L6, L8, L9 and L11, so a
libplacebo render cannot test those levels.
