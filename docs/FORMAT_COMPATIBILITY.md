# Format compatibility and conversion guide

How `mkvdovi` converts HDR10, HDR10+, and HLG sources, maps brightness metadata, generates CM v4.0
metadata, and verifies the result. For every flag, see [CLI_REFERENCE.md](CLI_REFERENCE.md). For
analyzer accuracy and remaining technical gaps, see [CM_ANALYZE_PARITY.md](CM_ANALYZE_PARITY.md).

## Conversion paths

| Input | Output | Picture re-encoded | Maturity |
|-------|--------|--------------------|----------|
| HDR10 | Profile 8.1, CM v4.0, L1 from analyzer measurements | No | Measurement comparisons published; playback unvalidated |
| HDR10+ | Profile 8.1, L1 from the hybrid: HDR10+ peak, measured average and minimum (`--hdr10plus-l1 hdr10plus`: source HDR10+ metadata alone) | No | Measurement comparisons published; playback unvalidated |
| HLG | Profile 8.4, HLG base layer kept, L1 through the 8.4 decode (luma and chroma curves) | No | Decode validated against libplacebo; composer applied on an LG OLED C9 |
| Dolby Vision Profile 7 MEL | Profile 8.1, metadata-only enhancement layer discard | No | Works |
| Dolby Vision Profile 7 FEL | None: the file is refused | – | Not supported ([plan](FEL_PLAN.md)) |
| Dolby Vision Profile 8 or MEL with `--mdfix` | Profile 8.1 with rebuilt metadata, source kept | No | Works, not a guaranteed improvement over authored metadata |

Not supported: Profile 7 FEL input, Profile 8.2 (SDR base) input, Profile 5 output, and XML metadata export.

- HDR10: the base layer is copied unchanged. When no compatible measurements exist, `mkvdovi`
  runs `hdr_analyzer_mvp` and supplies its measurements to `dovi_tool generate`.
