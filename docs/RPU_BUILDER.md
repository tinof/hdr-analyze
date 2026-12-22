# In-process RPU builders (`dovi_rpu_builder`)

`dovi_rpu_builder` builds Dolby Vision Profile 8.1 and 8.4 RPUs in-process, one complete RPU NAL
unit per access unit (AU). Its output is byte-identical to `dovi_tool generate` 2.3.4 for the same
configuration. It was made for the NuvioTV fork (`tinof/NuvioTV-Fork`, `ROADMAP.md` Appendix A,
steps DV2.1 and DV2.2). The fork adds an RPU to each AU during playback on a Shield TV Pro and
wraps this crate in a JNI staticlib; JNI, Gradle and APK code stay in the fork. mkvdovi uses the
same crate for the one definition of its `extra.json` and still runs `dovi_tool generate`
(switching it to in-process generation is an owner decision, tied to ROADMAP P10.3). Roadmap
step: E16.1. The playback manifest that carries measured shots to the fork is designed in
[`PLAYBACK_MANIFEST.md`](PLAYBACK_MANIFEST.md) (P15).

## Constraints

- Pure Rust: no FFmpeg, no CUDA, no process calls and no file I/O in the API. It builds for
  `aarch64-linux-android` (CI job `rpu-builder`: `cargo check --target aarch64-linux-android -p
  dovi_rpu_builder`; a check needs the target's std only, not the NDK).
- Nothing panics on caller input. This workspace's release profile has `panic = "abort"`, but that
  covers only its own binaries: a consumer's profile decides what a panic does, and an FFI caller
  (the fork's JNI layer) still wraps every call in `std::panic::catch_unwind`, which catches a panic
  under `panic = "unwind"`. Every refusal is an `Error`. That includes the inputs on which the
  `dolby_vision` 3.4 crate itself panics:
  - a composer the crate's writer cannot write. `dovi84_composer::check_mapping_writable` checks
    every index the writer touches, and the polynomial piece with `poly_order_minus1 == 0` and
    `linear_interp_flag` set, which the writer answers with `unimplemented!`
    (`rpu_data_mapping.rs:229`).
  - a metadata block of a level the RPU's CM version cannot carry (the crate's `unreachable!` in
    `VdrDmData::replace_metadata_block`).
  - an HDR10+ payload without the selected peak (`dovi_tool` unwraps it).
- `RpuBuilder::new` refuses every value that a later write would refuse, as `Error::OutOfRange`:
  more than 8 trim targets with distinct PQ codes (`MAX_TRIM_TARGETS`; the crate merges targets
  that share a code), an L5 offset above 8191, an L6 field above 10 000
  (`Level6::MAX_VALUE`), L9 `source_primary_index` 255, L11 `content_type` above 15, and an 8.1
  source range above 4095. It also refuses an empty or inverted 8.1 source range, which the crate
  would write. The limits are the crate writer's own `validate` checks, run in `new`; `new` then
  writes the base RPU once as a backstop. So a builder that exists writes every shot, and
  `Error::Rpu` from any call is an internal failure, not bad input. `Error::code` gives each variant
  a stable number for JNI (1 to 7; 7 is `Rpu`). Before E16.2, `new` accepted these values and every
  `write` failed with `Error::Rpu` (NuvioTV fork review, 2026-10-23).
- `RpuBuilder::shot_with_trims` refuses trims the same way, never clamps them: an L3 or L8 under
  CM v2.9 as `Error::BlockLevel`; as `Error::OutOfRange` a code above 12 bits, an L3 offset outside
  -2048..=2047, a repeated L2 target or L8 target display index, more than 8 distinct L2 targets
  with the defaults, more than 5 L8 (`MAX_L8_TRIMS`), and an L8 on a target display that is not a
  preset. So a shot that exists writes every AU. `RpuParams::extra_json` applies the same checks.
- The builders never parse an RPU from outside. A later entry point that rewrites a source RPU
  (the fork's DV7.3, `scene_refresh_flag` cleared on a borrowed RPU) needs the E15.1 pre-scan
  first and belongs next to the builder, not inside it.
- `rust-version` 1.88 (the `dolby_vision` 3.4 minimum); `hdr10plus` is pinned to `=2.1.5`, the
  version in dovi_tool 2.3.4's lock, without its `json` feature.

## API

| Item | What it is |
|---|---|
| `RpuParams` | Everything but L1: `Profile::P81 { source_range }` or `Profile::P84 { composer }`, `CmMetadata` (`V29`, or `V40` with the L9/L11 config and the trim targets), `Level6`, optional `Level5`, `l1_avg_pq_cm_version` |
| `RpuParams::extra_json(shots)` → `Result<Value>` | The `extra.json` mkvdovi writes (one definition with the builder); refuses the trims `shot_with_trims` refuses |
| `ExtraShot { start, duration, l1, trims }` | One shot of `extra.json`; `trims` is a `ShotTrims`, so the type is no longer `Copy` |
| `RpuBuilder::new(&params)` | The base RPU, once per params (`DoviRpu::profile81_config` / `profile84_config`, then the composer for 8.4); refuses values the RPU cannot carry (`Error::OutOfRange`) |
| `RpuBuilder::shot(L1)` → `ShotRpu` | The base with one shot's L1, clamped as `dovi_tool` clamps it, once per shot |
| `RpuBuilder::shot_with_trims(L1, &ShotTrims)` → `ShotRpu` | `shot` plus the shot's trims, applied as `dovi_tool generate` applies a shot's `metadata_blocks`; empty trims give exactly `shot` |
| `ShotTrims { l3, l8, l2 }` | A shot's trims as raw 12-bit codes: `Option<L3Offsets>`, `Vec<L8Trim>` (CM v4.0), `Vec<L2Trim>`; the default is empty |
| `L3Offsets::NEUTRAL`, `L3Offsets::from_signed`, `L8Trim::neutral`, `L2Trim::neutral` | Neutral trims (code 2048), and L3 offsets from signed PQ codes |
| `MAX_L8_TRIMS`, `is_preset_target_display` | The L8 limit (5); the preset target displays an L8 may name (mkvdovi `--verify` uses the same rule) |
| `ShotRpu::write(scene_refresh)` | One NAL unit, once per AU |
| `build(&params, L1, scene_refresh)` | All three in one call |
| `L1 { min_pq, avg_pq, max_pq }` | 12-bit PQ codes; `L1::clamped(CmVersion)` is the generator's clamp |
| `HlgComposer::{Preset, Bt2100, Canary { offset }}` | 8.4 composers; `HlgComposer::canary()` is the P8 canary at its default offset |
| `Hdr10PlusFrame::parse(payload)`, `.l1(peak, cm)`, `.scene_key()` | One HDR10+ payload → L1, and the key `dovi_tool`'s scene rule compares |
| `Hdr10PlusHold` | That rule over frames in presentation order: `(L1, scene_refresh)` per frame |
| `hdr10plus_l1(payload, peak, cm)` | `parse` then `l1` |
| `STATIC_84_L1`, `STATIC_84_L1_AVG_CM_VERSION`, `static_84_params(composer)` | A static HLG → 8.4 RPU |
| `source_range_81`, `source_range_84`, `nits_to_pq_code`, `Level6::from_nits`, `DEFAULT_*` | The pieces of mkvdovi's configuration, shared |
| `Level6::clamped()`, `Level6::MAX_VALUE`, `MAX_TRIM_TARGETS` | Caps every L6 field at 10 000, for values from a stream's SEI messages (MaxCLL 65535 is common there and often means "not measured"; a caller that reads it as unknown passes the defaults instead); the trim target limit |
| `Error`, `Error::code()` | Every refusal; a stable integer per variant for JNI |

### Byte contract

`ShotRpu::write` returns the HEVC NAL unit header `0x7C 0x01` (`UNSPEC62`, `RPU_NAL_HEADER`)
followed by the RPU payload with emulation prevention applied: no start code and no length
prefix. The caller adds the framing of its container (an Annex B start code, or a length
prefix). The CRC and emulation prevention are done by the `dolby_vision` crate on every write, so
a changed field is always a newly written RPU, never a patch of escaped bytes. `dovi_tool`'s
`RPU.bin` stores each RPU as `00 00 00 01` followed by the same NAL without its first two bytes.

### Per-AU use

```rust
let builder = RpuBuilder::new(&params)?;   // once per title (or per params change)
let mut shot = builder.shot(l1)?;          // once per shot; shot_with_trims(l1, &trims) for trims
let first = shot.write(true)?;             // the shot's first AU: scene refresh
let next = shot.write(false)?;             // every other AU of the shot
```

`write` sets `scene_refresh_flag` explicitly on every call. `dovi_tool` sets it on the first frame of
each shot only. Not supported: `long_play_mode` (scene refresh on every frame: pass `true` instead)
and per-frame edits inside a shot (build another shot). Which AU starts a shot, and holding the
shot's L1 for the rest of it, is the caller's job.

An L8 trim is written with length 10: mid contrast, clip trim and the vector fields are not
written. The builder writes no L10, so an L8 must name a preset target display. A neutral L3
gives the same RPU as none, but `Some(L3Offsets::NEUTRAL)` adds an L3 block to `extra.json`.
mkvdovi passes the trims of its `--look` ([`LOOK.md`](LOOK.md)); under `--look off` they are empty.
A playback manifest carries the same trims as its `look`.

### Defaults

`RpuParams` carries the values mkvdovi writes for the same source; mkvdovi builds its
`extra.json` from it (`mkvdovi/src/metadata/rpu_config.rs`, `generate_extra_json`).

| Field | mkvdovi default |
|---|---|
| CM version | V40 (`CmMetadata::mkvdovi_default`); V29 under `--cm-version v29` (no default blocks) |
| L2 | One neutral trim (all 2048) per `--trim-targets` value, default 100, 600, 1000 nits |
| L9 / L11 | `CmV40Config::default()`: BT.2020 primaries (2), content type movies (1), reference mode off |
| L3 / L254 | Under CM v4.0 only, not in `extra.json`: `VdrDmData::from_generate_config` starts from `CmV40DmData::default_safe()`, which adds a neutral L3 (offsets 2048) and L254 (`cmv402_default`: DM mode 0, version index 2); the default blocks replace its L9 and L11 only. `dovi_tool generate` writes the same |
| L6 | From the source; when it states none, 1000 / 0.005 nits mastering, MaxCLL 1000, MaxFALL 400 (`Level6::mkvdovi_default`) |
| 8.1 source range | `source_range_81` of the mastering display; `None` (the generator's L6 lookup) when implausible |
| 8.4 source range | Always the preset's 62..3079 |
| `l1_avg_pq_cm_version` | V29 with measured L1 (an analyzer sidecar, 8.1 and 8.4), the CM version otherwise (HDR10+ under `--hdr10plus-l1 hdr10plus`) |

`extra_json` writes `l1_avg_pq_cm_version` with shots (as mkvdovi always has) or when it differs
from the CM version. That keeps the `extra.json` of `--hdr10plus-l1 hdr10plus`, which never stated it, byte-identical.

## HDR10+ → L1

The arithmetic is ported from dovi_tool 2.3.4 (`src/dovi/generator.rs`,
`parse_hdr10plus_for_l1`). min is 0. avg is the average maxRGB in nits, max is the selected peak in
nits, and both are rounded to whole nits before the PQ conversion. Then comes
`ExtMetadataBlockLevel1::from_stats_cm_version` with the RPU's L1 average floor. Peak sources:
`histogram` (the highest percentile value), `histogram99` (the last percentile), `max-scl`,
`max-scl-luminance`; the same four mkvdovi offers.

**Input bytes.** `payload` is the payload of one `user_data_registered_itu_t_t35` SEI message as an
RBSP (emulation prevention bytes removed), starting at the country code `0xB5`. These are the bytes
`hdr10plus_tool extract` reads. A payload without the HDR10+ T.35 identity (country `0xB5`,
provider `0x003C`, provider-oriented code 1, application 4 version 1) is `Error::NotHdr10Plus`:
`hdr10plus_tool` skips such messages. The others must pass `Hdr10PlusMetadata::validate`, which
`hdr10plus_tool` runs by default and which accepts one processing window only.

**Scenes.** `dovi_tool` takes L1 from the first frame of each scene `hdr10plus_tool` found, and
`hdr10plus_tool` starts a scene when a frame's metadata differs from the previous frame's in
presentation order (`compute_scene_information`). `SceneKey` holds exactly the compared fields:
- the average maxRGB, the percentile distribution and MaxSCL
- the number of windows
- the targeted system display maximum luminance
- for profile B, the Bezier curve

`fraction_bright_pixels` is not compared. To reproduce `dovi_tool`:
- When the key changes, take that frame's L1 and write it with `scene_refresh: true`.
- Otherwise hold the L1 and write `false` (`Hdr10PlusHold`).
- A scene can start with the same L1 as the previous one: a Bezier-only change, or values that
  round or clamp to equal codes. The scene refresh still goes out.
- `Hdr10PlusHold::reset` makes the next frame start a scene. Whether a seek starts one is the
  caller's policy. `dovi_tool` sees no seeks, so its behaviour (the fork's default, mkvdovi
  parity) is no scene refresh in the middle of a shot.
- `hdr10plus_tool` compares the Bezier curve only when every frame of the file is profile B. This
  key compares it whenever the frame is, so the two differ only for a stream that mixes profiles.

**Order and gaps.** The rule runs in presentation order, so a player that sees AUs in decode
order reorders first. An injector that writes each AU's RPU as it reads the AU, in decode order,
cannot always know whether that AU starts a scene: with B-frames the previous frame in
presentation order may not have been read yet. Without buffering to presentation order, the L1 of
each scene still matches `dovi_tool`, but the AU that carries the scene refresh can differ. An AU without a payload gets no L1 from this crate. `hdr10plus_tool` (like
FFmpeg) gives it the previous payload in decode order, before reordering, and that is what
`dovi_tool` sees. Not covered: `--hdr10plus-l1 hybrid`, mkvdovi's HDR10+ default (the analyzer's cuts and averages), HDR10+
together with a reused measurement sidecar, and multi-window payloads.

## Static Profile 8.4

A new policy, not a port: mkvdovi refuses HLG without L1 measured through the selected composer
(`metadata::dv_profile_for`), and that rule is unchanged. The library's static L1 (owner decision,
2026-10-22):

