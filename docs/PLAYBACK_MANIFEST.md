# Playback manifest (P15)

Status: design written 2026-11-04. The AU table (P15.1), the manifest schema, parser and matcher
in `dovi_rpu_builder::manifest` (P15.2), `mkvdovi manifest` (P15.3) and its `RPU.bin` import
(`--rpu`, P15.4) are implemented, and so are the look (`look`, ROADMAP WS4.8) and the manifest of
a CM v2.9 Dolby Vision file (WS4.9). Steps: ROADMAP P15 and WS4.

[`LIVE_MANIFEST.md`](LIVE_MANIFEST.md) is the same content in numbered chunks (P15.6), for a player
that starts while the analysis still runs. `mkvdovi manifest --live-dir` writes both. The chunks use
the shapes and rules below, and this format does not change with them.

## Purpose

The NuvioTV fork (`tinof/NuvioTV-Fork`, `ROADMAP.md` Appendix A, DV4) converts HLG to Profile 8.4
and HDR10 to 8.1 during playback on a Shield TV Pro. It adds one RPU to each access unit (AU) with
[`dovi_rpu_builder`](RPU_BUILDER.md). Without measurements it can only write static L1. The
playback manifest carries this repository's measured per-shot L1 to the player. It is made ahead
of time, possibly over a read-only network mount. The player fetches it at play start and checks
it against the stream as it reads each AU.

The fork's requirements are in its `docs/dv-conversion/DESIGN.md` section 2.8: track identity
with incremental validation, a timeline mapping without `time × fps` arithmetic, provenance, and
coverage with a quality class. The rule for every design choice: an AU gets manifest L1 only when
the manifest provably describes that AU of that encode. Otherwise the player keeps its own
fallback.

Since WS4.8 an HDR10 manifest also carries the per-shot L3, L8 and L2 trims of `mkvdovi --look`
([LOOK.md](LOOK.md)), so the player writes the RPUs of the conversion, look included.

Since WS4.9 a labelled Dolby Vision Profile 8.1 or Profile 7 file whose RPUs are CM v2.9 gets the
same manifest, made from its HDR10 base layer. The player keeps the colorist's RPUs and adds the
look to them (fork `docs/dv-conversion/CM29_LOOK_PLAN.md`, DV8.5 to DV8.7). "Dolby Vision input"
below has the rules.

## Artifacts

| File | Written by | Contents |
|---|---|---|
| `<measurements>.l1.json` | analyzer | the L1 sidecar, version 9 (version 10 with `--light`, as `<stem>_light.bin.l1.json`) |
| `<measurements>.au.json` | analyzer, with `--au-table` or `--light` | the AU table (version 1), bound to the sidecar by digest |
| `<stem>.dvmanifest.json` | `mkvdovi manifest` | the playback manifest (version 1) |
| `<stem>.dvmanifest.look.json` | `mkvdovi manifest`, with a look | the look's record ([LOOK.md](LOOK.md)), beside the manifest or in `$MKVDOVI_RECORD_DIR` |

The manifest does not change the sidecar layout. Version 7 (ROADMAP E12.2) changes what CPU
analysis of NVDEC frames measures, not a field. The AU table is a new cross-binary contract. Its
writer is `hdr_analyzer_mvp`. Its reader
is mkvdovi, which probes the capability token `au-table-v1` in the analyzer's `--help` before it
starts any analysis. That is the same pattern as `l1-sidecar-frame-peak`.

## Scope of version 1

- Container Matroska, codec HEVC, exactly one video track. The analyzer picks FFmpeg's "best"
  video stream and mkvdovi uses `v:0`, so a file with more than one video track is refused rather
  than reconciled.
- HLG to 8.4 and HDR10 to 8.1, with measured L1. HDR10 also gets the look's per-shot trims;
  HLG gets no look.
- A labelled Dolby Vision Profile 8.1 (compatibility ID 1) or Profile 7 (MEL or FEL) file whose
  RPUs are CM v2.9 (WS4.9): the manifest of its HDR10 base layer, with the look. The schema is
  the same; no key is added.
- Refused before analysis: HDR10+ input (the fork has its own HDR10+ provider), any other Dolby
  Vision input, `--legacy-madvr-l1`, and non-Matroska input.
- Refused by the packet pass: laced video blocks, a video packet without a pts, and two
  video packets with the same pts. The analyzer then writes no AU table and `mkvdovi manifest`
  refuses the file; the measurements and a normal `mkvdovi` conversion are unaffected.
