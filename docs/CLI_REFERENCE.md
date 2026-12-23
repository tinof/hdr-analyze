# CLI Reference

Complete command-line reference for the three HDR-Analyze binaries. For a quick start, see the
[README](../README.md). For HDR10+ peak mapping and Dolby Vision metadata details, see
[FORMAT_COMPATIBILITY.md](FORMAT_COMPATIBILITY.md).

All defaults below are taken directly from `--help`; run `<binary> --help` to confirm for your build.

---

## `hdr_analyzer_mvp`

Analyzes an HDR10/HLG video and writes a madVR-compatible `.bin` measurement file plus an
analyzer-owned `<output>.l1.json` sidecar containing explicit full-precision-derived L1 statistics and
provenance (sidecar version 9, or 10 with [`--light`](#light-measurement):
analyzer version, input identity, sampling settings, full-resolution
crop, `analysis.luminance_mapping`, the stream frame count with the leading pictures no decoder
outputs, `source.stream_frames` / `source.leading_skipped_frames`, the per-frame peak
`frames.max_pq_12bit`, the applied `peak_source`, and for PQ input each frame's and scene's mean
light level in nits). Inputs tagged with a non-HDR
transfer are refused.

```bash
hdr_analyzer_mvp -i "video.mkv" -o "measurements.bin"
# positional input also works; output auto-generated from input name if -o omitted:
hdr_analyzer_mvp "video.mkv"
```

### Core options

| Flag | Default | Description |
|------|---------|-------------|
| `-i, --input <PATH>` | none | Input video file (flag-based alternative to the positional arg) |
| `-o, --output <PATH>` | auto | Output `.bin` path; auto-generated from input name if omitted |
| `--madvr-version <5\|6>` | `5` | madVR measurement file version to write |
| `--hwaccel <TYPE>` | none | GPU hint: `cuda`, `vaapi`, `videotoolbox` (see [Hardware acceleration](#hardware-acceleration)) |
| `--require-gpu` | off | With `--hwaccel cuda`: every fallback to software decode or CPU analysis becomes an error, and no measurements are written. This includes a stream that NVDEC cannot decode, also with `--au-table-only`. Refused without `--hwaccel cuda`, and with `--pre-denoise median3`, which is CPU-only |
| `--downscale <1\|2\|4>` | `1` | Downscale internal analysis resolution for speed (1=full, 2=half, 4=quarter) |
| `--sample-rate <N>` | `1` | Analyze every Nth frame. Skipped frames inherit the previous frame's measurements. High performance impact |
| `--crop-probes <N>` | `7` | Seek-based active-area probes across the middle 70% of the input; `0` uses hardened in-stream fallback detection |
| `--no-crop` | off | Disable crop probing/detection and analyze the full frame |
| `--au-table` | off | Also write `<output>.au.json`: every video packet in decode order (pts, size, CRC-32 of IRAP pictures), the source and track identity and the sidecar's SHA-256, for the playback manifest ([`PLAYBACK_MANIFEST.md`](PLAYBACK_MANIFEST.md)). Matroska with one HEVC video track. Laced video, a packet without a pts and two video packets with one pts are refused after the `.bin` and the sidecar are written (exit status 1) |
| `--au-table-only` | off | Write only the AU table: decode every frame for the presentation-order check, measure nothing, write no `.bin` and no sidecar (`sidecar_sha256` is null) |
| `--read-url <URL>` | none | Read the bytes from a loopback address (see [below](#reading-a-file-that-is-still-arriving)) |
| `--live-log <PATH>` | none | Write each shot as soon as it is final, as JSON lines ([format](FORMAT_COMPATIBILITY.md#live-log)). Needs `--au-table` |
| `--light` | off | Measure a Dolby Vision file that a studio graded from a fraction of its pictures ([Light measurement](#light-measurement)). Writes the sidecar (version 10) and `<output>.au.json`, and no `.bin` |

#### Reading a file that is still arriving

```bash
hdr_analyzer_mvp film.mkv -o film.bin --au-table \
  --read-url http://127.0.0.1:8099/film.mkv --live-log film.live.jsonl
```

With `--read-url` a local server supplies the bytes, so the analysis can start before the download
ends. The input path still names the file. Its name, its size and the hashes of its first and last
MiB come from the path, so the file must already have its full size, and those two MiB must be
there. The `.bin`, the sidecar and the AU table are the same as without the flag.

- The address is `http://127.0.0.1:PORT/...`, `http://localhost:PORT/...` or `http://[::1]:PORT/...`.
  Any other address is refused. Messages show only its host and port.
- The server answers `Range: bytes=N-` with status 206 and the rest of the file. Its `Content-Range`
  must name exactly that range and the file's full size. A chunked response is refused. The server
  holds a read back until the bytes are there. The analyzer sets no time limit.
- The file must be Matroska. Anything else is refused, because a playlist under the film's name
  could make FFmpeg open other addresses.
- The first-frame check, the crop probes and the main pass each have connections of their own.
- Any read that fails ends the run with exit status 1. No measurements are written.

`--live-log` is refused with two options that change shots after the last frame. One is
`--sample-rate` above 1. The other is a histogram peak while the histogram smoothing pass runs:
`--peak-source histogram99` or `histogram999`. `--peak-domain luma` uses `histogram99` by default,
except with the conservative profile. A log path that names the input or another file of the run is
refused too. If the log cannot be created, the run ends before the analysis. After that the log never
changes or fails the run. If it has to stop early, its last line says why.

#### Light measurement

`--light` reads the studio's shots and per-frame brightness from the CM v2.9 metadata, decodes the
keyframes, and decodes a shot in full only when it is not known well enough. That is:

- a shot without a keyframe;
- a shot whose keyframes leave the lift of the look uncertain by more than 20 PQ codes;
- a shot that the studio's metadata puts far from its keyframes: by more than 40 codes on average,
  or by more than 150 codes at its brightest or darkest picture;
- a shot inside which the studio's L1 changes, as when a studio blends its values into the next shot;
- every shot until 20 keyframes of the file are read.

Of the other shots it also decodes the middle picture, whose light level the look reads: in every shot
whose nearest keyframe has a mean between 1 and 100 nits, and in one whose L4 changes much up to there.

`--light` measures one pixel of every 2x2 block, and which one changes from block to block. It runs
on the CPU. `--analysis-threads` sets the number of decode threads (default: all cores but one), and
the files are the same for every thread count.

It needs Matroska with one HEVC video track in 10-bit 4:2:0 PQ (an untagged track is read as PQ).
Every picture needs a CM v2.9 RPU with L1 and L4, and the timestamps must provably follow the
picture order. Anything else is refused with exit status 1 and one line with the reason, and no file
is written. Examples are CM v4.0 metadata, Profile 5, HLG, an L1 that changes inside so many shots
that a tenth of the film would need a full decode, spliced streams, or an active area that the crop
probes do not find. The line also says when a full measurement without `--light` still works. A
damaged film, with a picture missing that others refer to, is refused with FFmpeg 8. FFmpeg 7.1 and
older fill such a gap with grey and do not say so; `--light` then measures what a full measurement
would.

A `.bin` at the output path stops the run before it changes anything, because its readers would take
the two for one measurement. So does an option that `--light` does not take, or an input that has
the name of one of the output files. After
these checks the run removes the sidecar and the AU table of an earlier run at that path. A film
that is then refused, or a run that fails, leaves neither file.

`--light` cannot be combined with `--hwaccel`, `--require-gpu`, `--downscale` or `--sample-rate`
above 1, `--no-crop`, `--crop-probes 0`, `--pre-denoise median3`, `--peak-domain luma`,
`--peak-source`, a `--peak-estimator` other than `max`, `--transfer hlg`, `--au-table-only`,
`--dump-frame-stats` or `--dump-pq-hist`. The scene, histogram and
optimizer options have no effect. `--help` names the capability `light-measurement-v1`. Only
`mkvdovi manifest --light` and the look advisor read its sidecar; every other reader refuses it
([FORMAT_COMPATIBILITY.md](FORMAT_COMPATIBILITY.md#l1-measurement-sidecar)).

### Scene detection

| Flag | Default | Description |
|------|---------|-------------|
| `--scene-threshold <float>` | `3.0` | Smallest histogram distance (0–200) that can be a scene cut. A cut must also stand out from the local frame-to-frame level, so grainy sources do not need a higher value |
| `--scene-metric <hist\|hybrid>` | `hist` | `hist` = histogram distance; `hybrid` is a prototype that currently falls back to the same histogram metric |
| `--min-scene-length <frames>` | `12` | Minimum scene length. Of two cuts closer than N frames the stronger one is kept |
| `--scene-smoothing <frames>` | – | Ignored (hidden). Accepted so older command lines keep working |

### Optimizer

| Flag | Default | Description |
|------|---------|-------------|
| `--disable-optimizer` | off | Disable dynamic `target_nits` generation (enabled by default) |
| `--optimizer-profile <conservative\|balanced\|aggressive>` | `balanced` | Optimizer behavior preset |
| `--target-peak-nits <nits>` | computed MaxCLL | Override `header.target_peak_nits` (v6 only) |
| `--target-smoother <off\|ema>` | `ema` | `target_nits` smoother type |
| `--smoother-bidirectional` | on (always) | Forward+backward EMA smoothing when `--target-smoother ema`. The flag defaults to true and has no off form, so it currently cannot be disabled |
| `--smoother-alpha <0.0-1.0>` | `0.2` | EMA alpha for `target_nits` smoothing (lower = more smoothing) |

### Noise robustness

| Flag | Default | Description |
|------|---------|-------------|
| `--peak-domain <max-rgb\|luma>` | `max-rgb` | Domain used for direct peak measurement. For HLG, `max-rgb` uses the full Dolby Vision 8.4 decode and `luma` the 8.4 luma curve alone |
| `--peak-source <max\|histogram99\|histogram999>` | `max` in max-RGB domain; in luma, `histogram99` (balanced/aggressive) or `max` (conservative) | Per-frame peak brightness source. Applied by the histogram smoothing pass, so it has no effect with `--hist-bin-ema-beta 0` and `--hist-temporal-median 0` |
| `--peak-estimator <max\|percentile\|robust\|st2094-10>` | `max` | Estimator applied in the direct peak domain: raw maximum, fine-histogram percentile, the raw maximum less the part of the upper tail that the measured grain explains, or the SMPTE ST 2094-10 reduced pixel set (§6.1.2: the highest max-RGB of non-overlapping 2×2 block means in linear light, anchored at the crop's top-left; opt-in, PQ input with `--peak-domain max-rgb` and `--downscale 1` only, anything else is refused) |
| `--peak-percentile <0-100>` | `99.99` | Fine 4096-bin percentile used by `--peak-estimator percentile` |
| `--header-peak-source <max\|histogram99\|histogram999>` | none | MaxCLL source for the header only; per-frame peaks still use `--peak-source` |
| `--hist-bin-ema-beta <0.0-1.0>` | `0.1` | EMA smoothing for histogram bins and the `.bin` frame average (lower = more smoothing, 0 = disabled). Does not affect the L1 sidecar averages. |
| `--hist-temporal-median <N>` | `0` | Temporal median filter window in frames (3 = good for aggressive smoothing) |
| `--pre-denoise <off\|median3>` | `off` | Pre-analysis Y-plane denoising: `median3` (3x3 luma median, CPU only, good for grain) or `off` |
| `--min-percentile <0-100>` | `0.1` | Lower percentile used for the noise-rejected active-area minimum, in percent; `0` selects the absolute minimum |

- `max`: direct max from `--peak-domain` (most responsive to noise). For PQ, `max-rgb` decodes
  limited-range BT.2020 NCL and takes the maximum R′/G′/B′ PQ signal; `luma` retains the legacy Y′ peak.
  For HLG, `max-rgb` takes the maximum R′/G′/B′ of the 8.4 decode (see [HLG](#hlg)).
- `histogram99`: 99th percentile (recommended, reduces noise impact).
- `histogram999`: 99.9th percentile (most conservative).

`--peak-source` selects the existing madVR/Y-histogram path; `--peak-estimator` controls how the
direct max-RGB or luma peak itself is measured. Robust mode measures PQ-domain grain (sigma) from
cross-chroma-quad differences. It then describes the pixels at the top of the frame's PQ histogram
by a centre and a width, and takes the grain variance out of that width: a top as narrow as the
grain reads its centre, and a top much wider than the grain is nearly kept. The correction is
limited to 5.2 sigma. A flat top (several pixels on the brightest value) is kept. A small group
of pixels above a clear gap is kept exactly when it has a single value, and reads its mean when
it is no wider than sigma ([TECHNICAL_REFERENCE.md §2.4](TECHNICAL_REFERENCE.md)).

Robust mode stays opt-in, and its limits are measured, not solved:

- Highlights. Flat highlights of 2x2 pixels and more and one- to three-frame flashes far above
  the picture are kept. A flat highlight of fewer than about 5 pixels (about 17 on a 10-bit code
  grid at sigma 19) is kept only when a gap separates it from the grain; one to three pixels,
  or a few pixels that carry grain, within a few sigma of the highest grain pixel are corrected
  as grain and read up to 5.2 sigma low.
- Grain. On three clean/grain pairs the per-frame bias against the clean twin falls by 77%,
  59% and 39% (+102.7 → +23.4, +41.0 → +17.0, +83.3 → +50.5 codes), and the mean absolute
  error by 44%, 55% and 17%; up to 27% of the frames then read more than 10 codes below the
  clean twin.
- Clean content is lowered by 3 to 21 codes per frame on average (single frames by up to 332),
  because the sigma measurement cannot tell sensor noise and fine texture from grain.
- Frame-to-frame variation inside shots is about 10% higher than with `max`.
- Use it with `--downscale 1`; with 2 or 4 the analyzer prints a warning.

Histogram percentiles and APL remain Y-based in both domains, preserving madVR histogram semantics.
An explicit histogram peak source therefore opts out of max-RGB peak selection.

The analyzer computes the average directly from active-area pixels rather than reconstructing it
from 256 histogram bins. The JSON sidecar records per-frame robust minimum, Y-luma mean, and
max-RGB mean as 12-bit PQ codes, plus scene aggregates and the crop/denoise settings. Neither
average domain nor the spatially noise-rejected minimum is temporally smoothed in the sidecar; the
configured EMA/temporal smoothing applies to the histograms and the `.bin` frame average only. `mkvdovi` passes each scene's minimum from
the sidecar to `dovi_tool generate` as the L1 `min_pq`; the generator writes at most 12 codes, so a
higher measured minimum is stored as 12. The per-frame values stay in the sidecar for
validation.

### HLG

HLG (ARIB STD-B67) input is detected from the stream and needs no flag. It is mapped to PQ through
the Dolby Vision Profile 8.4 decode of the composer selected with `--hlg-composer`, clamped to the
8.4 source range (PQ codes 62–3079, about 0–1000 nits), on both the CPU and CUDA paths
(bit-identical). The composer must be the one the RPU carries; `mkvdovi` passes the matching value.
Luma statistics use the 8.4 luma reshaping curve. Max-RGB (the default peak domain, and the max-RGB
mean) reconstructs each pixel through the luma curve, the two chroma MMR curves and the RPU's
YCbCr-to-RGB matrix, then takes max(R′, G′, B′). The chroma curves run at chroma resolution on
down-sampled luma (ETSI GS CCM 001 §5.4.2.3.3, in `code / 1023` float), and the composed chroma
is upsampled bilinearly at the stream's chroma location (left or top-left; other locations warn
and use left). With the `preset` composer, neutral
content reads about 2% higher in max-RGB than in luma, because the preset's chroma curves tint
neutrals slightly blue. The `bt2100` composer keeps neutrals neutral, so luma and max-RGB agree on
grey. `--peak-domain luma` restores the luma-only peak. The sidecar records the composer as
`analysis.luminance_mapping`: `"dovi84-v3"` (preset) or `"dovi84-bt2100-v1-spec420"` (bt2100), and
`--help` names both, because `mkvdovi` looks for them there. `mkvdovi` re-analyzes a sidecar of the
other composer, the pre-spec 4:2:0 names `"dovi84-v2"` and `"dovi84-bt2100-v1"`, and older
luma-only `"dovi84-v1"` sidecars. The former
`--hlg-peak-nits` flag was removed: the 8.4 RPU fixes the mapping.

Samples are assumed to be limited range with BT.2020 non-constant-luminance coefficients. A stream
tagged full range or with another matrix (BT.2020 constant luminance included) is analyzed with a
warning; `mkvdovi` refuses such HLG input (see [HLG input](#hlg-input)).

| Flag | Default | Description |
|------|---------|-------------|
| `--transfer <auto\|pq\|hlg>` | `auto` | Transfer to analyze with. `auto` uses the stream tag, or the first decoded frame's tag when that is PQ/HLG (catches HLG signalled via the alternative-transfer SEI). `hlg`/`pq` force it; `mkvdovi` passes `--transfer hlg` for inputs it classified as HLG, because some FFmpeg versions drop an HLG tag held only in the MKV colour element |
| `--hlg-composer <bt2100\|preset>` | `bt2100` | Profile 8.4 composer HLG is measured through. `preset`: the `dolby_vision` crate's `Profile84` preset, which `dovi_tool generate` writes. `bt2100` (default): fitted to the BT.2100 / BT.2408 1000-nit HLG-to-PQ conversion, neutrals kept neutral ([HLG_COMPOSER.md](HLG_COMPOSER.md)). Accepted and ignored for PQ input |

### Performance & diagnostics

| Flag | Default | Description |
|------|---------|-------------|
| `--analysis-threads <N>` | logical cores | Override Rayon worker count for histogram analysis. With `--light`: the number of decode threads (default: all cores but one) |
| `--profile-performance` | off | Print per-stage throughput (decode vs. analysis) when finished |
| `--dump-frame-stats <PATH>` | none | Write sample-rate-aligned CSV with selected/raw/percentile/robust peaks, sigma, correction, effective-tail count, and the scene-detection series (`scene_diff`, `scene_score`, `scene_baseline`, `scene_start`), then the frame's unrounded max-RGB average (`avg_max_rgb_pq`), then the `st2094-10` reduced-set maximum and its §6.1.3 minimum (`reduced_max_pq`, `reduced_min_pq`; 0 with another estimator). `HDR_ANALYZER_DUMP_MAX_RGB=<dir>` also writes every analyzed pixel's max-RGB value (`frame_<n>_x<x>_y<y>_w<w>_h<h>.f32`, little-endian f32 over the crop; on CUDA only with `--downscale 1`) for `scripts/validate_hlg_chroma_siting.sh` |
| `--dump-pq-hist <PATH>` | none | Write every measured frame's 4096-bin PQ histogram of the peak domain (pixel counts before any smoothing; `pqhist` v1, 64 header bytes plus 16 KiB per frame, about 2.8 GB for a two-hour film) for `tools/display_sim`. Frames that `--sample-rate` skips repeat the previous record. At `--downscale 1` CPU and CUDA write the same bytes; above 1 the backends sample differently. A path that names the input, the `.bin`, the sidecar, the AU table or the `--dump-frame-stats` CSV is refused before anything is written; cannot be combined with `--au-table-only`. Schema: [FORMAT_COMPATIBILITY.md](FORMAT_COMPATIBILITY.md#pq-histogram-dump) |

### Notes for v6 output

- v6 adds per-gamut peaks (`peak_pq_dcip3`, `peak_pq_709`) and a `target_peak_nits` header on top of v5.
- The per-gamut peaks are currently **approximated** from BT.2020 (`peak_pq_2020`) using 99% and 95%
  factors. They are a **madVR measurement-file** feature and are **not consumed by the Dolby Vision
  conversion**: `mkvdovi` writes v5, and `dovi_tool` builds L1 from the BT.2020 peak + histogram. The
  approximation therefore affects only a standalone v6 `.bin` used directly by madVR, not DV output.
- Accurate per-gamut peaks are not planned: the owner dropped that roadmap step (WS1.4,
  2026-11-01). v6 output keeps the approximations above.

### Examples

```bash
# v6 file with explicit target peak
hdr_analyzer_mvp -i "video.mkv" -o "out_v6.bin" --madvr-version 6 --target-peak-nits 1000

# Aggressive smoothing for very noisy / grainy content
hdr_analyzer_mvp -i "grainy.mkv" -o "out.bin" \
  --hist-bin-ema-beta 0.05 --hist-temporal-median 3 --pre-denoise median3

# Opt into the max-RGB grain estimator and capture its per-frame decisions
hdr_analyzer_mvp -i "grainy.mkv" -o "robust.bin" \
  --peak-source max --peak-estimator robust --dump-frame-stats frame_stats.csv

# Select a fine-histogram direct peak instead
hdr_analyzer_mvp -i "grainy.mkv" -o "p9999.bin" \
  --peak-source max --peak-estimator percentile --peak-percentile 99.99

# Disable histogram smoothing for clean content
hdr_analyzer_mvp -i "clean.mkv" -o "out.bin" --hist-bin-ema-beta 0

# Use the absolute active-area minimum instead of the default noise-rejected P0.1
hdr_analyzer_mvp -i "clean.mkv" -o "out.bin" --min-percentile 0

# Conservative profile with direct max (most responsive)
hdr_analyzer_mvp -i "video.mkv" -o "out.bin" --optimizer-profile conservative --peak-source max

# Retain the legacy direct Y-luma peak for PQ input
hdr_analyzer_mvp -i "video.mkv" -o "out.bin" --peak-source max --peak-domain luma

# HLG source: max-RGB of the Dolby Vision 8.4 decode (no extra flag)
hdr_analyzer_mvp -i "hlg.mkv" -o "out.bin"

# Disable seek-based probing and use the first usable in-stream crop
hdr_analyzer_mvp -i "video.mkv" -o "out.bin" --crop-probes 0

# Disable crop detection entirely (full-frame diagnostics)
hdr_analyzer_mvp -i "video.mkv" -o "out.bin" --no-crop

# Via cargo
cargo run -p hdr_analyzer_mvp --release -- -i "video.mkv" -o "out.bin" --downscale 2
```

---

## `mkvdovi`

Orchestrates the full HDR10/HDR10+/Profile 7 MEL → Dolby Vision Profile 8.1 and HLG → Profile 8.4 (CM v4.0) conversion. The video
stream is always copied; `mkvdovi` never encodes video. Profile 7 FEL input is refused (see [FEL_PLAN.md](FEL_PLAN.md)). Internally
calls `ffmpeg`, `mkvmerge`, `dovi_tool`, `mediainfo` or `ffprobe`, and (for HDR10+) `hdr10plus_tool`; these must be installed separately. `hdr_analyzer_mvp` ships with it
(see [README Prerequisites](../README.md#prerequisites)).

```bash
mkvdovi                 # process all .mkv files recursively from the current directory
mkvdovi "input.mkv"     # process a specific file
```

### General

| Flag | Default | Description |
|------|---------|-------------|
| `[INPUT]...` | cwd `*.mkv` | One or more input files; recurses cwd if omitted |
| `--keep-source` | off | Keep a non-DV source (DV inputs and `--mdfix` runs are always kept by default) |
| `--mdfix` | off | Rebuild Profile 7 MEL/Profile 8.1 RPU metadata from fresh base-layer measurements; writes `*.mdfix.DV.mkv`. Profile 8.4 (HLG base layer) and Profile 7 FEL inputs are refused. Prints which authored levels of the source RPU it replaces or drops |
| `--no-resume` | off | Discard a leftover temp directory and re-run from scratch (by default an interrupted run **resumes**, reusing completed steps, when the temp dir was created for the same input, mkvdovi version, and settings; a temp dir left by an older mkvdovi, with no fingerprint, resumes with a warning, or is discarded when a non-preset `--hlg-composer` is selected) |
| `--stall-timeout <SECS>` | `300` | Warn if the current step stops making progress for this long: its output file stops growing, or the in-process RPU injection reads no byte (`0` disables). This tells a stalled tool apart from merely slow storage |
| `--verify` | off | After muxing, validate the result: the Dolby Vision configuration record (Profile 8, compatibility ID 1 for PQ or 4 for HLG; skipped with a warning when ffprobe cannot read it), RPU structure, the L8 and L10 blocks of every frame (no duplicate target, every L8 target a preset or an L10 block of the frame), and RPU frame count against the muxed video track and the L1 sidecar. For a generated CM v4.0 RPU of an HDR10 or HDR10+ input it checks every frame's L3, L8 and L2 against the planned look, or that a file without a look carries no L8 and a neutral L3 and L2. For HLG output it fails when the measurements are missing or the sidecar does not load, and checks that every RPU frame carries the composer the sidecar names (see [FORMAT_COMPATIBILITY.md](FORMAT_COMPATIBILITY.md#post-mux-verification)) |
| `-v, --verbose` | off | Show raw command output (debugging) |
| `-q, --quiet` | off | Minimal output (errors and final result only; with `--require-measurements` also warnings) |
| `--drop-chapters` | off | Drop chapters in the output (kept by default) |
| `--drop-tags` | off | Drop global tags in the output (kept by default) |

### Analysis & quality

| Flag | Default | Description |
|------|---------|-------------|
| `--analysis-quality <auto\|fast\|balanced\|accurate>` | `auto` | Analyzer sampling: `auto` = `accurate` on every host; fast = half-res/every 3rd frame, balanced = half-res/every frame, accurate = full-res/every frame. Only `accurate` gives identical output on CPU and CUDA; with GPU analysis all presets run at the same speed, so an explicit `balanced`/`fast` there is warned about. Under `accurate`, existing measurements analyzed more coarsely are re-analyzed |
| `--optimizer-profile <conservative\|balanced\|aggressive>` | `conservative` | Optimizer profile passed to the `hdr_analyzer_mvp` pass (affects the madVR `.bin`, not the RPU's L1 unless `--legacy-madvr-l1` is set) |
| `--legacy-madvr-l1` | off | Compatibility escape: build L1 from the madVR `.bin` with `dovi_tool --use-custom-targets` (optimizer targets as L1 max, placeholder avg) instead of the measured sidecar. Existing measurements are then reused without sidecar validation. Not available for HLG input (the file is refused) |
| `--peak-estimator <max\|st2094-10\|percentile>` | `max` | L1 peak estimator of a fresh analysis, passed to `hdr_analyzer_mvp --peak-estimator` (ROADMAP WS1.7, opt-in). `st2094-10` is the ST 2094-10 reduced pixel set; `percentile` is the 99.99th percentile of max-RGB pixels. Refused before any temp work: `st2094-10` on HLG input, with `--analysis-quality balanced` or `fast`, or with an analyzer whose `--help` does not name it. `--hdr10plus-l1 hybrid` accepts only `max`; the default HDR10+ mode uses the metadata with a notice. Measurements taken with another estimator are re-analyzed. A fresh sidecar that names another estimator is refused. `mkvdovi manifest` does not take the flag |
| `--hlg-composer <bt2100\|preset>` | `bt2100` | Profile 8.4 composer written into the RPU of HLG inputs, and measured through. `bt2100` (default) is fitted to the BT.2100 / BT.2408 1000-nit conversion: mkvdovi replaces the composer on every RPU frame. `preset` keeps the RPU exactly as `dovi_tool generate` writes it; use it if a display renders bt2100 output wrongly. A playback test on an LG OLED C9 confirmed that the display applies the composer; other devices are untested. When analysis runs, mkvdovi passes the composer to the analyzer, and refuses the file before analysis when the analyzer's `--help` does not name the selected composer's luminance mapping (`dovi84-v3` for `preset`, `dovi84-bt2100-v1-spec420` for `bt2100`); such an analyzer predates the spec 4:2:0 decode and must be updated. Ignored for non-HLG input. See [HLG_COMPOSER.md](HLG_COMPOSER.md) |
| `--hwaccel <auto\|none\|cuda>` | `auto` | Hardware acceleration: `auto` detects an NVIDIA GPU at startup (CUDA when found, CPU otherwise); it selects GPU decode and analysis in the spawned analyzer (HDR10, HDR10+ unless `--hdr10plus-l1 hdr10plus`, HLG and `--mdfix`) and nothing else |
| `--require-gpu` | off | Fail instead of measuring on the CPU: no GPU found, an analyzer that does not know the flag, or an analysis or decode that leaves the GPU ends the run, and no measurements are written. Existing measurements are still reused, whichever device made them. Also on `mkvdovi manifest` |
| `--require-measurements` | off | Convert only with usable measurements already beside the input (`<stem>_measurements.bin` and its `.l1.json`). Otherwise the run names the reason and stops without analyzing; the exit status is 66 when that is the only kind of failure. `--mdfix` then reuses measurements too. The measurements decide whether the HDR10+ hybrid and the look apply, so this host needs no analyzer (except with `--require-gpu`). A refusal leaves no temp directory of its own behind. Not with `--legacy-madvr-l1` |
| `--measure-only` | off | Measure as the conversion would, write `<stem>_measurements.bin` and its `.l1.json` beside the input, and stop. The source is kept and no output is written. Pass the options of the later conversion, because they decide what is measured. It measures even when a converted file exists. With `--require-measurements` it only checks whether a conversion would have to analyze, and stops at an existing output as the conversion would. Not with `--legacy-madvr-l1` |
| `--dovi-input <auto\|raw\|mkv>` | `auto` | Feed mode to `dovi_tool` for remove/convert/demux: `auto` passes the MKV directly when `dovi_tool` is 2.3.4+ (skipping a full-size HEVC extraction), falling back to extraction with a warning when `dovi_tool` fails or its output's access units differ from the source's video frames (also when either count cannot be read); `raw` forces extraction; `mkv` forces direct MKV input |
| `--dovi-inject <internal\|external>` | `internal` | How the RPU is written into the base layer. `internal` writes it inside mkvdovi, byte for byte as `dovi_tool inject-rpu` 2.3.4 does, reading ffmpeg's raw HEVC through a pipe twice, so the full-size `BL.hevc` is never written; a measured RPU whose length differs from the video is refused before anything is written. `external` is the previous path, kept for one release: ffmpeg extracts `BL.hevc` and `dovi_tool inject-rpu` writes the RPU. An `RPU.bin` the internal path cannot read falls back to `external` with a warning |

### HDR10+ peak mapping

| Flag | Default | Description |
|------|---------|-------------|
| `--peak-source <histogram\|histogram99\|max-scl\|max-scl-luminance>` | `histogram` | Maps to `dovi_tool generate --hdr10plus-peak-source`; also the HDR10+ peak of the hybrid L1 |
| `--hdr10plus-l1 <hdr10plus\|hybrid>` | hybrid, with fallback | L1 for HDR10+ input. `hybrid` also runs the analyzer: scenes = union of HDR10+ starts and analyzer cuts, HDR10+ peak (reported fallback to the measured peak of the piece's own frames), measured average, minimum and L5. `hdr10plus` takes L1 from the HDR10+ metadata alone, with no analysis. Without the flag, a file that cannot take the hybrid uses `hdr10plus` with a warning: `--analysis-quality fast`, `--legacy-madvr-l1`, an analyzer that is missing or whose `--help` does not name `l1-sidecar-frame-peak` (it writes sidecars older than version 6), a malformed HDR10+ scene list, a failed analysis, an unusable sidecar, or an HDR10+ frame count other than the stream's. An explicit `--hdr10plus-l1 hybrid` refuses those files instead (`--legacy-madvr-l1` at startup, the others per file); it refuses the analyzer before analysis, and only when analysis has to run. mkvdovi counts the frames that carry their own HDR10+ payload (`hdr10plus_tool` gives a frame without one the previous frame's): partial coverage warns with the counts, and an explicit `--hdr10plus-l1 hybrid` refuses it before analysis. When `hdr10plus_tool extract` fails and its `--skip-reorder` retry produces the metadata, the default and `hdr10plus` use it with a warning, and an explicit `--hdr10plus-l1 hybrid` refuses it before analysis. When the count fails next to extracted metadata (an SEI NAL unit over 256 KiB, a malformed stream), the default and `hdr10plus` warn and an explicit `--hdr10plus-l1 hybrid` refuses the file before analysis. When `hdr10plus_tool` extracts nothing from a stream with payloads, the default and `hdr10plus` warn with the counts and fall back to HDR10 analysis; an explicit `--hdr10plus-l1 hybrid` refuses the file, as it does when `hdr10plus_tool` extracts nothing and the count fails |
| `-b, --boost` | off | Brighter preset; switches another selected `--peak-source` to `histogram99` |
| `--boost-experimental` | off | Asks `hdr_analyzer_mvp` to use a more aggressive optimizer profile |

See [FORMAT_COMPATIBILITY.md](FORMAT_COMPATIBILITY.md#hdr10-peak-mapping) for guidance on each source.

### Dolby Vision metadata (CM v4.0)

| Flag | Default | Description |
|------|---------|-------------|
| `--cm-version <v29\|v40>` | `v40` | Content Mapping version. `v29` writes a CM v2.9 RPU: L1, L5 and L6, no L2 and no CM v4.0 levels (L3, L9, L11, L254); `--verify` checks the version |
| `--content-type <default\|movies\|game\|sport\|user-generated-content>` | `movies` | L11 content type (`cinema`/`film` alias `movies`, `gaming` aliases `game`) |
| `--reference-mode <true\|false>` | `false` | L11 reference mode (critical/studio viewing) |
| `--source-primaries <0\|1\|2>` | auto | L9 source primaries: `0=P3-D65, 1=BT.709, 2=BT.2020` (auto-detected from MediaInfo if unset) |
| `--trim-targets <csv>` | `100,600,1000` | Nits values for the DV L2 trim pass (neutral compatibility trims, not a panel calibration; the look sets the saturation of the 100- and 600-nit L2) |
| `--look <auto\|l3\|off\|FILE>` | `auto` | The look of a generated Profile 8.1 CM v4.0 RPU, for HDR10 and HDR10+ inputs ([LOOK.md](LOOK.md)). `auto`: every shot gets an L3 that carries the measured L1 past the generator's limits, with the average raised to `max(avg, 595 + 0.51 × avg)`, plus L8 trims for the 100-nit (index 1) and 600-nit (index 27) targets with their saturation in the same target's L2; the dark weight of each shot (from its middle frame's light level, a median over seven shots) lifts the mid-tones of dark scenes. `l3`: the L3 alone. `off`: a neutral L3 and no trims, the RPU earlier versions wrote. `FILE`: a look file (JSON, version 1) with the controls of `auto`; a missing or unusable file stops the run before any work (exit 1). `auto` and a look file need the analyzer's light levels (L1 sidecar v9, `--help` capability `l1-sidecar-luminance`): measurements without them are re-analyzed; an analyzer without them turns the default into `l3` with a warning and refuses an explicit look before any temp work. The default is off under `--cm-version v29` and `--legacy-madvr-l1`; an explicit look with either is refused at startup. A graded look adds L2 targets at 100 and 600 nits, and more than 8 distinct L2 targets with `--trim-targets` turn the default into `l3` with a warning and refuse an explicit look. HLG, Dolby Vision inputs and L1 from HDR10+ metadata get no look in a conversion; `mkvdovi manifest` gives a CM v2.9 Dolby Vision file's base layer the look. A conversion with a look writes a record, `<output stem>.look.json`, beside the output, or into `$MKVDOVI_RECORD_DIR` as `<output stem>.<8 hex digits>.look.json`; a failed write only warns. `mkvdovi manifest` takes the flag too and carries the same per-shot trims |

### HLG input

HLG becomes Profile 8.4 with the base layer copied unchanged, and the 8.4 RPU describes only
limited-range BT.2020 non-constant-luminance video with BT.2020 primaries. An HLG file tagged full
range, with another matrix (BT.709, BT.2020 constant luminance) or with other primaries is refused
before any temporary work, whatever the composer. The check reads MediaInfo (`colour_range`,
`matrix_coefficients`, `colour_primaries` and their `_Original` variants) and ffprobe
(`color_range`, `color_space`, `color_primaries`); any source with a non-conforming value refuses
the file, and the error lists every source and value. Untagged fields are accepted as limited range,
BT.2020 NCL and BT.2020 primaries, with a warning. The source is kept and a multi-file run continues
with the next file.

### Profile 7 FEL input

A Profile 7 FEL file is refused, with or without `--mdfix`. The file fails before any temporary
work with this error, the source is kept, and a multi-file run continues with the next file:

```text
Profile 7 FEL input is not supported: the BL+EL compositor was removed because it did not match
the Dolby Vision reconstruction specification. A no-re-encode FEL design is planned (docs/FEL_PLAN.md).
```

The `composite-pipe` subcommand and the flags `--fel-crf`, `--fel-preset`, `--fel-encoder`,
`--fel-nvenc-preset` and `--encoder` no longer exist. `mkvdovi inspect` still reports whether a
Profile 7 file is MEL or FEL. The plan for FEL input is in [FEL_PLAN.md](FEL_PLAN.md).

### Subcommands

| Command | Description |
|---------|-------------|
| `mkvdovi inspect <INPUT>` | Extract the complete RPU and report suspicious/static/clipped L1 patterns |
| `mkvdovi manifest <INPUT> [--out <FILE>] [--work-dir <DIR>]` | Write the playback manifest `<stem>.dvmanifest.json` of an HDR10 or HLG MKV for the NuvioTV fork: measured per-shot L1 and the AU table ([PLAYBACK_MANIFEST.md](PLAYBACK_MANIFEST.md)). A labelled Dolby Vision Profile 8.1 (compatibility ID 1) or Profile 7 MKV whose RPUs are CM v2.9 gets the manifest of its HDR10 base layer with the look, which the player adds to the file's own RPUs. Other Dolby Vision files (CM v4.0 RPUs, Profile 5, other compatibility IDs, RPUs without a configuration record) and a Dolby Vision run without a look (`--look off`, `--cm-version v29`, `--rpu`) are refused before any analysis with exit status 65 and one reason line; other refusals exit 1. Takes `--hlg-composer`, `--cm-version`, `--content-type`, `--reference-mode`, `--source-primaries`, `--trim-targets`, `--analysis-quality`, `--hwaccel`, `--require-gpu` and `--look` as a conversion does. `--rpu <RPU.bin>` takes the shots and RPU parameters from an imported `RPU.bin` instead of measuring (the analyzer writes only `<stem>.rpu-import.au.json`); it is accepted only when every RPU rebuilds byte for byte, else the first differing picture and its AU are named, and it cannot be combined with the RPU-shaping or sampling flags (`--hlg-composer` names the composer the file must carry). Never converts, muxes or deletes; needs `mediainfo`, `dovi_tool` and an analyzer with `au-table-v1`. With `--look` (default `auto`, with the conversion's fallbacks) an HDR10 manifest carries each shot's L3, L8 and L2 trims in its `look` key and writes the look record `<manifest stem>.look.json` beside the manifest or into `$MKVDOVI_RECORD_DIR`; HLG manifests have no look, and `--look off` writes the manifest of earlier versions. `--rpu` takes no `--look` and refuses the `RPU.bin` of a conversion with a look. `--read-url` and `--live-dir` start it while the film is still arriving ([below](#a-manifest-before-the-download-ends)) |

#### A manifest before the download ends

```bash
mkvdovi manifest film.mkv --work-dir work --out film.dvmanifest.json \
  --read-url http://127.0.0.1:8099/film.mkv --live-dir parts
```

| Flag of `mkvdovi manifest` | Description |
|------|-------------|
| `--read-url <URL>` | Read the film from a loopback address that serves it while it arrives. `<INPUT>` is the file being filled, already at its full size. The manifest is the one of the finished film. A read that fails ends the run with exit status 1 ([details](PLAYBACK_MANIFEST.md#a-film-that-is-still-arriving---read-url-p158)) |
| `--live-dir <DIR>` | Also write `header.json` and `chunk-NNNNNN.json` into this empty or new directory while the analysis runs. The last output line says whether the last chunk was written ([details](LIVE_MANIFEST.md#mkvdovi-manifest---live-dir)) |

Each flag also works alone. They need an `hdr_analyzer_mvp` that has `--read-url` and `--live-log`.
`--live-dir` cannot be combined with `--rpu` or `--analysis-quality fast`.

#### A manifest without a GPU

```bash
mkvdovi manifest film.mkv --light --work-dir work
```

`--light` measures a Dolby Vision film with CM v2.9 RPUs from its keyframes and the studio's shot
list, on the CPU and without decoding every picture. HDR10 and HLG films are refused (exit status 1).
The measurements get names of their own, and no other run reads them
([details](PLAYBACK_MANIFEST.md#a-dolby-vision-film-without-a-gpu---light-ws427)). It takes
`--read-url` and `--live-dir` too, so the first shots are there while the film still arrives.

### Examples

```bash
mkvdovi "input.mkv" --keep-source             # keep source for A/B testing
mkvdovi "input.mkv" --keep-source --verify    # recommended first run
mkvdovi "input.mkv" --content-type sport      # high-motion content
mkvdovi "input.mkv" --cm-version v29          # legacy CM v2.9 (L1, L5, L6 only)
mkvdovi "input.mkv" --look l3                 # L3 only, no L8 or L2 trims
mkvdovi "input.mkv" --look off                # neutral L3 and L2, as before the look
mkvdovi "input.mkv" --source-primaries 0      # force P3-D65
mkvdovi inspect "input.DV.mkv"                 # inspect source RPU metadata
mkvdovi manifest "input.mkv" --work-dir ~/m    # playback manifest; measurements in ~/m
mkvdovi manifest "input.mkv" --rpu RPU.bin     # playback manifest from an imported RPU.bin
mkvdovi "input.DV.mkv" --mdfix                 # write input.mdfix.DV.mkv
mkvdovi "input.mkv" --measure-only --require-gpu   # on a GPU host: write the measurements only
mkvdovi "input.mkv" --require-measurements     # elsewhere, with those two files: no analysis
```

### Without an NVIDIA GPU

`tools/modal_gpu/mkvdovi_modal.py <INPUT> [mkvdovi options]` runs the measuring pass on a GPU in your
own Modal account and converts here. It takes the options above, except `--hwaccel`, `--require-gpu`,
`--require-measurements` and `--legacy-madvr-l1`. Setup, cost and privacy: [MODAL.md](MODAL.md).

```bash
uv run tools/modal_gpu/mkvdovi_modal.py movie.mkv --keep-source    # measure at Modal, convert here
uv run tools/modal_gpu/mkvdovi_modal.py movie.mkv --measure-only   # stop after the measurements
```

### Resilience for long conversions

A 4K remux conversion moves tens of gigabytes through several passes (extract base layer →
inject RPU → mux), so on slow storage it can legitimately run for many minutes per step. To
keep long runs safe and observable:

- **Run under `tmux`/`screen`/`nohup`** so a dropped SSH or terminal session cannot kill it
  mid-conversion (`SIGHUP`). On interrupt, `mkvdovi` preserves its `mkvdovi_temp_*` directory.
- **Resume is automatic.** Re-running over the same input reuses every completed step (analysis,
  RPU, extracted base layer, …) from the leftover temp dir, so it does not redo hours of work.
  A temp dir created for a different input or settings is discarded; one left by an older
  mkvdovi (no fingerprint) resumes with a warning. Pass `--no-resume` to force a clean re-run.
- **Progress is live.** Extract/inject/mux show bytes written (the in-process injection: bytes
  read), throughput, and ETA, and warn (after `--stall-timeout` seconds, default 300) if the
  step stops making progress, so a genuinely stalled tool is distinguishable from
  slow-but-moving I/O.

```bash
tmux new -s dv "mkvdovi 'input.mkv' --keep-source --verify"   # survive disconnects
mkvdovi "input.mkv" --no-resume        # ignore a leftover temp dir, start clean
mkvdovi "input.mkv" --stall-timeout 0  # disable the stall warning
```

---

## `verifier`

Validates a madVR `.bin` measurement file.

```bash
verifier "measurements.bin"
# or
cargo run -p verifier -- "measurements.bin"
```

Reports file format (version, flags), scene/frame stats, peak brightness and avg PQ, histogram
integrity, `target_nits` stats (if the optimizer was enabled), and FALL-header / flag coherence.

---

## Hardware acceleration

### mkvdovi auto-detection (default)

`--hwaccel auto` (the default) resolves once at startup:

- NVIDIA GPU present (`nvidia-smi -L` succeeds, including the WSL2 location
  `/usr/lib/wsl/lib/nvidia-smi`) → behaves as `--hwaccel cuda`.
- Otherwise → behaves as `--hwaccel none` (today's CPU pipeline).
- `--analysis-quality auto` (the default) resolves to `accurate` on every host, with or without GPU
  analysis, so a file gets the same L1 as GPU analysis, also from an analyzer without `+cuda` with
  `--hwaccel cuda`. Full-resolution CPU analysis takes about two to
  three times as long as `balanced`; `--analysis-quality balanced` keeps the faster half-resolution
  run. `mkvdovi` warns when `--hwaccel cuda` meets an analyzer without `+cuda`, and after a run that
  expected GPU analysis but was analyzed on the CPU.

The resolved choice is printed at startup. Explicit `--hwaccel none|cuda` values skip detection
entirely.

### Analyzer (decoding + analysis)

- `cuda`: with a `--features cuda` build, enables the full GPU path: NVDEC decode through an
  FFmpeg CUDA `AVHWDeviceContext` (falling back to `hevc_cuvid`, then software) plus an
  CUDA kernel (embedded PTX, needs only the NVIDIA driver, R560 or newer) that computes the histograms, max-RGB peaks, and per-pixel means on
  full-resolution frames with a sampling stride (`--downscale` maps to the stride). P010 frames from
  the FFmpeg CUDA device decoder are analyzed in GPU memory without a host round trip; `hevc_cuvid`
  frames, 8-bit and 12-bit surfaces are downloaded to host memory first. Bit-identical L1 output vs.
  the CPU path. On an RTX 4070, 4K sources analyze at about 325 fps (a short HDR10 clip) to 570 fps
  (a whole HDR10 episode) and 490 fps (HLG) end to end; see [PERFORMANCE.md](PERFORMANCE.md) and
  [CUDA_PIPELINE.md](CUDA_PIPELINE.md).
  `--pre-denoise median3` is CPU-only and disables the GPU kernel. `--peak-estimator robust` runs
  on the GPU with the same output as on the CPU at `--downscale 1`. Use it only at
  `--downscale 1`: with a sampling stride the compared pixels are 4 or 8 pixels apart, picture
  detail counts as grain, and the correction grows (median sigma 15, 26 and 43 codes at
  stride 1, 2 and 4 on one grainy cut).
  A failed CUDA call while decoding on NVDEC stops the run with an error, because the decoder
  shares the analyzer's CUDA context (rerun with `--hwaccel none`). Frames rejected before any
  CUDA work, and GPU failures with software-decoded frames, fall back to host-memory or CPU
  analysis mid-run. `--require-gpu` turns every fallback to software decode or CPU analysis into an
  error. Setting `HDR_ANALYZER_CUDA_HOST_FRAMES` (to any
  value) forces the download path, for parity checks. Without the `cuda` build feature,
  `--hwaccel cuda` still attempts hardware decode and otherwise behaves as before. When the CPU
  analyzes NVDEC frames (no `cuda` feature, `--pre-denoise median3`, a CUDA start that fails), it
  copies the P010 codes unconverted at `--downscale 1`, so `.bin` and sidecar equal software
  decode's, and prints `NVDEC P010 frames repacked for CPU analysis: N`. Before sidecar version 7
  these frames went through swscale, which moved the codes; mkvdovi under `--hwaccel cuda`
  re-analyzes such measurements (see [FORMAT_COMPATIBILITY.md](FORMAT_COMPATIBILITY.md)).
  The Linux x64 and Windows x64 release archives are built with the `cuda` feature (since 0.8.0);
  the macOS and Linux ARM64 archives are not, so their analyzer uses the CPU path. Source builds:
  [INSTALLATION.md](INSTALLATION.md#cuda-analysis-build).
- `vaapi` / `videotoolbox`: currently log and fall back to software decoding (proper device
  contexts are planned). The pipeline remains fully functional via software decoding everywhere.

### Converter (mkvdovi)

`mkvdovi` does not encode video, so it has no encoder acceleration. `--hwaccel` only selects GPU
decode and analysis in the analyzer it spawns.

---

## Throughput controls & ARM optimizations

- **Frame sampling** (`--sample-rate N`): scaling and analysis are skipped for non-selected frames.
- **Downscale** (`--downscale 2|4`): speeds up analysis with minimal histogram/scene-detection impact.
- **Smart skipping**: the pipeline skips scaling/cropping for frames not selected for analysis.
- **Faster scaling**: uses `FAST_BILINEAR` when scaling is required.
- **Decoder threading**: FFmpeg multi-threading (auto thread count).
- **Build tuning**: `.cargo/config.toml` sets `-C target-cpu=native` (NEON on ARM); on Linux ARM64
  it links with `clang` and `lld`.

### Oracle Cloud ARM (Ampere) notes

- Fully functional with software decoding (no CUDA on Ampere).
- Rayon-backed histogram analysis saturates available cores; pin with `--analysis-threads`.
- Use `--profile-performance` to capture decode vs. analysis throughput when validating instances.
- For build dependencies, including `clang` and `lld` for the ARM64 linker, see
  [INSTALLATION.md](INSTALLATION.md#linux-arm64).
