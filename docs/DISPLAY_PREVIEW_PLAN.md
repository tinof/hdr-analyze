# Display simulation for comparing looks

Implementation handoff, 2026-12-16. PR 1 shipped open mode (`--mode open`: sections 1, 2 and 4
without the blind export). PR 2 adds the experimental trim preview of section 3 (`--mode
proxy|both`, formula `proxy-v1`) and the blind export (`--blind`); see [Usage](#usage) and
[Limits](#limits). Build a local comparison tool that lets a reviewer answer two questions about the same shot.

1. What do the open display curves predict from the L1 we actually write?
2. Which shadows, colours and highlights deserve a closer look on a Dolby Vision display
   when we change L3 or L8?

**Every export must identify the model.** Use “Open curve · L1 only” or “Experimental trim
preview” and include “Dolby display response unknown”. An SDR image can illustrate a hypothesis
about a trim. Only a separate playback test can establish what a particular TV does.
Keep the [C9 observations](LOOK.md#what-a-display-applies) specific to that playback chain.

## Deliverable and boundaries

Add a second binary named `display_preview` to the excluded [display_sim crate](../tools/display_sim/).
Keep the existing binary, default invocation (set `default-run = "display_sim"`), numerical results and tests intact. Share its curve
code through a crate library or internal modules. Keep the tool local under the existing static
linking and distribution rules in [PROVENANCE](PROVENANCE.md). No runtime model, upload, network
call, source rewrite, new manifest version or change to conversion defaults.

Start with a single HDR10 MKV and two or more measured Profile 8.1 CM v4.0 playback manifests
made from it. Compare `off`, `l3`, `auto` and optionally a named candidate from a version 1 look
file. This isolates L3 from L8 and lets a reviewer compare an advisor's file with the built-in
look. Keep candidate selection independent of which model wrote the file. Defer imported RPUs,
already converted DV inputs, HLG, enhancement layers and target interpolation.

### Reproduce the first comparison

Run from the repo root with the installed project tools. The commands through the loop use
existing interfaces. The final command renders the open control and the trim preview side by
side; add `--blind --blind-seed <N>` for the blind viewer.

```sh
set -eu
work=$(mktemp -d)
mkvmerge -q -o "$work/base.mkv" --default-duration 0:24fps mkvdovi/tests/fixtures/inject/clip.hevc
for look in off l3 auto; do
    mkvdovi manifest "$work/base.mkv" --look "$look" --out "$work/$look.json"
done
scripts/build-libplacebo.sh
cargo run --locked --manifest-path tools/display_sim/Cargo.toml --bin display_preview -- \
    --source "$work/base.mkv" --reference "$work/off.json" \
    --candidate "$work/l3.json" --candidate "$work/auto.json" \
    --expect-look l3 --expect-look auto \
    --panels 100,600,1000 --frames 0-35 --mode both --out "$work/review"
```

On this clip (mkvdovi 0.9.0) the open control renders off, l3 and auto identically. In the trim
preview l3 equals off at every panel, because its L3 moves only L1 min (+678), which no curve
reads. Auto differs from l3 only by its L8: at 100 nits the gamma lift and saturation (1853 /
2171) raise the mean by about 2.2 nits; at 600 nits saturation alone (2048 / 2171) leaves
luminance exactly unchanged and raises mean chroma by about 3.5 nits; at 1000 nits there is no
matching L8 and nothing changes.

Use inclusive presentation indices for `--frames`. Default to shot midpoints for sheets.
Add a candidate by running the same manifest command with `--look /path/to/look.json` and a
distinct `--out`. Verify the recorded look name and file hash prefix. A warning and fallback
to auto or l3 must never pass as an evaluation of the requested file. Use `mkvdovi manifest`
throughout. Ordinary conversion can delete its input.

### Usage

`display_preview` takes one HDR10 MKV (`--source`), its reference manifest (`--reference`,
usually `--look off`) and one or more `--candidate` manifests. `--frames` (required) names
inclusive presentation indices, leading pictures included, such as `0-11,24-35`. `--samples`
picks the frames that get target frames, sheets and difference images; it defaults to the
middle selected frame of each shot. `--panels` (default `100,600,1000`), `--curve` (default
`spline`), `--source-black` and `--panel-black` (default 0.005 nits) set the open curve as
display_sim does. `--out` must not exist. The run writes into a partial directory beside it
and renames that only when every check has passed, so a failed run leaves no report.

Before decoding, the run checks the mode, the manifests (one source and one set of
measurements, measured Profile 8.1 CM v4.0 PQ, L1 for every picture, a crop) and the look
guard. It then checks the file's size, head and tail digests, the track and every packet
through the AU matcher. Use the original HDR10 source. The tool refuses tracks with a Dolby
Vision configuration record or HEVC type 62 units, which may carry Dolby Vision metadata
even in an unlabelled file. Next it
writes `frame_map.csv` (each picture's pts, decode index, decoded index, shot and coverage) and
`shots.csv` (measured and written L1, signed L3, L8 and L2 targets per shot and look). The decode
pass checks each frame's pts against that table and stops after the last selected frame.

The package holds `frames.csv` (one row per frame, look and panel: active-area statistics in
nits, deltas against the reference, temporal steps that reset at cuts and gaps, source
luminance and out-of-domain counts). It also holds 16-bit PQ target frames under
`frames/<panel>/<variant>/`, the decoded source under `frames/source/`, SDR sheets under
`sheets/`, difference images under `diffs/` with `legend.png`, `index.html`, and `run.json`
(format `hdr-analyze.display-preview-run`, version 1, with the hash of every other file). In
open mode the looks share their written L1, so their pictures are byte-identical: L3, L8 and L2
are reported, not applied.

In `frames.csv`, `over_peak_share` and `sdr_clip_share` ignore overshoots up to 0.1% of panel
peak so rounding at white does not inflate the counts. Measured luminance stays unchanged.
The SDR encoder still clips at 0 and 1.

`--mode proxy` renders the experimental trim preview instead, and `--mode both` renders both
models side by side: every model has its own `frames.csv` rows (`mode` open or proxy), and the
trim preview's images go under `proxy/`. Its curve takes the written L1 plus the signed L3 max
and avg. At 100 nits (L8 target index 1) and 600 nits (index 27) only, the L8 power then
becomes a gamma on displayed luminance between panel black and peak, and the saturation gain
scales each channel's distance from it. Every other panel is labelled "no matching L8"; L2 is
never applied. The run refuses before decoding a selected shot whose L1 + L3 lies outside 0 to
4095 or out of order, or whose applied L8 has a non-neutral slope, offset, chroma weight or ms
weight. `frames.csv` adds the L3 effect (L3 stage minus open control, `l3_delta_*`), the extra
L8 effect (trim preview minus L3 stage, `l8_delta_*`), mean chroma (max minus min channel in
nits, which a saturation change moves when luminance stays put) and the boundary excursions
counted before any clip. `shots.csv` adds the curve's input change. `proxy/l3/` and `proxy/l8/`
hold the effect images, and `run.json` publishes the operation order with the formula version.

`--blind` (proxy or both) adds `blind/viewer/`: the trim preview of every variant under a random
letter, as sheets and 16-bit target frames, with an `index.html` that keeps the model and its
limits in view, and a `responses.csv` template (preferred, ties, timestamp, region, observed
difference, confidence) to fill before opening `blind/key.json`. The key, the package's own
`index.html`, `run.json`, the CSV tables and the identified images stay outside the viewer
folder. `--blind-seed` makes the letters repeatable; the key records the seed.
The tool writes blind target frames in letter order so timestamps hide the original input order.

### Limits

- `proxy-v1` is our visualisation hypothesis, not Dolby behaviour. It is not fitted to any
  licensed tool's output, and an SDR sheet of it cannot show what a TV does with L3 or L8. The
  pages (`index.html` and the blind viewer), `run.json` and the console line say "Experimental
  trim preview" and "Dolby display response unknown"; the CSV tables and the blind key mark the
  model as mode `proxy` and formula `proxy-v1`.
- It models L8 power and saturation gain at two exact targets only. It ignores L1 min, L3 min,
  L2 and the L8 of any other target. The open control still ignores every trim.
- Luminance statistics and difference images cannot show a saturation change, which keeps
  luminance. Read the chroma columns and the sheets for it.
- A near-black shot whose L1 + L3 average exceeds its maximum is refused when `--frames` selects
  it. [LOOK.md](LOOK.md) "Limits and open questions" counts four such shots on the A/B title.
  Decided 2026-12-17 (owner): keep the refusal. A clamped variant would be a separately
  labelled experiment that keeps the original values.

### Build decisions (2026-12-16)

Checked against the code and a fresh run of the commands above on mkvdovi 0.9.0: the
checkpoint 1 numbers, the gamma inversion of step 3 and the L8 indices (1 is 100 nits and 27
is 600 nits in `ExtMetadataBlockLevel8::trim_target_nits`) hold. These choices close what the
plan left open.

- **Two pull requests.** The first ships the binary, sections 1 and 2, and section 4 in open
  mode: `run.json`, `frames.csv`, target frames, sheets and difference images. The second adds
  section 3 (`--mode proxy|both`) and the blind export. In open mode `off`, `l3` and `auto`
  render the same pictures, so a blind open comparison has nothing to rank.
- **Library and binaries.** `src/lib.rs` holds the shared modules. `src/main.rs` stays the
  `display_sim` binary, and `src/bin/display_preview.rs` plus a `preview/` module tree hold the
  new tool. Each file stays at or under 800 code lines and each function at or under 150.
- **Decoder.** `ffmpeg-next` 9 with the workspace features. It demuxes packets in decode order
  with their bytes and decodes `yuv420p10le` frames with their pts, without swscale. The bytes go
  through `AuMatcher` (size, pts, IRAP CRC-32, order). The file goes through `check_source`
  (`sha2` over the 1 MiB head and tail) and the stream through `check_track` (CodecPrivate
  digest, size, time base). Conversion is ours, in f64. Limited range expands as
  `(Y − 64) / 876` and `(C − 512) / 896`. Chroma is upsampled bilinearly for left siting, and an
  unspecified location counts as left (the HEVC default). Any other siting is refused. Then
  come the BT.2020 NCL matrix (Kr 0.2627, Kb 0.0593) and the ST 2084 EOTF. The run records each
  of these choices.
- **Target frames.** 16-bit PNG in PQ over BT.2020 with a `cICP` chunk (9, 16, 0, 1): lossless at
  that depth and readable by an HDR viewer. Exact values stay in `frames.csv`, counted before
  any clip.
- **SDR sheets.** The fixed transform per panel divides displayed nits by the panel peak,
  converts BT.2020 to BT.709 with a 3×3 matrix, clips outside 0..1, applies the sRGB
  OETF and writes 8-bit PNG with an `sRGB` chunk. There is no highlight compression, because the
  curve has already mapped into the panel. No text is drawn into pixels. Each output folder gets
  a static `index.html` (no script, no network) whose captions carry the model label, the panel
  and "Dolby display response unknown". Sheets stay at or under 1600 px on the long edge, so an
  agent can read them as images.
- **Look guard.** `--expect-look NAME`, once per candidate in order, must equal each manifest's
  look name (`off` for a manifest without a look). A mismatch exits non-zero before decoding.
- **Tests.** The pts matching is a pure function with unit tests for reordered B-frames,
  variable durations, two leading RASL pictures and a cut. The end-to-end tests make their MKV
  with the `ffmpeg` CLI (libx265, Matroska muxer, B-frames) and build their manifests in Rust
  with `PlaybackManifest`, so they need neither mkvdovi nor the corpus. The CI job that runs
  `tool:display_sim` (`l1-regression`) already installs the FFmpeg dev libraries and CLI.
  display_sim never skips, so a missing tool fails the test.
- **Deferred.** Reading `sheets.tsv` from the look advisor, HLG and imported RPUs. A preview that
  the advisor reads before answering is a later step, and it needs the proxy first.

## 1. Bind each picture to its metadata

- Depend on the local `dovi_rpu_builder` and call `PlaybackManifest::parse` and `shot_trims`.
  Follow [PLAYBACK_MANIFEST](PLAYBACK_MANIFEST.md) for source identity, track, AU matching and
  coverage. Verify against the actual source, including packet identity and timestamps. Require
  equal analysis settings, shot starts, measured L1, RPU settings and full coverage across looks.
  Reject stale sources, gaps, ambiguous timestamps and unsupported formats with an actionable error.
- Decode once in presentation order. Match decoded PTS to sorted picture PTS in the track time
  base, removing the first `leading_skipped` pictures exactly once. Shot starts use stream indices.
  Record stream index, decoded index, PTS and shot index. Test reordered B-frames, variable frame
  durations, two leading RASL pictures and a cut marked by distinct colours on either side.
  A rate multiplied by elapsed time cannot establish frame identity.
- Compute written L1 via `L1::clamped` with `rpu.l1_avg_pq_cm_version`, even when that is V29
  inside V40. Keep measured, written and hypothetical values separate. Read the signed L3 deltas
  once, accounting for the builder's 2048 bias. Keep missing blocks distinct from neutral codes.
- Stream frames with bounded memory. Restrict v1 to limited-range 10-bit BT.2020 non-constant
  luminance PQ HEVC. Pin and record decoder, chroma siting, upsampling, range expansion, matrix
  and PQ transfer. Disable automatic tone mapping and dynamic metadata application. Work in
  floating-point linear BT.2020 RGB in nits. Count out-of-domain samples before any clipping.
  Apply the same active-area mask to every variant and exclude bars from statistics.

**Checkpoint 1**

Produce an inspectable frame-to-shot table before rendering. For the 36-picture
fixture I measured one full-coverage shot with measured min/avg/max 690/2076/3697. Auto added
L3 +678/0/0 and L8 power/saturation 1853/2171 at 100 nits and 2048/2171 at 600. Record the
versions used if regeneration differs. This ramp cannot exercise an average lift.
Add a dark shot with distinct average and maximum and a nonzero L3 average. Verify the exact
curve inputs even if output pixels coincide. Name fields on import. Look record triples use
min/avg/max while WS7 CSV uses min/max/avg.

## 2. Establish the open-curve control

Use the existing `curves::Mapping` and `sim::Response` with pinned libplacebo 7.387.0, written
L1 max/avg and the same black levels as the histogram run. Start with spline. Carry source range,
panel peak, panel black, curve, effective target and exposure into the report. State which inputs
the curve actually consumes. Keep peak detection off in any external render comparison.
See [WS7](../ROADMAP.md#ws7-evaluation-in-displayed-picture-units) and [the renderer limits](MKVDOVI_PIPELINE.md#what-a-libplacebo-render-can-test).

For a reproducible RGB preview map linear luminance Y through the curve and scale linear RGB by
Yout/Y. Map zero to neutral display black. Document the BT.2020 coefficients and treatment of
negative channels. This is our colour reconstruction around a scalar curve. Full libplacebo
rendering can differ in exposure and gamut mapping. Compare the scalar path against WS7 on
identical PQ bins before comparing images. Never infer pixel locations from a histogram.

**Checkpoint 2**

Identical written L1 and range must produce byte-identical open previews for
off, l3 and auto. A synthetic change in L1 max above panel peak must move the expected highlights.
Keep the existing 1000-nit spline gate for +75 and +140 codes. Test a below-peak no-op too.

## 3. Add an explicitly experimental trim preview

Make this mode opt-in. The following equations define a proposed, versioned visualization
(`proxy-v1`). They describe our experiment only. Keep the open control available beside it.

1. Add signed L3 max and avg to **written** L1 max and avg before curve setup. Report L3 min
   without applying it. Reject invalid reconstructed codes or inverted ranges. A curve can ignore
   average, so log both the input change and the resulting pixel change.
2. Select L8 by exact target index, 1 for 100 nits and 27 for 600. At 1000 use L1 plus the
   supported L3 terms and label “no matching L8”. Never borrow a neighbouring trim or stack L2
   saturation on L8. List all ignored fields. Reject unsupported non-neutral L8 controls in
   proxy mode. Leave the open control usable independently.
3. Invert the [look code mapping](LOOK.md) with p = power / 2048, gamma = 4 / (1 + p) − 2
   and gain = saturation_gain / 2048. After curve mapping, normalize Y between display black
   and peak to x in [0,1]. For this illustration use x raised to 1 / (1 + gamma), then restore
   nits and rescale RGB to the new Y. Scale each channel's difference from that Y by gain.
   Preserve exact identity at neutral codes. Count boundary excursions and retain pre-clip values
   for diagnostics. Publish this operation order and the formula version with each run.
4. Save the change due to L3 alone and then the extra change due to L8. Only the latter should
   distinguish auto from l3 when their L3 values match. Keep simulated effect size separate from
   confidence in what a device will display. Never fit these equations to licensed tool output.

**Checkpoint 3**

Neutral controls preserve pixels. A positive gamma lifts mid-grey with endpoints
fixed, saturation leaves greys fixed and changes coloured patches, and the 100-nit trim cannot
affect 600 or 1000. An L2-only change has no effect. Verify these properties before SDR encoding.

## 4. Produce the review package

- Write a versioned `run.json` with input hashes, command options, versions, assumptions, unsupported
  levels, warnings, per-shot codes and output hashes. Write `frames.csv` with one row per frame,
  variant, mode and panel. Include mean, p01, p50, p99 and peak Y in nits, fractions at black
  and peak, out-of-gamut share, and deltas against the reference before SDR conversion.
- For contiguous windows report the change in candidate-minus-reference mean Y between adjacent
  frames in nits. Reset at shot boundaries and gaps. Mark cuts separately. Include a static
  pattern with a metadata pulse and a moving fade. Motion can mimic pumping.
- Save lossless high-precision target frames for requested samples with explicit units and colour
  metadata. Make tagged sRGB PNG sheets and aligned frame sequences for visual inspection.
  Use one documented fixed transform per panel across every variant and frame, including the
  same gamut conversion and highlight compression. No per-image normalization. Label the
  simulated peak and SDR encoding separately. Include a common-scale difference image with
  legend and an optional clearly labelled shadow lift. Measure before resizing or labelling.
- Reuse the shot grouping in [the look advisor](LOOK.md) via `sheets.tsv` where practical.
  Its `frame` is decoded and `stream_frame` includes the leading count. Use these for selection,
  never the advisor’s approximate seek time for matching. Include dark interiors,
  skin tones, saturated colours, daylight, small highlights and transitions. A blind export uses
  randomized letters with the key, identifying filenames and metadata outside the viewer folder.
  Keep mode and limitations visible. Record ties, timestamp, region, observed difference and
  confidence before revealing the key. Keep media, paths and real-title reports outside Git.

## 5. Acceptance and review handoff

Submit the control and the proxy as separately reviewable changes. Include a short user guide,
synthetic fixture generator, expected values with derivations, and one reproducible comparison.
Keep synthetic tests independent of the private corpus. Follow [TESTING](TESTING.md) and run the
project gate plus `tool:display_sim` in [the workflow](../.claude/workflow.md). Exercise the
new CLI end to end. Report unavailable checks and exact tool versions.

The implementing agent should leave the diff or commit IDs, commands, output directory and
known discrepancies for the reviewing agent. The reviewer should independently do the following.

- Rebuild from the documented commands. Check source hashes before and after, deliberately swap
  a manifest, shift a timestamp and try a truncated decode. Require clear failures without a
  successful-looking partial report.
- Trace a dark shot and a bright shot from manifest through written L1, L3 bias, L8 target,
  floating-point pixels and PNG. Compare a neutral ramp against the existing simulator at all
  4096 bins. Require agreement within 1e-6 nits when using the same scalar function and precision.
  Use separately derived black, grey and colour patch expectations for the RGB path.
- Repeat the control and isolated trim tests above, including the case where no pixels change.
  Inspect the blind sheets before opening the key. Verify labels, stable scaling, temporal resets
  and repeatable results excluding run-specific paths, timestamps and randomized labels.
- Report software correctness, preview observations and device evidence separately. If playback
  is available, compare blinded off, auto and candidate versions on identical base pictures.
  Log device, player, picture mode, ambient settings and disagreements. Without playback, mark
  device validation pending. Keep the [WS4.16 viewing decision](LOOK.md) and WS7.2 ColorVideoVDP
  gate independent. No automatic parameter changes or claims of Dolby equivalence follow from
  passing this plan.