- One known source of a packet without a pts is an open-GOP cut made by an FFmpeg stream copy:
  its leading RASL pictures can carry negative Matroska timestamps, and FFmpeg's demuxer gives
  them no pts. An open-GOP file whose leading pictures carry valid timestamps (tested on an x265 cut
  muxed by mkvmerge) is accepted.
- **Decided (P15.5): such a cut stays refused**, measured and `--rpu` alike, and its conversion
  works as before. Reading the raw Matroska block timestamps in the analyzer was rejected. The
  refusal names the remedy: `mkvmerge -o <new>.mkv <input>` makes the timestamps non-negative and
  keeps every packet. The remux works only when the cut's negative timestamps are distinct. On a
  dev cut with two RASL pictures FFmpeg wrote -42 ms and -41 ms, and the remux was accepted. On
  synthetic cuts with two or three RASL pictures, FFmpeg n9.0.2 wrote two of them with one
  timestamp. Their remux is refused (two video packets with one pts), and only a new cut with
  `mkvmerge --split` helps. `mkvdovi/tests/playback_manifest.rs` and `playback_manifest_rpu.rs`
  pin the refusal and the remedy on a one-RASL cut. Both tests check that the remux's manifest
  rebuilds the cut's conversion RPUs byte for byte.
- Imported `RPU.bin` files (P15.4, "`RPU.bin` import" below) are accepted only when they are
  reproducible from the manifest's parameters and shot list, byte for byte for every AU. Storing
  arbitrary per-AU RPU payloads is a question for a version 2.

## AU table (`.au.json`, version 1)

The analyzer records every packet of the video stream in decode (file) order while it measures.
It needs no second read of the file. The fields:

- `version`: 1.
- `sidecar_sha256`: SHA-256 of the sidecar bytes as written in the same run. The analyzer deletes
  a stale `.au.json` before analysis starts. It writes the sidecar first, then the AU table, each
  through a temp name and a rename; `--light` puts the sidecar in place last.
  mkvdovi uses the pair only when the digest matches.
- `source`:
  - `file_name`, `size_bytes`;
  - `head_sha256` over bytes `[0, min(1 MiB, size))`;
  - `tail_sha256` over bytes `[max(0, size − 1 MiB), size)`.
- `track`:
  - `container` (`matroska`), `codec` (`hevc`), `width`, `height`;
  - `codec_private_sha256`;
  - `time_base` as `[num, den]`, which is FFmpeg's stream time base (TimestampScale / 10⁹).
  - No Matroska TrackNumber: FFmpeg does not expose it. Version 1 allows one video track, so the
    track is the file's only video track.
- `analyzer_version`.
- `aus`:
  - `count`, `pts_first`, `pts_delta[]` (`count − 1` entries, `pts[k+1] − pts[k]` in decode
    order, in time-base ticks), `size[]`;
  - `non_picture[]`: the decode indices of packets without a slice NAL, such as an
    end-of-sequence packet;
  - `irap_crc32`: `[[k, crc], …]`. The CRC is CRC-32/ISO-HDLC, the one `java.util.zip.CRC32`
    computes, taken over the whole packet. Only IRAP AUs get one.
  - Sizes and CRCs are over the stored frame bytes after Matroska header stripping is undone,
    before any NAL reframing.
- `leading_skipped`: the sidecar's `leading_skipped_frames`, the RASL pictures of the first IRAP.
- `scene`: detector, metric, threshold and minimum length as run. A `--light` run detects nothing:
  its detector is `studio`, its metric `scene-refresh-flag`. The sidecar does not record
  these, and the quality class needs them.

**Presentation index.** The presentation index of a picture is its pts rank among the pictures.
The analyzer proves this rather than assuming it: the pts of the frames the decoder outputs must
equal the sorted picture pts, minus the first `leading_skipped` entries. H.265 outputs RASL before
RADL, so the smallest pts are the skipped RASL pictures. That matches mkvdovi's shot mapping,
where scene 0 absorbs the leading pictures. If the check fails, the analyzer writes no AU table
and exits with status 1. The `.bin` and the sidecar are written either way.

A `--light` run does not decode every frame. It derives the decoder's output order from the picture
order counts instead, refuses streams in which a decoder would drop or reorder pictures, and writes
nothing when the order does not match the pts (`hdr_analyzer_mvp/src/light/order.rs`).