- HDR10+: the base layer is copied unchanged. Source HDR10+ metadata is extracted with
  `hdr10plus_tool`. When extraction runs but yields no metadata (the step exits with an error or
  writes an empty file), mkvdovi scans the stream for HDR10+ payloads. With none, the file falls
  back to HDR10 analysis. With payloads that `hdr10plus_tool` could not extract, the default and
  `--hdr10plus-l1 hdr10plus` warn with the counts and fall back to HDR10 analysis; an explicit
  `--hdr10plus-l1 hybrid` refuses the file, also when every frame carries a payload.
  `hdr10plus_tool` is not checked at startup, and if it cannot be started the file fails instead
  of falling back. mkvdovi also counts the frames that carry their own payload next to extracted
  metadata (`hdr10plus_tool` gives a frame without one the previous frame's): partial coverage
  warns with the counts under the default and `hdr10plus`.
  By default (`--hdr10plus-l1 hybrid`) the analyzer also runs and writes its measurements next to
  the input. Scenes are the union of the HDR10+ starts and the analyzer's cuts; the peak per piece
  comes from HDR10+, the average and minimum from the measured frames, and L5 and measured L6 light
  levels apply as for HDR10. `--hdr10plus-l1 hdr10plus` skips the analyzer and supplies the
  metadata directly to `dovi_tool generate`. Without the flag, a file that cannot take the hybrid
  uses that path with a warning: `--analysis-quality fast`, `--legacy-madvr-l1`, a missing or older
  analyzer, a malformed HDR10+ scene list (including a first start other than 0), a failed
  analysis, an unusable sidecar, or an HDR10+ frame count other than the stream's. An explicit
  `--hdr10plus-l1 hybrid` refuses those files, partial payload coverage, a coverage count that
  fails (next to extracted metadata, or when `hdr10plus_tool` extracted nothing) and metadata from
  the `--skip-reorder` retry (source kept; an older analyzer only when analysis has to run) and
  cannot be combined with `--legacy-madvr-l1`.
- HLG: the base layer is copied unchanged and the output is Dolby Vision Profile 8.4 (HLG
  backward-compatible). A Profile 8.4 RPU carries a reshaping curve set, the composer, that a Dolby
  Vision decoder uses to turn the HLG signal into PQ. `--hlg-composer` selects it. `preset` is
  the `dolby_vision` crate's `Profile84` preset, which `dovi_tool generate` embeds; with it the RPU
  is kept exactly as `dovi_tool` writes it. `bt2100`, the default since 2026-10-03, is a composer
  fitted to the BT.2100 / BT.2408 1000-nit HLG-to-PQ conversion that keeps neutrals neutral
  ([HLG_COMPOSER.md](HLG_COMPOSER.md)). `mkvdovi` writes it into every RPU frame after
  `dovi_tool generate`. A playback test (2026-10-13) showed that an LG OLED C9 applies a composer
  other than the preset; other devices are untested. `hdr_analyzer_mvp` measures the HLG stream through the
  selected composer's decode: the luma curve for luma statistics, and for max-RGB peaks and means
  the full reconstruction (luma curve, the two chroma MMR curves and the RPU's YCbCr-to-RGB matrix).
  Both are clamped to the RPU's declared source range (PQ codes 62–3079, about 0–1000 nits), so L1
  describes what the decoder reconstructs. The sidecar names the composer in
  `analysis.luminance_mapping`: `"dovi84-v3"` (preset) or `"dovi84-bt2100-v1-spec420"` (bt2100), the
  decode with the chroma curves at chroma resolution (ETSI GS CCM 001 §5.4.2.3.3) and bilinear
  upsampling at the stream's chroma location. `mkvdovi` reuses HLG measurements only when that value
  names the selected composer; a sidecar of the other composer, the pre-spec 4:2:0 names
  `"dovi84-v2"` and `"dovi84-bt2100-v1"`, and older luma-only `"dovi84-v1"` sidecars from
  pre-release builds are re-analyzed. An analyzer whose `--help` does not name the selected
  composer's mapping is refused before any analysis, for every composer. HLG
  input tagged full range, with a matrix other than BT.2020 non-constant luminance, or with primaries
  other than BT.2020 is refused before any work, because the RPU cannot describe it (see
  [CLI_REFERENCE.md](CLI_REFERENCE.md#hlg-input)). GPU analysis
  (`--hwaccel cuda`) works for HLG exactly as for HDR10. Broadcast HLG that signals BT.2020 in the
  VUI and HLG in the alternative transfer characteristics SEI (BBC iPlayer style) is handled: the
  analyzer reads the transfer from decoded frames, and the output still gets Dolby Vision
  compatibility ID 4 (HLG).
- Profile 7 MEL: the enhancement layer carries no picture data. It is discarded and the RPU is
  converted to Profile 8.1 with `dovi_tool`; the authored metadata is kept unless `--mdfix` is given.
  FFmpeg 9's `dovi_split`/`dovi_rpu` filters cannot do this conversion, and what it changes on a
  single-layer player such as the Nvidia Shield is in [FFMPEG9_DOVI_EVALUATION.md](FFMPEG9_DOVI_EVALUATION.md).
- Profile 7 FEL: refused, with or without `--mdfix`. The file fails with an error before any
  temporary work, the source is kept, and a multi-file run continues with the next file. The BL+EL
  compositor and its re-encode were removed: the compositor did not match the Dolby Vision
  reconstruction specification (ETSI GS CCM 001) on real discs. A design that keeps the base layer
  bit-exact is planned in [FEL_PLAN.md](FEL_PLAN.md). `mkvdovi inspect` still reports FEL.
- Profile 8 record vs. RPU: when the configuration record says Profile 8 and the RPU names another
  profile, the RPU decides, with a warning. A Profile 7 FEL RPU is refused, a MEL RPU is converted
  as MEL. An unreadable RPU keeps Profile 8.
- Profile 8.2 (compatibility ID 2, SDR base layer) and compatibility ID 0 (no backward-compatible
  base layer): refused by name before any temporary work, also under `--mdfix`. `mkvdovi` delivers
  only Profile 8.1 (PQ, ID 1) and 8.4 (HLG, ID 4). A record ffprobe cannot read passes.

`mkvdovi` never encodes video. On every path the picture data is copied unchanged, so conversion
quality depends on metadata accuracy and the display's mapping.

### Analyzer input contract

`hdr_analyzer_mvp` measures PQ (SMPTE ST 2084) and HLG (ARIB STD-B67) signals. Any other tagged
transfer is refused, including the BT.2020 10/12-bit tags, which share the BT.709 SDR curve. An
untagged transfer is analyzed as PQ with a notice. Samples are interpreted as limited range with
BT.2020 non-constant-luminance coefficients; streams tagged full range or with another matrix
(BT.2020 constant luminance included) produce a warning. `mkvdovi` refuses such HLG input instead.

`mkvdovi` also refuses PQ input tagged full range before any work, for every input whose Profile 8.1
RPU it generates: HDR10, HDR10+, and Profile 7 MEL / Profile 8 under `--mdfix`. It reads MediaInfo
(effective and original range), the ffprobe stream and the first decoded video frame, because an
MKV container can tag a full-range stream as limited; any source naming full range refuses.
Untagged range is accepted as limited. The matrix and primaries of PQ input are not checked, and
the Profile 7 MEL fast path (no `--mdfix`) keeps the authored RPU without a check.

### Analysis quality and optimizer behavior

For HDR10/HLG analysis, `--analysis-quality` selects:

| Preset | Resolution | Frames analyzed |
|--------|------------|-----------------|
| `fast` | half | every third frame |
| `balanced` | half | every frame |
| `accurate` | full | every frame |

The default `auto` resolves to `accurate` on every host, so a file gets the same L1 with or without
GPU analysis, and with NVDEC or software decode. On the CPU it takes about two to three times as long as `balanced`; `balanced` is
faster but misreads small highlights, high and low, and gives no measured MaxCLL.

The analyzer still computes its dynamic `target_nits` optimizer for the madVR `.bin`, but `mkvdovi`
does not use it for L1. HDR10/HLG RPUs take per-scene L1 minimum, max-RGB mean, and maximum from the
analyzer's `.l1.json` sidecar. `--legacy-madvr-l1` restores the old
`dovi_tool generate --madvr-file --use-custom-targets` path, where L1 max follows optimizer
`target_pq` and L1 avg is a placeholder; use it only to reproduce old output. It is HDR10-only: HLG
input with `--legacy-madvr-l1` is refused, because Profile 8.4 needs L1 measured through the 8.4
decode.

Existing measurements next to the input are reused only when their sidecar validates: scenes start at
frame 0, are contiguous, cover the input's video frame count within a small tolerance (MediaInfo
estimates the count from the duration for some MKVs), and (version 2 and later) name the same file
and size. A scene outside min ≤ avg ≤ max only produces a warning, because percentile and robust peak
estimators and `--peak-domain luma` can legitimately produce one. Otherwise `mkvdovi` warns and re-runs the analyzer. Reused measurements
print their provenance, with a warning when they were analyzed more coarsely than the resolved
`--analysis-quality`; under `accurate` such measurements are re-analyzed instead of reused.

`--target-peak-nits` belongs to `hdr_analyzer_mvp` v6 header output and does not configure a display
target in `mkvdovi`. The planned opt-in `mkvdovi --target-nits` workflow does not exist yet.

### Active-area detection

The analyzer probes seven positions across the middle 70% of a seekable input by default, rejects
black/low-signal candidates, clusters crops within a two-pixel edge tolerance, and commits a stable
crop before analysis. If multiple aspect-ratio modes are observed, their union is used so full-frame
picture is not cut. Scene cuts provide reporting-only stability telemetry; the crop does not yet
change per scene.

Use `--crop-probes 0` for the hardened in-stream fallback or `--no-crop` for full-frame diagnostics.
The committed crop is recorded in full-resolution coordinates and emitted as L5 active-area offsets.
Sampled source L5 keeps precedence for Dolby Vision inputs. Because the crop is one conservative
stream-level union, changing aspect ratios are not described per scene.

### L1 measurement sidecar

Every `hdr_analyzer_mvp` run writes `<output>.l1.json` next to the madVR `.bin` (`--light` writes it
without a `.bin`). The versioned JSON records the minimum percentile, denoise mode, committed crop,
per-frame robust minimum, Y/max-RGB means and peak, and per-scene min/avg/max values as 12-bit
PQ codes. Scene minimum is the minimum of the
noise-rejected per-frame minima. Use `--min-percentile <percent>` to change the default P0.1 lower
percentile; `--min-percentile 0` requests the absolute minimum.

The Y-luma and max-RGB means in the sidecar are unfiltered: each frame value is that frame's mean
and each scene value is the mean of its frames (version 4). The histogram EMA and temporal median
apply only to the histograms and the frame average in the madVR `.bin`. Robust minima are raw
per-frame spatial-percentile measurements.

`mkvdovi` passes the per-scene values to `dovi_tool generate` as explicit shots. The generator
clamps them before it writes the RPU: a minimum above 12 codes is written as 12, a maximum below
2081 (100 nits) as 2081, and an average below 819 as 819. Values inside those limits reach the RPU
unchanged. Sidecar version 2 added `analyzer_version`, `source` (file
name, size, dimensions, transfer), `analysis` (downscale, sample rate, GPU use, crop disabled), and
stores `crop` in full-resolution coordinates (`crop_space: "full"`). Version 3 adds
`analysis.luminance_mapping`: `pq`, or for HLG the composer whose full Profile 8.4 decode was
measured (`dovi84-v2` for the preset; `dovi84-bt2100-v1`, added later without a version change, for
the bt2100 composer; both replaced in version 5 by `dovi84-v3` and `dovi84-bt2100-v1-spec420` for
the spec 4:2:0 decode, again without a version change). Version 4 has the same layout and stores unfiltered averages. Max-RGB runs also
write `light_level` (`max_cll_nits`, `max_fall_nits`): the content light levels of CTA-861.3 over
the active image area, with the frame average taken in linear light. The block is optional, so a
version 4 sidecar written before it existed stays valid.

Version 5 adds `source.stream_frames` and `source.leading_skipped_frames`. A stream cut
at an open-GOP CRA picture starts with RASL pictures that no decoder outputs. They still come first
in the RPU's presentation order, so measured frame `i` is stream frame `i + leading_skipped_frames`.
`mkvdovi` moves the scenes back by that count, and `--verify` compares in stream frames. The
analyzer refuses a stream that loses any other picture, for example one that does not start at a
random access picture.

Version 6 adds `frames.max_pq_12bit` and `peak_source`. Each scene's `max_pq_12bit` is the
maximum of its frames in the new array. `peak_source` is what the frame peak follows: `max`,
`histogram99` or `histogram999`. `max` is the direct peak of `peak_domain` and `peak_estimator`. The
value records what was applied, not what was asked for: `--peak-source` works only in the histogram
smoothing pass, so with `--hist-bin-ema-beta 0` and `--hist-temporal-median 0` it stays `max`, and an
unknown name is applied, and recorded, as `max`.

Version 7 changes no field. From it on, CPU analysis of a 10-bit 4:2:0 source at
`--downscale 1` reads the decoder's codes unconverted on every decode route. With `--hwaccel cuda`
and CPU analysis (an analyzer without `+cuda`, `--pre-denoise median3`, a CUDA start that fails),
the analyzer copies the NVDEC P010 frames into its analysis frames with each sample shifted down by
6; up to version 6 it converted them with swscale, which moved the codes. A version 6 or older
sidecar does not record which decoder ran.

Version 8 changes no field. From it on, the analyzer reads a luminance histogram bin at
the PQ of its centre, with the bin edges the writer used. Up to version 7 it read bin `b` as PQ
`b / 255`, so 1000 nits read as about 305. With `peak_source` `histogram99` or `histogram999` the
frame peaks now read up to about three times higher. They never exceed the frame's direct maximum.
The default `max` peak source gives the same L1 as version 7.

`mkvdovi` re-analyzes, with a warning, a version 7 or older sidecar whose `peak_source` is
`histogram99` or `histogram999`. It reuses a sidecar without `peak_source` (before version 6) with
an advisory that its peaks may read low.

Version 9 (current for every run but `--light`) adds each frame's mean light level for PQ input.
`frames.luminance_nits` holds one value per analyzed frame. Each value is the mean linear-light
BT.2020 luminance over the crop:
0.2627 R + 0.6780 G + 0.0593 B, each component through the ST 2084 EOTF. Values are in nits,
rounded to 0.001. Each scene's `mean_luminance_nits` is the mean of its frames' unrounded values,
rounded the same way. HLG sidecars carry neither key. The other fields, the `.bin` and the L1
values are unchanged. CPU and CUDA analysis write identical values.

From version 9, `mkvdovi` rejects a PQ sidecar that lacks a scene or frame light level, or holds one
outside 0 to 10000 nits. A run that needs the light level re-analyzes an older sidecar with a
warning, and refuses an HLG one. The default look (`--look auto`) and a look file need it, so a
default conversion re-analyzes measurements older than version 9; `--look l3` and `--look off` reuse
them. The look reads `frames.luminance_nits` at each scene's middle frame ([LOOK.md](LOOK.md)). In
the HDR10+ hybrid, each piece takes the mean of its frames' light levels. The look advisor script
(`scripts/look-advisor/`, [LOOK.md](LOOK.md)) reads version 9, and version 10
of a light measurement (below), and refuses any other.

Version 10 is written by `--light` only ([CLI_REFERENCE.md](CLI_REFERENCE.md#light-measurement)).
It is version 9 with `analysis.sampling`: `"studio-keyframes-v1"` and these meanings:

- `scenes` are the studio's shots (`scene_refresh_flag` of the CM v2.9 RPUs), not detected ones. A
  scene's `avg_max_rgb_pq_12bit` is the final value. For a shot that was not decoded in full it is an
  estimate from the keyframes and the studio's L4, and differs from the mean of its frames.
- Only the keyframes, the shots decoded in full and some middle frames are measured, on one pixel of
  each 2x2 block, and which one changes from block to block. The arrays in `frames` still hold one value per frame: every other frame
  repeats the nearest measured frame of its shot. The middle frame `(start + end) / 2` of each scene
  holds the light level the look reads.
- `min_pq_12bit`, `max_pq_12bit` and the mean light level of a scene come from those repeated
  values, so a peak between two keyframes is missing.
- `analysis.downscale` and `analysis.sample_rate` are 1 and say nothing about this. There is no
  `light_level`: a maximum over all frames is not known.
- The AU table of the run names `studio` as its `scene.detector`.

Two readers accept version 10, and only when `analysis.sampling` is exactly that value:

- `mkvdovi manifest --light` (`metadata::load_l1_sidecar` with `SidecarExpectation::light`). It refuses
  versions 1–9 in turn. Every other load in `mkvdovi` asks for the other kind, so a conversion, its reuse
  of measurements, the HDR10+ hybrid, `--verify` and an ordinary manifest refuse version 10 and say why.
  A live log (`--live-dir`) with version 10 is taken only by such a run too.
- `scripts/look-advisor/look-advisor.py`, which reads the light level of each shot's middle frame
  and each scene's `min_pq_12bit`, `avg_max_rgb_pq_12bit` and `max_pq_12bit`. It refuses a sidecar
  where one of the three is missing or outside 0 to 4095.

`tools/l1_diff` refuses version 10, because it scores every frame. `convert-with-look.py` passes it over.

`mkvdovi --legacy-madvr-l1` reads a `.bin` without its sidecar. That is why `--light` writes none and
refuses to run beside one.

`mkvdovi` accepts versions 1–9 for every run without `--light`. When it decodes with NVDEC (`--hwaccel cuda`, which `auto` becomes on
an NVIDIA host), it analyzes again instead of reusing a version 6 or older sidecar with
`analysis.gpu: false` at downscale 1, in a conversion and in `mkvdovi manifest`. GPU analysis,
downscale 2 and a sidecar without `analysis` (version 1) stay reusable, and with `--hwaccel none`
every such sidecar does. A fresh version 6 sidecar of that kind, from an analyzer without the
repack, is refused after the analysis, and mkvdovi removes the `.bin`, `.l1.json` and `.au.json` that
run wrote; the default HDR10+ hybrid takes the metadata path instead. `--verify` does not check the
decode route. `--hdr10plus-l1 hybrid` needs version 6 or later with a max-RGB domain and
`max` estimator and source. It re-analyzes anything else with a warning, because a piece without a
usable HDR10+ peak takes the largest peak of its own frames. That peak is still a measurement: analysis at
`--downscale 2` (`--analysis-quality balanced`), or with `--pre-denoise median3` can miss a small
highlight. Without `--hdr10plus-l1`, an analyzer that is missing or whose `--help` does not name
`l1-sidecar-frame-peak` takes the file to the metadata path with a warning, even when reusable
measurements sit beside it. Under `--require-measurements` and `--measure-only` the sidecar decides
instead, whatever the local analyzer's `--help` names. An explicit `--hdr10plus-l1 hybrid` reuses those measurements, and
refuses such an analyzer before a fresh analysis, so existing measurements stay in place. Other conversions also reuse older
versions.

`mkvdovi` reuses a sidecar below version 5 only when its frame count
matches the input exactly, and it reuses a sidecar below version 4 with a warning that its averages were smoothed
over time (delete the measurements to re-analyze). HLG input requires version 3 or later with the selected composer's name, and a `dovi84`
sidecar is rejected for a non-HLG input. Version 1 carries no identity or full-resolution crop, so
only structure and frame count are checked and no L5 is derived from it.

### AU table

`hdr_analyzer_mvp --au-table` also writes `<measurements>.au.json` (version 1) for the playback
manifest of the NuvioTV fork. It lists every packet of the video stream in decode order (pts in
the stream time base, size, CRC-32 of IRAP pictures) with the source identity (size, SHA-256 of
the first and last MiB) and track identity (CodecPrivate digest, dimensions, time base). It is
bound to the sidecar of the same run by `sidecar_sha256`. It is written only when the decoder's
output is the pictures in pts order (after the skipped leading pictures), so a picture's
presentation index is its pts rank. `--light` always writes it, and proves the same order from the
stream's picture order counts instead of decoding every picture. Every analyzer run removes an AU
table left by an earlier run; `--light` removes an earlier sidecar too.
Schema and rules: [`PLAYBACK_MANIFEST.md`](PLAYBACK_MANIFEST.md).

### Live log

`hdr_analyzer_mvp --live-log <PATH>` writes version 1 of `hdr-analyze.live-log`. It holds the shots
and the AU table's rows while the film is still being measured. A reader can use the first shots
long before the run ends. The writer is `hdr_analyzer_mvp/src/live_log.rs`; a change of the format
bumps the version. The reader is `mkvdovi/src/pipeline/manifest/live/log.rs`
(`mkvdovi manifest --live-dir`), with no crate link between the two.

The file has one JSON object per line, and each line is written at once. A run empties the file when
its analysis starts. A run that is refused, or that cannot open its input, leaves an older log as it
is, so give every run a new path. A reader takes a line only once its line break is there. It skips
empty lines, and treats a line it cannot parse as the end of the log. `record` names the kind:

| `record` | When | Fields |
|----------|------|--------|
| `start` | the first line, unless the log stops before it | `format`, `version`, `analyzer_version`, `au_table_version`; the AU table's `source`, `track`, `leading_skipped` and `scene`; `sidecar` |
| `aus` | before the shots that need the rows | `start`, `count`, `pts_first`, `pts_delta`, `size`, `non_picture`, `irap_crc32` |
| `shot` | once the shot is final | `index`, `scene`, `luminance_nits` |
| `end` | the last line of a complete log | `aus`, `stream_frames`, `shots`, `sidecar_sha256` |
| `stopped` | the last line of a log that ended early | `reason` |

```json
{"record":"aus","start":0,"count":3,"pts_first":0,"pts_delta":[167,-84],"size":[2087,641,214],"non_picture":[],"irap_crc32":[[0,2774613083]]}
{"record":"shot","index":0,"scene":{"start":0,"end":2,"min_pq_12bit":0,"avg_luma_pq_12bit":1249,"avg_max_rgb_pq_12bit":1249,
 "max_pq_12bit":2183,"mean_luminance_nits":16.735},"luminance_nits":[16.27,16.186,16.334]}
{"record":"end","aus":3,"stream_frames":3,"shots":1,"sidecar_sha256":"ed06318b…"}
```

(The shot is broken into two lines here; in the file it is one.)

- `start` waits until the crop is known and the leading pictures are counted. Its `sidecar` is the
  L1 sidecar without `scenes`, `frames`, `light_level` and `source.stream_frames`.
- `aus` rows are in decode order, and their indices are those of the whole AU table. All rows
  joined are the table's `aus`. How the rows are split depends on the decoder and is not stable.
- `shot` entries come in order and without gaps. `scene` is the sidecar's entry for that scene. Its
  `start` and `end` count measured frames, as in the sidecar: stream picture
  `start + leading_skipped`.
- `hdr_analyzer_mvp --light` writes the same log. Its `sidecar` is version 10 with
  `analysis.sampling`, and `scene.detector` is `studio`.
- `luminance_nits` holds the sidecar's `frames.luminance_nits` for the shot's frames (PQ only). The
  look `auto` reads the value of the middle frame, `(start + end) / 2`.
- `end` follows the sidecar and the AU table, and names that sidecar by its SHA-256. A log with
  neither `end` nor `stopped` is still being written, or its run was killed. The log alone does
  not tell which: a reader must know whether the run is still alive.
- The log stops when the GPU analysis falls back to the CPU, when the pictures break the AU table's
  presentation order, when the table is refused, when a write fails, and when the run fails. The
  shots before that line keep their values. Only a broken presentation order can still move their
  pictures: a late picture then sorts before them. Such a run fails and writes no AU table.

**Final shots.** With `--light` the shots are the studio's, and each is final once it is measured. In
every other run the last frame of a shot is final when no later frame can move the cut behind it.
The cuts are the ones the whole-film detector chooses. That detector accepts candidates strongest
first, and an accepted cut blocks others closer than `--min-scene-length`. So candidates that close
together form a chain, and separate chains cannot affect each other. A chain is decided once none
of the next `--min-scene-length - 1` frames is a candidate. Whether a frame is one is known 12
frames later. With the default settings a lone cut is therefore final at the 23rd frame after it.

### PQ histogram dump

`hdr_analyzer_mvp --dump-pq-hist <PATH>` writes format `pqhist` version 1, read by
`tools/display_sim` (ROADMAP WS7.1). Writer `hdr_analyzer_mvp/src/pq_hist_dump.rs`, reader
`tools/display_sim/src/hist.rs`: a layout change bumps the version and changes both in the same PR.
Little-endian:

| Offset | Type | Field |
|-------:|------|-------|
| 0 | 6 bytes | magic `PQHIST` |
| 6 | u16 | version, 1 |
| 8 | u32 | header bytes, 64 |
| 12 | u32 | bins, 4096 |
| 16 | u32 | bytes per count, 4 |
| 20 | u32 | peak domain: 0 max-RGB, 1 luma |
| 24 | u32 | transfer: 0 PQ (also an untagged input), 1 HLG measured through the Profile 8.4 decode |
| 28 | u32 | sample rate (`--sample-rate`, at least 1) |
| 32 | u32 | downscale (the effective `--downscale`) |
| 36 | u32 | reserved, 0 |
| 40 | u64 | frame count; `u64::MAX` until the run finishes |
| 48 | u64 | leading skipped frames (the sidecar's `leading_skipped_frames`) |
| 56 | 8 bytes | reserved, 0 |
| 64 | frames × 4096 × u32 | one record per measured frame |

Record `i` is measured frame `i`, sidecar frame `i` and stream frame `i + leading skipped`. Bin `b`
counts the pixels whose peak-domain PQ value rounds to `b / 4095` (the f32 rounding both backends
share), before the histogram smoothing pass, which touches only the madVR histogram. A frame that
`--sample-rate` skips repeats the previous record. The header names no backend, so at
`--downscale 1` CPU and CUDA dumps of one input are byte-identical (`scripts/cuda-parity.sh`
checks it); above 1 the GPU strides the full frame and the CPU resizes it, so they differ. A
reader refuses the
unfinished frame count, any other header value and a file that is not exactly
`64 + frames × 16384` bytes long.

## HDR10+ peak mapping

For HDR10+ input, the selected peak source gives the peak of each hybrid piece. Under
`--hdr10plus-l1 hdr10plus`, `mkvdovi` forwards it to `dovi_tool generate --hdr10plus-peak-source`:

- `histogram`: default and recommended balanced baseline.
- `histogram99`: last HDR10+ histogram percentile (usually 99.98%). `--boost` selects it when you
  want a brighter alternative on purpose.
- `max-scl`: largest RGB MaxSCL component. More sensitive to channel highlights and outliers.
- `max-scl-luminance`: luminance calculated from MaxSCL components. Can look dimmer.

In the hybrid each piece takes the peak from the first frame of
the HDR10+ scene holding it, rounded to whole nits as `dovi_tool` does. Where that peak is missing,
0 (MaxSCL on Profile A sources), out of range, or not above the measured average after the 100-nit
floor, the piece takes the largest measured peak of its own frames and the fallback is reported.

Neutral L2 compatibility targets remain `100,600,1000`. They are not panel-calibration controls and
should not be replaced with a television's measured peak brightness. A Dolby Vision-capable display
applies its own display mapping.

For initial A/B testing, preserve the source and verify the output:

```bash
mkvdovi --keep-source --verify "input.mkv"
```

Use `--boost` only as an intentional alternative after comparing the default output.

### Outlier handling

When the selected HDR10+ source produces scene L1 peaks above three times the mastering-display peak,
`mkvdovi` warns and preserves the source metadata. Real sources can contain valid outliers, so peaks
are never silently clamped.

When ordinary `hdr10plus_tool extract` fails, `mkvdovi` retries it with `--skip-reorder` (the tool's
workaround for misauthored HEVC files; log `hdr10plus_tool_skip_reorder.log`). That metadata keeps the
bitstream order and is not reordered to display order. The default and `--hdr10plus-l1 hdr10plus` use
it with a warning; an explicit `--hdr10plus-l1 hybrid` refuses it before analysis, also on resume.

## CM v4.0 metadata

`mkvdovi` generates Content Mapping v4.0 metadata by default. HDR10+ inputs derive L1 from source
scenes and analyzer measurements (with `--hdr10plus-l1 hdr10plus`, from source scenes alone); HDR10/HLG inputs derive it from analyzer measurements.

```bash
# Default: CM v4.0 with auto-detected settings
mkvdovi "input.mkv"

# Set L11 content type
mkvdovi "input.mkv" --content-type movies
mkvdovi "input.mkv" --content-type sport

# Legacy CM v2.9
mkvdovi "input.mkv" --cm-version v29

# Override L9 source primaries (0=P3-D65, 1=BT.709, 2=BT.2020)
mkvdovi "input.mkv" --source-primaries 0
```

`--cm-version v29` writes a CM v2.9 RPU: L1, L5 and L6, no L2 and none of the CM v4.0 levels (L3,
L8, L9, L10, L11, L254). Before the 2026-10-15 fix it wrote a CM v4.0 RPU with `dovi_tool`'s default
L3, L9 (DCI-P3), L11 (cinema) and L254 and no L2. The table below describes the default CM v4.0
output.

### Metadata levels generated

| Level | Current output |
|-------|----------------|
| **L1** | HDR10/HLG: per-scene minimum, max-RGB mean, and maximum from the analyzer's L1 sidecar, after the `dovi_tool generate` clamps (minimum at most 12 codes, maximum at least 2081, average at least 819). HDR10+: union pieces with the HDR10+ peak and the measured minimum and average, same clamps as HDR10; with `--hdr10plus-l1 hdr10plus`, derived from source scenes (average at least 1229) |
| **L2** | Compatibility trims for 100/600/1000-nit targets, neutral except the saturation of the 100- and 600-nit targets under the default look (`--look`) |
| **L3** | HDR10 and HDR10+ with measured L1 (`--look auto` or `l3`): per shot, the measured L1 minus the clamped L1 the RPU writes, with the average raised to `max(avg, 595 + 0.51 × avg)`, each offset within -2048..2047. Neutral under `--look off` and for other inputs |
| **L5** | HDR10/HLG and the HDR10+ hybrid: offsets from the committed crop. Dolby Vision inputs: sampled source L5. Full-frame content: `dovi_tool` zero default |
| **L6** | Static mastering-display metadata and MaxCLL/MaxFALL, read with MediaInfo. HDR10/HLG and the HDR10+ hybrid: a MaxCLL or MaxFALL the source does not state (or states as 0) is taken from the analyzer's measurement (see below). Otherwise warned defaults when MediaInfo is absent or a field is missing |
| **L8** | HDR10 and HDR10+ with measured L1 under `--look auto` or a look file: per shot, trims for the 100-nit (index 1) and 600-nit (index 27) targets, power from a gamma lift and a saturation gain, both weighted by the shot's dark weight; every other field neutral. None under `--look l3` or `off` and for other inputs |
| **L9** | Mastering-display primaries, preferring MediaInfo mastering metadata over container primaries; warned BT.2020 fallback (also used when MediaInfo is absent) and CLI override |
| **L11** | Content type and reference mode (`movies` / `false` by default) |
| **L254** | Default CM v4.0 algorithm metadata added by `dovi_tool` |

Measured MaxCLL/MaxFALL: source-stated values always win, field by field. The sidecar's
`light_level` fills a missing field only when every frame was analyzed (`--analysis-quality fast`
skips frames and keeps the defaults). MaxCLL also needs full-resolution analysis
(`--analysis-quality accurate`, the default); at half resolution only MaxFALL is
taken, because a sampling stride can miss a small highlight. A filled value is adjusted so that
MaxFALL does not exceed MaxCLL; a source-stated value is never changed. A sidecar without the block
(older analyzer, `--peak-domain luma`, or `--pre-denoise median3`) keeps the defaults: delete the measurements to re-analyze.

The default look (`--look auto`, [LOOK.md](LOOK.md)) writes L3 and the L8 and L2 trims above for HDR10
and HDR10+ inputs with measured L1. It is a fixed formula chosen in a blinded comparison on one
title, not a colourist's grade. `--look l3` writes the L3 alone, and `--look off` keeps the neutral
L2 and L3 of earlier versions. Note that while `dovi_tool` 2.3.4
parses Level 253 extension metadata blocks, the `dolby_vision` crate (3.4.0) used in-process (for inspect
sampling and MEL/FEL classification) does not yet support L253 blocks; support will be updated when the crate releases it.

### HLG caveats

- Profile 8.4 playback support is narrower than 8.1. Devices without 8.4 support play the HLG base
  layer.
- HLG peaks default to max-RGB of the full 8.4 decode, like PQ; `--peak-domain luma` selects the
  luma curve alone. With the preset composer, neutral content reads about 2% higher in max-RGB than
  in luma, because the preset's chroma curves tint neutrals slightly blue (grey code 721: luma 2389,
  max-RGB 2439). The bt2100 composer decodes grey to equal R′G′B′ (code 721: 2378.6 on all three
  channels), so luma and max-RGB agree.
- The bt2100 composer is the default. Its decode is checked against libplacebo, but no Dolby Vision
  display has been tested with it yet; `--hlg-composer preset` is the fallback.
- The decode was checked against libplacebo's Dolby Vision renderer on lossless test patterns: for
  the preset, the luma curve within 3.2 twelve-bit PQ codes on a grey ramp over HLG codes 64–1008,
  and max-RGB within 0.59 codes on 52 flat colour patches; for bt2100, within 1.77 and 0.49 codes.
  CPU and CUDA give identical results (see
  [VALIDATION.md §8](VALIDATION.md#8-hlg-dolby-vision-84-decode-vs-libplacebo-2026-09-30)).
- With the preset, the brightest HLG codes decode above PQ 3079 in the 8.4 model: grey at nominal
  peak (10-bit 940) decodes to PQ 3155, and superwhite codes from 943 up reach PQ 4095. The bt2100
  composer decodes grey 940 to PQ 3078.7 and holds neutral superwhite at that level (1000 nits). The analyzer clamps luma and
  max-RGB to the RPU's declared range on purpose, so L1 never exceeds what the RPU declares.
  libplacebo's apparent plateau near 1000 nits for these codes is its display tone mapping (it clips
  to the L1 max_pq, or to source_max_pq 3079 when L1 is absent), not Dolby Vision decoder behaviour.
- HLG sources rarely carry mastering metadata, so the L6 mastering display usually falls back to
  1000 / 0.005 nits, which matches the 8.4 source range. MaxCLL and MaxFALL come from the
  analyzer's measurement of the 8.4 decode, capped at 1000 nits (the top of the range, PQ code
  3079, is 1000.9 nits and would round to 1001); only when that is
  unavailable do they fall back to 1000 / 400.
- Legacy temp directories from the removed HLG→PQ re-encode path (they contain `HLG_to_PQ.mkv`) are
  discarded, not resumed.

## Post-mux verification

Pass `--verify` to validate the generated file before cleanup:

```bash
mkvdovi --keep-source --verify "input.mkv"
```

For HDR10/HLG inputs with measurements, `mkvdovi` resolves `verifier` from `PATH`. It also extracts
the final RPU and validates structured `dovi_tool info --frame 0` JSON: Profile 8, ordered L1 values,
sane L6 metadata, the CM version `--cm-version` asked for (CM v4.0 metadata fails a v29 run, its
absence fails a v40 run), and required L9/L11/L254 blocks for CM v4.0. It fails when the RPU frame count
differs from the muxed video track's frame count or from the L1 sidecar, and warns when the output
and input video frame counts differ. It reads the output's Dolby Vision configuration record with
ffprobe and fails unless it shows Profile 8, a level, RPU and base layer present, no enhancement
layer, and compatibility ID 1 for PQ or 4 for HLG; a PQ output with another ID also gets a hint
that the source VUI probably lacks the PQ transfer tag. When ffprobe cannot run, or shows no record
(an older ffprobe does not read it from Matroska), the check is skipped with a warning. For an RPU that `mkvdovi` generated (every path except the
Profile 7 MEL passthrough), the RPU is parsed in-process, which also gives the frame count. Every
frame must then carry the expected source range: for 8.1 the mastering display range (not checked
when the mastering values are implausible and `dovi_tool` derives the range from L6, which the
conversion warns about), for 8.4 62/3079. Every frame of every measured scene must carry the measured L1 after the
generator's limits (minimum at most 12 codes, maximum at least 2081, average at least 819 and below
the maximum); any other difference fails. The output reports how many scenes those limits changed
per field and by how much (one line per scene with `--verbose`). It also notes scenes whose L1 max
lies above `source_max_pq`. HDR10+ output from the hybrid is compared with the
hybrid pieces. HDR10+ output from the metadata path and `--legacy-madvr-l1` output are not compared with
the measurements, because their L1 does not come from them. For a CM v4.0 RPU from the measured
shots of an HDR10 or HDR10+ input, every frame must carry the look its shot was planned with: the
L3, exactly the planned L8, the planned L2 at 100 and 600 nits and neutral L2 elsewhere; without a
look (`--look off`), no L8 and a neutral L3 and L2. On every frame, generated or passed
through, it fails two L8 blocks or two L10 blocks for the same target display, and an L8 target that
is neither a preset display (24 and 25 included) nor an L10 block of the same frame; an RPU the
`dolby_vision` parser cannot read (an L253 block, for example) skips this check with a warning. For HLG output it also
fails when no measurements are available or the L1 sidecar does not load, and it checks that every
RPU frame carries the composer the sidecar names (`dovi84-v3` = preset,
`dovi84-bt2100-v1-spec420` = bt2100), so a measurement is never paired with an RPU of another composer. Missing source L6 fields or
L9 primaries are reported when warned fallbacks are used.

## Playback troubleshooting

- Start with a television's Dolby Vision Cinema/reference picture mode; brighter home modes can raise
  blacks and are a poor diagnostic baseline.
- Ensure the playback device and HDMI input are configured for Dolby Vision and the required enhanced
  color/deep-color mode.
- Preserve the source with `--keep-source` while comparing changes; source deletion remains the
  successful-conversion default.