- **max 3079** (about 1000 nits): the 8.4 source-range ceiling, the peak of a 1000-nit HLG system,
  not a measured value. The 65 measured scenes of the four HLG development cuts peak at 2293 to
  3079, 36 of them at 3079.
- **avg 1283** (about 11.8 nits): the frame-weighted mean of the measured scene averages of the four
  HLG development cuts. The runs used `--hlg-composer bt2100` (`dovi84-bt2100-v1-spec420`), accurate
  sampling and CUDA, over 9160 frames:

  | Cut | Scene average |
  |---|---|
  | Wimbledon 2024 final rally | 874.9 |
  | Green Planet tropical canopy | 1377.1 |
  | Glastonbury 2025 Supergrass stage | 1511.9 |
  | UCL Bayern–PSG match action | 1528.2 |

  The pooled mean is 1282.67, rounded to 1283. Evidence is in
  `~/mkvdovi-work/e16-1-2026-10-22/static-avg/`. Four cuts, mostly sport, so this is a conservative
  middle value, not a model of HLG content.
- **min 0**.
- **`l1_avg_pq_cm_version` V29**, as for every measured 8.4 RPU mkvdovi delivers. The average is
  above both floors (819 and 1229), so the choice changes no value.

`static_84_params(composer)` gives the rest: CM v4.0 with mkvdovi's default blocks, the default L6
an HLG source gets, and no L5. As in every CM v4.0 RPU (see Defaults), the static 8.4 RPU also
carries the neutral L3 and the L254 that `CmV40DmData::default_safe()` adds. The fork's DV3.2 gate
(the canary turns green through the app's own conversion) uses
`static_84_params(HlgComposer::canary())` with `STATIC_84_L1`.

## Playback manifest

`dovi_rpu_builder::manifest` is the playback manifest of [`PLAYBACK_MANIFEST.md`](PLAYBACK_MANIFEST.md)
(ROADMAP P15.2): `PlaybackManifest::{parse, to_json, validate}`, the `RpuParams` `rpu` object
(`to_manifest_json`, `from_manifest_json`), `crc32` (CRC-32/ISO-HDLC, as `java.util.zip.CRC32`), and
`AuMatcher`. `AuMatcher::new(&manifest)` runs `validate()` first and returns `Result`, so a
hand-built invalid manifest is `Error::Manifest`, not a panic. A player feeds
`AuMatcher::next(pts, bytes, laced)` each AU in decode order and calls `reset()` at a seek; `AuVerdict::Inject { l1, scene_refresh, shot, .. }` goes to
`RpuBuilder::shot_with_trims(l1, manifest.shot_trims(shot).unwrap())` and
`ShotRpu::write(scene_refresh)`. `PlaybackManifest::shot_trims(shot)` returns the look's trims
(`ManifestLook`, the optional `look` key, ROADMAP WS4.8), empty trims for a manifest without a look,
and `None` only past the last shot; empty trims give exactly `RpuBuilder::shot(l1)`.
`PlaybackManifest` has the field `look: Option<ManifestLook>` (`ManifestLook { name, shots }`, one
`ShotTrims` per shot); a manifest built by struct literal sets it, `None` for none. `validate()`
builds every shot with its trims. A parse refusal is `Error::Manifest` (code 8); a matcher rejection
carries a `RejectReason` with its own stable code. `tests/manifest_params.rs` shows that RPUs built
through a parsed manifest equal every non-canary `dovi_tool` fixture byte for byte, and that the
trim fixtures, whose shots carry different blocks, are refused as a look.
`Producer` has `rpu_bin_sha256` (P15.4): set, with null sidecar fields, exactly when `l1_policy` is
`rpu-bin`; a measured manifest omits the key, and `validate()` refuses any other combination.

### Live manifest

The same module reads and writes the manifest in chunks while the analysis still runs (P15.6). The
format, the chunk rule and the verdict table are in [`LIVE_MANIFEST.md`](LIVE_MANIFEST.md).

| Item | What it is |
|---|---|
| `LiveHeader`, `LiveChunk` | The two documents: `parse`, `from_value`, `validate`, `to_json` |
| `LiveManifest::new(header)` | A live manifest without a chunk |
| `LiveManifest::append(&chunk)` → `Result<Append>` | Adds the next chunk, or refuses it and changes nothing; `Append` says what was added |
| `Error::LiveChunkHeld`, `Error::LiveChunkGap` | A repeated chunk (code 9) and a chunk after a missing one (code 10) |
| `LiveManifest::{header, covered_to, next_chunk, is_complete, shots, shot_trims}` | What the chunks say so far; `check_source`, `check_track` and `check_composer` as for a playback manifest |
| `LiveManifest::cut_chunk(..)` → `Result<LiveChunk>` | The producer's next chunk, the same however many rows its decoder has read |
| `LiveManifest::matches_playback(&playback)` | Refuses a complete live manifest that differs from the finished one, and names the first difference |
| `AuMatcher::from_live(manifest)`, `AuMatcher::append(&chunk)`, `AuMatcher::live()` | The matcher owns the live manifest and takes its chunks during playback |
| `AuVerdict::Pending`, `AuMatcher::skip_pending()` | No answer yet: ask again after a chunk, or go on and join again at an IRAP |

## Composers

`HlgComposer::Preset` and `Bt2100` are `dovi84_composer::Composer::Preset` and `Bt2100V1`. `Canary`
is the P8 playback canary: bt2100 with both chroma MMR constants shifted by `round(offset * 2^23)`,
default −1/16 (green). `dovi84_composer::canary_mapping` is the one place the shift lives;
`tools/fit_hlg_composer canary-rpu` uses it too. The canary is not a `Composer` variant:
mkvdovi's `--hlg-composer` does not offer it, no analyzer measures through it, and no mkvdovi
output changes. The library's canary bytes equal `fit_hlg_composer canary-rpu` applied to its own
bt2100 output (fixtures `p84_canary_shots` and `static_84_canary`).

## Verification

- **Fixtures** (`dovi_rpu_builder/tests/fixtures`, written by `make_fixtures.sh`):
  - every expected RPU comes from `dovi_tool` 2.3.4, and for the bt2100 and canary composers also
    from `fit_hlg_composer`
  - the cases: 8.1 with shots (V40 with the V29 floor, V40 with the V40 floor, V29), 8.4 preset,
    bt2100 and canary, static 8.1, static 8.4 bt2100 and canary, and two synthetic HDR10+
    sequences for every peak source under V29 and V40, and per-shot trims (`p81_v40_trims`,
    `p81_v29_trims`, `p84_preset_trims`)
  - the HDR10+ sequences cover both sides of the scene rule: a held frame, a
    `fraction_bright_pixels`-only change, a luminance change, a change that rounds to the same L1,
    two frames that clamp to the same L1, and a Bezier-only change
  - `tests/dovi_tool_fixtures.rs` compares the builders with them without running a tool
- **Live** (`tests/dovi_tool_live.rs`): writes today's `extra.json`, runs `dovi_tool generate`,
  and compares. It prints `Skipping` without dovi_tool 2.3.4, which the test gate counts as a
  failure; CI installs the pinned version.
- **Equivalence** (`tools/rpu_builder_check`, outside the workspace): `extra_json` read the way
  `dovi_tool` reads a config (serde, `fixup_l1`, `generate_rpu_list`), over 96 parameter
  combinations, plus a grid of trim variants per profile and CM version. It also checks that
  `dovi_tool` and the builder both refuse an L8 under CM v2.9; `dovi_tool` would drop an L3 there
  silently, so the builder refuses it. It lives outside the workspace because `hdr10plus/json`
  and `dolby_vision/serde` turn on `serde_json/preserve_order`, which would reorder mkvdovi's
  `extra.json` keys in every workspace test build.
- **Real HDR10+ content** (local evidence, `~/mkvdovi-work/e16-1-2026-10-22/hdr10plus/`): the
  eight HDR10+ development cuts:
  - `rpu_builder_check payloads` (the stream's SEI payloads, ordered as `hdr10plus_tool` orders
    them) against `dovi_tool generate --hdr10plus-json`, per peak source and CM version
  - the parsed values against the JSON
  - the scene starts against `SceneInfoSummary`
- **mkvdovi unchanged**: the byte-exact `extra.json` tests in `mkvdovi/src/metadata/tests.rs`. The
  HDR10+ and CM v2.9 goldens were captured from the code before the move. On the development
  corpus, `scripts/rpu-baseline.sh compare --require-identical-l1` and `sha256sum` of `RPU.bin`
  ran against the nine 0.7.0 baselines.

Regenerate the fixtures after a deliberate change with `dovi_rpu_builder/tests/fixtures/make_fixtures.sh`
(it checks the dovi_tool version), and explain the reason in the PR.

## Library plan

Roadmap item P16 (owner direction, 2026-11-14): hdr-analyze is the library that players link. A
player gets a Rust API and a C ABI. Player code (JNI, Media3, the RPU injector) stays in the
NuvioTV fork, and this repository builds no playback engine. Nothing in this section is built yet.

**What is a library today.** `dovi_rpu_builder` (this document) and its manifest reader. The fork
wraps them in its own JNI `cdylib` (`native/rpu_builder`, `libnuvio_rpu.so`) and pins a commit of
this repository by `rev`. The measurement is not a library: `hdr_analyzer_mvp` is a binary crate
bound to FFmpeg, so no player can reuse the per-frame statistics, the HLG decode, the shot
aggregation or the scene detector.

**Steps, and the fork step each one serves** (fork `ROADMAP.md` Appendix A, read on its
`perf/shield-pass` branch on 2026-11-14):

| Step here | What | Fork step |
|---|---|---|
| P16.1 | Analysis core as a lib crate: plain planes in, frame statistics and shot L1 out | DV2.5 |
| P16.2 | C ABI for the builder and the manifest reader | the fork's deferred combined staticlib (DV2) |
| P16.3, P16.7, P16.8 | Versioning: decided, then the split, then crates.io | the fork's `rev` pin |
| P16.4 | Decimation error table | DV1.5 |
| P16.5 | Causal scene detector | DV2.6 |
| P16.6 | Playback manifest version 2: per-shot reshaping and per-AU RPUs | DV4.12, DV7.8 |

Fork steps that name this repository and have no step here yet:

- DV4.2, a server mode that analyses a URL from a random-access point and streams finished shots.
  It needs the fork's DV4.4 first.
- DV4.10, a static 8.1 RPU from MaxCLL and MaxFALL. The fork's step decides where the heuristic
  lives; E16.1 left it out of this crate.
- DV7.6, fixed-pixel 8.1 test clips (identity, a chroma canary, an L1 pulse). The fork cites WS6.7,
  an ID this roadmap does not have. WS6.10 covers the pulse; the 8.1 canary needs new code
  (`canary-rpu` takes only bt2100 8.4). The owner decides whether it becomes a step.

**C ABI shape.** `libdovi` is the model: the `dolby_vision` crate has a `capi` feature and is built
with [cargo-c](https://crates.io/crates/cargo-c) (`cargo cinstall`), which gives a header, a
pkg-config file and the library. Two constraints are known:

- The fork found that a second Rust staticlib next to `libdovi.a` fails to link under fat LTO with
  `duplicate symbol: rust_eh_personality` (its `docs/dv-conversion/DESIGN.md` 2.7). So the C ABI
  ships as one shared library, or as one staticlib that also holds `dolby_vision`'s C API.
- No call may unwind into C. The crate already returns an `Error` for every refusal; the C layer
  wraps each entry point in `catch_unwind` and maps `Error::code`. That catches a panic only under
  `panic = "unwind"`, and this workspace's release profile aborts, so the C library needs a build
  profile that unwinds, or must accept that a panic ends the host process. P16.2 decides, and its
  test runs on the library as shipped: `cargo test` always unwinds and proves nothing here.

**Versioning.** The five shipped crates carry one version ([`RELEASING.md`](RELEASING.md)), and the
library crates are `publish = false`. The owner decided on 2026-11-14 that the library
crates get their own version line, git tags and an unstable-first C ABI:
[`RELEASING.md`](RELEASING.md) "Library crates". Until the split (P16.7) a consumer pins a commit.

**Licence.** This repository is MIT, as `libdovi` is, so a GPL or LGPL player can link it. Code
from an LGPL or GPL project (AetherEngine, the fork) does not come back into this repository; a
method can be described and reimplemented.