`--au-table-only` writes the table without measuring. It still decodes every frame for the order
check, and `sidecar_sha256` is null.

**Lacing.** FFmpeg splits a laced block into several packets. Its timestamps for the laces need
not match the times Media3 synthesizes from the track's default duration. The analyzer refuses
when two video packets share one container position. The player stays the authority: its
extractor knows each block's lace count and rejects the manifest on any laced video sample.

## Manifest (`.dvmanifest.json`, version 1)

- `format`: `"hdr-analyze.playback-manifest"`, and `version`: 1.
- `producer`: mkvdovi version, analyzer version (with `+cuda`), sidecar version, AU table version,
  `dovi_rpu_builder` version, and `sidecar_sha256`. Under `l1_policy` `rpu-bin` the two sidecar
  fields are null and `rpu_bin_sha256` names the imported file; a measured manifest has no
  `rpu_bin_sha256` key. `validate()` refuses any other combination.
- `source`: as in the AU table, plus `lookup_key` = SHA-256 of (size as a big-endian u64 ‖ head
  digest ‖ tail digest), where the digests are their 32 raw bytes, not the hex text: 72 bytes are
  hashed. A plain HTTP folder can serve `<lookup_key>.dvmanifest.json`. The player computes the
  key from one size lookup and two 1 MiB range reads.
- `track`: as in the AU table.
- `aus`: as in the AU table.
- `analysis`: `luminance_mapping` (`pq` or the HLG composer name), `downscale`, `sample_rate`,
  `gpu`, `no_crop`, `crop`, the peak and denoise settings (`peak_domain`, `peak_estimator`,
  `peak_source`, `peak_percentile`, `min_percentile`, `denoise_mode`) and `scene`, copied from the
  sidecar and the AU table; a field they do not state is left out.
- `rpu`: everything `RpuParams` needs, written and read by `RpuParams::{to,from}_manifest_json`:
  - `profile`: `"8.1"` or `"8.4"`;
  - `composer`: `"preset"` or `"bt2100"` for 8.4, null for 8.1 (the P8 canary is refused);
  - `source_range`: `[min, max]` (12-bit PQ) or null for 8.1, null for 8.4;
  - `cm`: `{"version": "V29"}`, or `{"version": "V40", "source_primary_index",
    "content_type", "reference_mode", "trim_targets_nits"}`;
  - `level6`: the four `extra.json` fields; `level5`: `{left, right, top, bottom}` or null;
  - `l1_avg_pq_cm_version`: `"V29"` or `"V40"`.
- `l1_policy`: `"measured"`, or `"rpu-bin"` for an imported `RPU.bin` (P15.4).
- `shots`: parallel arrays `start[]` (presentation index in stream frames, starting at 0),
  `min[]`, `avg[]` and `max[]` (12-bit PQ, unclamped, exactly as mkvdovi's `extra.json` gets
  them).
- `coverage`: `[{start, end, class}]`, sorted, not overlapping, within `[0, stream pictures)`.
  Every `start` is a shot start, and every `end` is a shot start or the picture count, so no shot
  is part covered. Pictures outside every range get no manifest L1 and are still checked.
  - `full` means sample rate 1, downscale 1, the global scene detector at mkvdovi's defaults,
    mkvdovi's default peak and denoise settings, and a passed order check.
  - `approximate` is anything else.
  - Version 1 writes one range over the whole stream. The field exists for the fork's later
    server and on-device providers.
- `look` (optional, WS4.8): the per-shot trims of the look, below. Written only when the shots
  carry trims. Without it the look is off, and the manifest is written byte for byte as before
  the key existed.

**Parity.** For every AU, the builder's `shot_with_trims(l1, manifest.shot_trims(shot))
.write(scene_refresh)` from the manifest equals the RPU NAL that mkvdovi writes for the same file
and settings, `--look` included. Without a look the trims are empty, which gives exactly
`shot(l1)`. P15.3 tests this (`mkvdovi/tests/playback_manifest.rs`): the source's packets go
through `AuMatcher` in decode order and each built RPU is compared with the RPU of the same AU in
the `--keep-source` output, for 8.1, 8.4 bt2100, VFR, a non-zero start, an open-GOP cut, CM v2.9,
other trims and L9/L11, and a letterboxed source (L5), all at `--look off`; WS4.8 adds 8.1 with
`--look auto`, `l3` and a look file.

### Look (`look`, WS4.8)

The trims of `mkvdovi --look` ([LOOK.md](LOOK.md)), as `RpuBuilder::shot_with_trims` takes them
(`ShotTrims`, [RPU_BUILDER.md](RPU_BUILDER.md)). `PlaybackManifest::shot_trims(shot)` gives a
shot's trims, empty for a manifest without a look.

- `name`: the look as mkvdovi names it: `auto`, `l3`, or `file:` and the first 12 hex digits of
  the look file's SHA-256. For the player's log; no RPU depends on it.
- `shots`: parallel columns with one entry per manifest shot.
  - `l3`: `{min[], avg[], max[]}`, signed offsets in 12-bit PQ codes (-2048 to 2047; the RPU
    field is the offset plus 2048), or null when the look writes no L3.
  - `l8`: one object per target display, with `target_display_index` (a preset display: 1 is
    100 nits, 27 is 600 nits) and the columns `slope[]`, `offset[]`, `power[]`,
    `chroma_weight[]`, `saturation_gain[]` and `ms_weight[]` (12-bit codes, 2048 neutral). The
    builder writes L8 with length 10, without mid contrast or clip trim.
  - `l2`: one object per target, with `target_max_pq` (12-bit PQ) and the same six columns.
    `ms_weight` may be -1.
- Every shot carries the same blocks: an L3 on every shot or on none, and the same L8 and L2
  targets in the same order. mkvdovi's looks always do. A column cannot say that a shot lacks a
  block, and an absent block writes other RPU bytes than a neutral one, so shots that differ are
  refused.

**The lift in L3 (WS4.9).** For every shot `i` with measured mean `m = shots.avg[i]`,
`written + look.shots.l3.avg[i] − m = avg_target(m) − m`. Here `avg_target(m)` is
`max(m, round_ties_even(595 + 0.51 m))` ([LOOK.md](LOOK.md)), and `written` is the L1 average the
generator writes: `L1::clamped` with `rpu.l1_avg_pq_cm_version`, at least 819 under V29. The JSON
offset is signed; only the parsed `L3Offsets` field carries the 2048 bias. A player that keeps
another L1, as the fork does for a Dolby Vision file, takes the look's mid-tone lift from version
1 this way. `manifest::dolby_vision::tests::a_manifest_l3_average_carries_the_written_average_to_the_looks_target`
pins it on the fork's `hdr10_81_look` fixture (819 + 138 − 709 = 248), so a change to the
written-average rule fails there first.

The look of a two-shot clip under `--look auto` (whitespace added):

```json
"look": {"name": "auto", "shots": {
  "l3": {"min": [633, 2047], "avg": [138, 0], "max": [-1300, 0]},
  "l8": [{"target_display_index": 1, "slope": [2048, 2048], "offset": [2048, 2048],
          "power": [1853, 1853], "chroma_weight": [2048, 2048],
          "saturation_gain": [2171, 2171], "ms_weight": [2048, 2048]},
         {"target_display_index": 27, "slope": [2048, 2048], "offset": [2048, 2048],
          "power": [2048, 2048], "chroma_weight": [2048, 2048],
          "saturation_gain": [2171, 2171], "ms_weight": [2048, 2048]}],
  "l2": [{"target_max_pq": 2081, "slope": [2048, 2048], "offset": [2048, 2048],
          "power": [2048, 2048], "chroma_weight": [2048, 2048],
          "saturation_gain": [2171, 2171], "ms_weight": [2048, 2048]},
         {"target_max_pq": 2851, "slope": [2048, 2048], "offset": [2048, 2048],
          "power": [2048, 2048], "chroma_weight": [2048, 2048],
          "saturation_gain": [2171, 2171], "ms_weight": [2048, 2048]}]}}
```

**Readers before the key.** The look is an additive key within version 1, not a version 2
(decided 2026-12-08, [LOOK.md](LOOK.md) "Decisions for WS4.8"). A reader that predates it reads
named keys only, so it reads a manifest with a look as the same manifest without one and writes
L1 only. The key changes no other key: `a_manifest_without_a_look_is_written_as_before_and_the_look_adds_only_its_key`
(`dovi_rpu_builder`) and `the_look_matches_the_conversion_for_auto_l3_and_a_look_file`
(`mkvdovi/tests/playback_manifest.rs`) check that the manifest without the key equals the
`--look off` manifest of the same measurements. On 2026-12-08 the reader the NuvioTV fork pins
(`dovi_rpu_builder` 0.8.0 at `eb727a0`) parsed an `auto` manifest of a 48-picture clip to the same
manifest as its `--look off` twin and wrote the same RPU for all 48 AUs.

## `mkvdovi manifest`

`mkvdovi manifest <input> [--out <file>] [--work-dir <dir>]` writes `<stem>.dvmanifest.json` into
the work directory (default: the input's directory). It also takes the conversion flags that
change L1 or the RPU, with the conversion's defaults: `--hlg-composer`, `--cm-version`,
`--content-type`, `--reference-mode`, `--source-primaries`, `--trim-targets`,
`--analysis-quality`, `--hwaccel`, `--look`. `--require-gpu` works as for a conversion, also for
the AU table pass of `--rpu`. Code: `mkvdovi/src/pipeline/manifest/`.

- It never creates a temp directory, converts, muxes or deletes. It writes only
  `<stem>_measurements.bin` with its `.l1.json` and `.au.json`, `<stem>.manifest-analyzer.log`,
  the manifest (through `<out>.tmp`, created for the run, and a rename; an existing
  `<out>.tmp` may be another run's, so it is refused, never removed), and with a look the look's
  record after the manifest (through `<record>.part`). `--live-dir` adds its own directory and
  `<stem>.live-<n>.jsonl`. The analyzer writes the `.l1.json` and
  `.au.json` through `.tmp` files too. Any of these paths, temp files included, that names the
  input, also through a symlink or a hard link, is refused.
- Refused before any analysis: input that is not Matroska (EBML DocType `matroska`), HDR10+,
  a Dolby Vision file outside "Dolby Vision input" below, an HLG or PQ stream that fails the
  conversion's colour contracts, an analyzer whose `--help` does not name `au-table-v1`, and a
  missing `mediainfo` or `dovi_tool` (the format detection needs both to tell Dolby Vision and
  HDR10+ from HDR10). An explicit look is refused there too where a conversion refuses it: under
  `--cm-version v29`, when the look file is missing or unusable, and when `auto` or a look file
  meets an analyzer without `l1-sidecar-luminance`.
- The measurements are the conversion's (`--transfer hlg`, `--hlg-composer`, the sampling of
  `--analysis-quality`) plus `--au-table`. The manifest does not take mkvdovi's opt-in
  `--peak-estimator`: it describes the RPUs of the default `max` estimator. A pair already in the
  work directory is reused only when the sidecar is valid for the input and composer, records
  light levels (sidecar v9) when the look needs them, was sampled exactly as asked, the table is
  version 1 and bound to these sidecar bytes, its structure passes the parser's AU rules, its
  source still matches the file, and both count the same pictures and leading pictures.
  Anything else is reported and analyzed again.
- `--look` (WS4.8; default `auto`, as for a conversion) runs the conversion's own look phase:
  `pipeline::look::settle` before any analysis, then `apply` on the sidecar's shots, the list the
  conversion's `extra.json` gets. The manifest therefore carries the trims of
  `mkvdovi --look <same>` and falls back as the conversion does: the default turns into `l3`
  with a warning when the analyzer records no light levels or when `--trim-targets` and the
  look's two L2 targets give more than 8 distinct targets, and it is off under
  `--cm-version v29`. HLG manifests have no look. A `--look off` and an HLG manifest of the same
  clips were byte for byte those of the mkvdovi before WS4.8 (checked on 2026-12-08). The
  record goes beside the manifest as `<manifest stem>.look.json` (or into
  `$MKVDOVI_RECORD_DIR`); a failed write only warns.
- The RPU parameters come from the conversion's configuration phase
  (`pipeline::config::settle_configuration`, `metadata::rpu_params`), so they equal `extra.json`'s,
  except that an 8.4 manifest names the composer: the conversion installs it after
  `dovi_tool generate`, and a player has no such step.
- Coverage is one range over the stream. It is `full` when the files state downscale 1, sample
  rate 1, `no_crop` false, scene `global`/`hist`/3.0/12, peak domain `max-rgb`, estimator and
  source `max`, percentile 99.99, minimum percentile 0.1 and denoise `off` (the analyzer defaults
  mkvdovi runs with), and no `sampling`; otherwise `approximate`.
- Exit status: 0 when the manifest is written; 65 (`EX_DATAERR`) for a final refusal of a Dolby
  Vision file (below), where asking again gives the same answer; 1 for every other refusal or
  error.
- `--live-dir <dir>` (P15.8) also writes the manifest in parts while the analysis runs
  ([`LIVE_MANIFEST.md`](LIVE_MANIFEST.md#mkvdovi-manifest---live-dir)). The manifest itself does not
  change with it.

### A film that is still arriving (`--read-url`, P15.8)

`mkvdovi manifest <input> --read-url http://127.0.0.1:PORT/...` can start before the download ends.
A program on this machine writes the film into a file of its full size and serves the same bytes at
the address. It holds each read back until the bytes are there. The manifest is byte for byte the
one of a run on the finished file. Code: `mkvdovi/src/film.rs`.

- Everything that reads the film's content gets the address: MediaInfo, ffprobe, FFmpeg and the
  analyzer. The path gives the name, the size, the Matroska check, and the first and last MiB. Those
  two MiB must be in the file before mkvdovi starts.
- The server answers a request with `Range` with status 206 and one without it with 200, and states
  the `Content-Length`. MediaInfo's first request has no range.
- The address is a loopback one, by the
  [analyzer's rule](CLI_REFERENCE.md#reading-a-file-that-is-still-arriving). Messages and the
  analyzer log show only its host and port.
- MediaInfo is asked in its fast mode (`--ParseSpeed=0`), once, and every check uses that answer. In
  full it reads until it has seen every track, which took 2.2 GB of one 24 GB film. The frame rate
  fields of the fast answer are dropped, because they differed on some films.
- When the analyzer is done, the film is complete, and MediaInfo is asked in full. Both answers must
  agree on HDR format, Dolby Vision, transfer, mastering display, light levels and colour. If they
  do not, the run ends without a manifest. A film that turns out to be HDR10+ or Dolby Vision gets
  the refusal of a run on the finished file.
- dovi_tool opens no address. For the Dolby Vision check FFmpeg copies the first 60 frames into a
  temporary file, and dovi_tool reads that.
- A read that fails ends the run with exit status 1, whichever tool made it. MediaInfo and FFmpeg
  can go on after one and exit with status 0, so mkvdovi also reads their error lines. A failed read
  never gives the final status 65.
- The film comes from outside. FFmpeg and ffprobe may use only the Matroska demuxer and the
  address's own connection, so a playlist under the film's name opens nothing. MediaInfo has no such
  option and gets the address only after the Matroska check. No tool uses your proxy settings. Each
  gets a proxy that cannot exist for every host but this machine, so a redirect leads nowhere.

### Dolby Vision input (WS4.9)

A Dolby Vision MKV is admitted when the player can add the look to its RPUs. Code:
`mkvdovi/src/pipeline/manifest/dolby_vision.rs`.

- Admitted: a configuration record (read by ffprobe) of Profile 8 with compatibility ID 1, or of
  Profile 7, whose sampled RPUs are Profile 7 or 8 and carry no CM v4.0 metadata. The record
  decides, because the fork keys on it. The CM v4.0 test is the one of the fork's
  `upgrade_cm_v40`: an RPU with CM v4.0 metadata stays as it is.
- The manifest is the ordinary `--look` manifest of the HDR10 base layer. The analyzer measures
  the container, as `--mdfix` does, and the decoder skips the RPU and enhancement-layer NAL
  units. The AU table lists the file's own packets, those units included. On synthetic
  clips (Profile 8.1, Profile 7 MEL, Profile 7 with an enhancement layer; 2026-12-09, FFmpeg 9.1,
  software decode) the measurements of the Dolby Vision file and of its RPU-stripped twin were
  byte for byte the same. `mkvdovi/tests/playback_manifest_dv.rs` checks that `shots`, `look`,
  `rpu`, `analysis` and `coverage` equal the twin's, and that every packet of the file passes
  `AuMatcher`.
- Final refusals (exit status 65, one reason line, printed last, before any analysis):
  - RPUs without a configuration record: a player takes the file for HDR10;
  - CM v4.0 RPUs: "This release already carries CM v4.0 metadata; the player keeps it.";
  - Profile 5, Profile 8 with another compatibility ID (4 HLG, 2 SDR, 0 none), any other
    profile, and sampled RPUs of a profile other than 7 or 8;
  - a run without a look: `--look off`, the default under `--cm-version v29`, and `--rpu`.
- Not final (exit status 1): ffprobe cannot read the stream; ffprobe reads no record while
  MediaInfo does (an older ffprobe does not read it from Matroska); no sampled RPU can be read, so
  the CM version is unknown. MediaInfo reads a record when it gives the Dolby Vision of the first
  video track a version (`HDR_Format_Version`). The name alone does not count: MediaInfo 26.12 also
  takes it from the RPUs.

### A Dolby Vision film without a GPU (`--light`, WS4.27)

`mkvdovi manifest <input> --light` measures a film of "Dolby Vision input" above with
`hdr_analyzer_mvp --light`: the studio's shots, each keyframe, and in full only the shots that the
keyframes do not settle ([`CLI_REFERENCE.md`](CLI_REFERENCE.md#light-measurement)). The player keeps
the studio's RPUs, so it takes only each shot's average and look from the manifest.

- `shots` are the studio's, not detected ones. `analysis.sampling` is `studio-keyframes-v1`,
  `producer.sidecar_version` is 10 and the coverage is `approximate`. `min` and `max` come from the
  measured pictures only, so a peak between two keyframes can be missing.
- The measurements are `<stem>_light.bin.l1.json` and `<stem>_light.bin.au.json`. `<stem>_light.bin`
  itself is never written. No other run looks for these names, and a full measurement in the same work
  directory is neither used nor replaced. Under the other's name each kind is refused and the film is
  measured again.
- A later run with `--light --look FILE` reuses them, so an advised look costs no second measurement.
- Refused with exit status 1: an HDR10 or HLG film, before any analysis; an analyzer whose `--help`
  does not name `light-measurement-v1`; `--hwaccel cuda`; and a film the analyzer cannot measure this
  way, for example without L4. Without `--light` such a film can still get its manifest.
- With `--read-url` it measures while the film arrives, and with `--live-dir` it also writes the
  manifest in parts ([`LIVE_MANIFEST.md`](LIVE_MANIFEST.md#dolby-vision-films)).
- It cannot be combined with `--rpu`, `--analysis-quality` or `--require-gpu`.

### `RPU.bin` import (`--rpu`, P15.4)

`mkvdovi manifest <input> --rpu <RPU.bin>` makes the manifest from an RPU file instead of a
measurement. Code: `mkvdovi/src/pipeline/manifest/import.rs`.

- The file is read once. The parse goes through the source-RPU guard (`rpu_guard`, ROADMAP E15), and
  the compared bytes and `producer.rpu_bin_sha256` come from the same buffer. The file is in display
  order with one RPU per picture, each behind a 4-byte start code, with or without the `7C 01` NAL
  header (`dovi_tool` writes it without).
- The parameters come from the first picture's RPU: CM version, L2 trim targets (the roundest whole
  nits with the same PQ code), L9, L11, L6, L5 (all zero is none) and the 8.1 source range.
  `l1_avg_pq_cm_version` is V29, whose floor reproduces both generator settings. The profile comes from
  the input. For HLG, `--hlg-composer` names the composer the file must carry.
- The shots start at picture 0 and at every picture whose RPU sets `scene_refresh_flag`. Each shot
  has that RPU's L1, already clamped.
- The analyzer runs with `--au-table-only` into `<stem>.rpu-import.au.json`, so a measured pair is
  never replaced. Nothing is measured, and the table is written afresh on every run.
- Accepted only when the builder rebuilds every picture's RPU byte for byte. Otherwise the refusal
  names the first picture, its AU in decode order, and what differs: the HLG composer, the
  scene-refresh flag, L1 (per-frame L1), L2 (per-frame or authored trims), another level, or the
  header or DM fields. The `RPU.bin` of a conversion with a look (the default since `--look`)
  carries per-shot L3, L8 and L2 and is refused; convert with `--look off` for an import. A shot whose L1 lies outside the range `dovi_tool generate` writes is
  named as such, since no manifest can carry it. A count that differs from the pictures is refused
  before that.
- `analysis` states only `luminance_mapping`, and the coverage is `approximate`. The flags that shape
  the RPU or the measurement (`--cm-version`, `--content-type`, `--reference-mode`,
  `--source-primaries`, `--trim-targets`, `--analysis-quality`, `--look`) cannot be given with
  `--rpu`. An import has no look.
- No path this run writes may be the input or the RPU file. Hard links are recognised only on Unix,
  as for the input.

## Matching rule (`dovi_rpu_builder::manifest`)

The schema, the strict parser and the matcher live in `dovi_rpu_builder`. That crate is pure
Rust, builds for Android and is already linked by the fork, so the writer and the player share
one definition. The parser never panics; every refusal is `Error::Manifest` (code 8).
`AuMatcher::new` applies the same checks (`validate()`) to a manifest built in code. Unknown keys
are ignored within version 1, except inside `look`, where they are refused: a reader that skipped
a trim field would write an RPU other than the producer's. It refuses:

- an unknown format or version, or a track other than Matroska HEVC;
- array lengths that disagree, or no AUs;
- `non_picture` or `irap_crc32` indices that are unsorted, repeated or out of range, or an IRAP
  entry on a non-picture AU;
- a pts that is not unique over all AUs;
- `leading_skipped` above the picture count, or a time base that is not positive;
- shots that are empty, do not start at 0, do not rise, start beyond the pictures, or have an L1
  code above 4095;
- coverage that is empty, unsorted, overlapping, beyond the pictures, or off shot boundaries;
- digests that are not 64 lowercase hex digits;
- a composer whose luminance mapping differs from `analysis.luminance_mapping` (8.1 needs `pq`);
- an `rpu` that `RpuBuilder::new` refuses, so a parsed manifest builds every shot;
- a `look` with a column that has not one entry per shot, an empty name, no trims, shots that
  carry different blocks, `l1_policy` `rpu-bin`, a CM v2.9 `rpu`, or a shot that
  `RpuBuilder::shot_with_trims` refuses (an L3 offset outside -2048 to 2047, a code above 4095, an
  L8 target that is no preset display, a repeated target, more than 5 L8 or more than 8 L2
  targets with the defaults), so a parsed manifest builds every shot with its trims.

`AuMatcher` also reads a live manifest and then has one more verdict, `AuVerdict::Pending`
([`LIVE_MANIFEST.md`](LIVE_MANIFEST.md#matching)). A playback manifest never gives it.

`check_source`, `check_track` (CodecPrivate digest, width, height, time base) and
`check_composer` cover the candidate and track steps below. SHA-256 is not computed in the crate:
the producer and the player compute the digests and compare hex strings.

The player then follows these steps:

1. **Candidate.** Size, both chunk digests and `lookup_key` match.
2. **Track.** The file has one video track, and its CodecPrivate digest and time base match. The time base must agree
   with the player's TimestampScale. Times are compared as raw ticks (cluster timecode plus block
   timecode), never as rounded microseconds.
3. **Per AU.**
   - Find the AU by its pts. An unknown pts rejects the manifest.
   - The size must match, and an IRAP AU's CRC must match.
   - While reading is continuous, the decode index must be the previous one plus 1.
   - After a seek or reset the matcher waits for an IRAP. AUs before it get no manifest L1 and
     carry the player's fallback RPU (Media3 normally drops them); their pts and size are still
     checked. The first IRAP is validated in full, and continuity applies from there on.
4. **Shot.** The presentation index p is the pts rank. The shot is the last one with
   `start ≤ p`, and `scene_refresh` is set only when `p == start` (mkvdovi parity). The AU's RPU
   is the shot's L1 with its trims (`shot_trims`), which are empty without a look.
   A non-picture AU, and a picture outside the coverage, get the fallback
   (`AuVerdict::Fallback`); an injected AU also carries its range's quality class.
5. **Mismatch.** Any mismatch rejects the manifest for the rest of the playback, also across
   resets, with a stable reason code: 1 unknown pts, 2 size, 3 CRC, 4 order, 5 laced, 6 past the
   end. How the player moves to its fallback inside a shot is its own policy (fork DESIGN 2.2).

## Not decided here

- How the player fetches the manifest and caches it (fork DV4.1).
- How the player hands over to its fallback in the middle of a shot. With B-frames this is a
  presentation-order window (fork DESIGN 2.2).
- HDR10 fallback RPUs in the player before its static 8.1 provider exists (fork DV3.3).
- How the player turns a carried look off for A/B tests and what it logs (fork DV4; owner,
  2026-12-08: a hidden adb setprop). Manifests made before the look are not made again (owner,
  2026-12-08), so the player meets both kinds.
- How version 2's curve-mapped L1/L3 (P16.6, P14) relates to the version 1 look. An RPU has one
  L3 block, so a shot cannot carry both L3s; P16.6 decides which wins or whether they exclude
  each other, and a version 2 reader still reads a version 1 `look`.
- A look for HLG (Profile 8.4), and a look whose shots carry different blocks. mkvdovi writes
  neither; version 1 refuses the second.
