<p align="center"><img src="assets/readme/hero.svg" width="100%" alt="HDR-Analyze: the SMPTE ST 2084 PQ transfer curve plotted over luminance in nits with a scene's L1 minimum, average and maximum marked on it. Converts HDR10, HDR10+ and HLG video to Profile 8.1 or 8.4 Dolby Vision MKVs without re-encoding."></p>

# HDR-Analyze

[![CI](https://github.com/tinof/hdr-analyze/actions/workflows/ci.yml/badge.svg)](https://github.com/tinof/hdr-analyze/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/tinof/hdr-analyze)](https://github.com/tinof/hdr-analyze/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Rust](https://img.shields.io/badge/rust-stable-blue.svg)](https://github.com/rust-lang/rust)

**Add dynamic Dolby Vision metadata to HDR10, HDR10+, and HLG MKV files without re-encoding.**

Your video stream is copied bit for bit. `hdr_analyzer_mvp` measures brightness and scene cuts straight from the MKV, and `mkvdovi` packages a Profile 8.1 or 8.4 Dolby Vision MKV in one command.

## Highlights

- **Lossless video copy:** Never re-encodes. Your HEVC video stream stays bit-identical, with Dolby Vision Profile 8.1 (HDR10, HDR10+) or Profile 8.4 (HLG) metadata added.
- **No huge intermediate files:** Measures decoded frames straight from the compressed MKV. No ProRes or raw video export needed.
- **GPU speed with your own card or a rented one:** Runs at 325 to 570 fps on 4K video with an RTX 4070. Without an NVIDIA GPU, you can [rent one](#without-an-nvidia-gpu), billed by the second. One 4K episode ran at 314 fps on a rented A10. With your own card, the Linux x64 and Windows x64 release builds include GPU support and need only an NVIDIA driver (R560 or newer).
- **Works everywhere on CPU:** Runs on Linux, macOS (Intel Macs build it from source), and Windows with no GPU required, and falls back to CPU automatically. Measuring a 4K movie on a CPU can take hours.
- **Reuses existing HDR10+ metadata:** Combines HDR10+ scene cuts and peaks with pixel analysis, or converts from HDR10+ metadata alone (`--hdr10plus-l1 hdr10plus`).
- **Inspect and repair existing Dolby Vision:** Audit RPUs with `mkvdovi inspect`, convert Profile 7 MEL to Profile 8.1, or rebuild metadata with `--mdfix`.
- **Playback manifests without remuxing:** Export a `.dvmanifest.json` sidecar with `mkvdovi manifest` for compatible players without rewriting the MKV.
- **Safety checks built in:** Refuses unsupported files upfront, checks output frame counts and video timestamps, and resumes interrupted runs automatically.
- **Open measurements:** Published accuracy figures and known gaps live in the repository so you can check every number against the code.

## Quick start

Install the latest release binaries on Linux or macOS:

```bash
curl -fsSL https://github.com/tinof/hdr-analyze/releases/latest/download/install.sh | bash
```

On Windows, download the zip from the [latest release](https://github.com/tinof/hdr-analyze/releases/latest) and keep the bundled FFmpeg DLLs next to the `.exe` files. An untested PowerShell script (`install.ps1`) is also attached ([details](docs/INSTALLATION.md)).

Convert a movie and keep the original file:

```bash
mkvdovi movie.mkv --keep-source
```

The Linux x64 and Windows x64 release builds find and use your NVIDIA GPU automatically. If you have none, [rent one for the slow part](#without-an-nvidia-gpu).

Other common commands:

```bash
# Inspect HDR and Dolby Vision metadata in a file
mkvdovi inspect movie.mkv

# Rebuild dynamic metadata on an existing Profile 8.1 or MEL Dolby Vision file
mkvdovi movie.mkv --mdfix

# Write a playback manifest sidecar without remuxing the MKV
mkvdovi manifest movie.mkv
```

> **The source file is deleted after a successful conversion** unless you pass `--keep-source`.
> Inputs that already carry Dolby Vision, plus all `--mdfix` and `manifest` runs, always keep the source.

`mkvdovi` needs `ffmpeg`, `mkvmerge`, [`dovi_tool`](https://github.com/quietvoid/dovi_tool/releases) 2.3.2 or newer (2.3.4+ recommended), and `mediainfo` (recommended) or `ffprobe` on `PATH`. HDR10+ inputs also need [`hdr10plus_tool`](https://github.com/quietvoid/hdr10plus_tool/releases).

<details>
<summary>External tools and build-from-source details</summary>

`mkvdovi` checks for every tool below at startup except `hdr10plus_tool`:

| Tool | Needed for |
|---|---|
| `ffmpeg` | Every conversion |
| `mkvmerge` (MKVToolNix) | Final MKV packaging |
| [`dovi_tool`](https://github.com/quietvoid/dovi_tool/releases) 2.3.2+ | RPU generation and inspection (2.3.4+ reads MKV directly) |
| `mediainfo` (recommended) or `ffprobe` | Stream metadata; `mediainfo` supplies L6 and L9 source values |
| `ffprobe` (ships with FFmpeg) | Verifies output video timestamps match the source |
| [`hdr10plus_tool`](https://github.com/quietvoid/hdr10plus_tool/releases) | HDR10+ inputs (missing tool fails HDR10+ conversion) |

HDR10+ conversions also run the bundled `hdr_analyzer_mvp`. Without a matching analyzer, `mkvdovi` falls back to HDR10+ metadata alone with a warning.

To build from source, run `cargo build --release --workspace`. For NVIDIA GPU support from source, run `cargo build --release -p hdr_analyzer_mvp --features cuda`. Per-OS dependencies and FFmpeg dev library setup live in [docs/INSTALLATION.md](docs/INSTALLATION.md).

</details>

### Without an NVIDIA GPU

Most of a conversion is spent measuring the brightness of every frame. The script `mkvdovi_modal.py` does that part on a rented NVIDIA GPU at [Modal](https://modal.com), a cloud service billed by the second. It uploads the movie to your own Modal account, fetches two small result files and deletes the upload. The conversion then runs on your computer.

**This needs a `mkvdovi` newer than the latest release, 0.9.0.** Until 0.10.0 is released, use a source checkout: install the [build requirements](docs/INSTALLATION.md#build-from-source), [uv](https://docs.astral.sh/uv/) and the tools listed above. From 0.10.0 on, the script is also a download on the [releases page](https://github.com/tinof/hdr-analyze/releases).

[Sign up at Modal](https://modal.com/signup), then set up once in the checkout:

```bash
# Build mkvdovi, then put target/release on your PATH
cargo build --release --workspace

# Connect this computer to your Modal account (opens the browser)
uvx modal token new
```

Convert a movie, with `mkvdovi` options after the file name:

```bash
uv run tools/modal_gpu/mkvdovi_modal.py movie.mkv --keep-source
```

Without `--keep-source`, a successful conversion deletes the source file here too.

A 57-minute 4K HDR10 episode of 9.4 GB took 11 minutes from starting the script to the result files. That includes 3 minutes of upload and a one-time setup of 90 seconds. It cost $0.10 on an A10 GPU. The conversion then took 18 minutes with `--verify` on an ARM server. Measuring the episode on that server's CPU would take about five and a half hours, estimated from 4 fps on a shorter clip.

A slow connection changes this. At 20 Mbit/s the upload alone would take about an hour, so renting saves little over a fast desktop CPU.

Modal's Starter plan includes [$30 of credit each month](https://modal.com/pricing) (read on 2026-12-19), which covers close to 300 such episodes. Set a [spend limit](https://modal.com/docs/guide/budgets) on Modal's Usage & Billing page to cap what you pay after the credit.

Setup steps, time estimates and error messages are in [docs/MODAL.md](docs/MODAL.md).

## Supported formats

| Input | Output | Re-encoded | Notes |
|---|---|---|---|
| HDR10 | Dolby Vision Profile 8.1 (CM v4.0) | No | Full scene and brightness analysis |
| HDR10+ | Dolby Vision Profile 8.1 (CM v4.0) | No | Hybrid analysis by default; `--hdr10plus-l1 hdr10plus` for metadata only |
| HLG | Dolby Vision Profile 8.4 (CM v4.0) | No | BT.2100-fitted composer by default; `--hlg-composer preset` optional |
| Dolby Vision Profile 7 MEL | Dolby Vision Profile 8.1 | No | Fast lossless conversion |
| Dolby Vision Profile 7 FEL | Refused (source kept) | – | Not supported ([plan](docs/FEL_PLAN.md)) |
| Profile 8.1 or MEL (`--mdfix`) | Profile 8.1 with rebuilt metadata | No | Rebuilds dynamic metadata; Profile 8.4 refused |

Flag details and input rules are in [docs/FORMAT_COMPATIBILITY.md](docs/FORMAT_COMPATIBILITY.md) and [docs/CLI_REFERENCE.md](docs/CLI_REFERENCE.md).

## How it works

`mkvdovi` copies your compressed HEVC video stream with `ffmpeg` while `hdr_analyzer_mvp` measures frame brightness and scene cuts. `dovi_tool` builds the dynamic metadata (RPU), `mkvdovi` injects it into the copied stream in process, and `mkvmerge` packages the final MKV. With Modal, only the measuring step leaves your computer.

```mermaid
flowchart LR
    SRC["Input MKV (HDR10, HDR10+, HLG)"]:::source
    ANA["Analyze brightness & scenes (CPU, NVIDIA CUDA or rented GPU)"]:::meta
    META["Build & inject Dolby Vision metadata"]:::pack
    OUT["Dolby Vision MKV (video untouched)"]:::result

    SRC --> ANA --> META --> OUT
    SRC --> META

    classDef source fill:#fed7aa,stroke:#c2410c,color:#1f2937
    classDef meta fill:#ddd6fe,stroke:#6d28d9,color:#1f2937
    classDef pack fill:#fde68a,stroke:#b45309,color:#1f2937
    classDef result fill:#a7f3d0,stroke:#047857,color:#1f2937
```

See [docs/MKVDOVI_PIPELINE.md](docs/MKVDOVI_PIPELINE.md) for the full stage-by-stage pipeline and resume behavior.

## Dolby Vision metadata (CM v4.0)

By default, `mkvdovi` writes Content Mapping v4.0 metadata into every generated Profile 8.1 and 8.4 RPU. Passing `--cm-version v29` switches to CM v2.9 (L1, L5, and L6 only, with no L2 and no CM v4.0 levels). Profile 7 MEL passthrough keeps its authored RPU unchanged unless you pass `--mdfix`.

Testing on an LG OLED C9 (Shield TV Pro, Dolby Vision Cinema) showed why CM v4.0 matters on a real display. When L254 is present, the TV runs its CM v4.0 pipeline and reads L8 and L3, not L2. Without L254 (CM v2.9), it reads L2 instead.

| Level | What it carries | How hdr-analyze produces it | Default | Inputs |
|---|---|---|---|---|
| **L1** | Per-scene minimum, average, and maximum brightness (12-bit PQ) | Measured per scene by `hdr_analyzer_mvp` (max-RGB mean and peak, noise-rejected minimum). HDR10+ hybrid pairs HDR10+ peaks with measured averages and minima (`--hdr10plus-l1 hdr10plus` uses HDR10+ metadata alone). `dovi_tool` clamps min ≤ 12, max ≥ 2081, and avg ≥ 819 (1229 for HDR10+ metadata only). | On | HDR10, HDR10+, HLG |
| **L2** | CM v2.9 display trims (target peak, slope, offset, power, chroma, saturation) | Written for `--trim-targets` (`100,600,1000` nits). All fields stay neutral (2048) except saturation on the 100- and 600-nit targets, which matches `--look`. Omitted under `--cm-version v29`. | On (CM v4.0) | HDR10, HDR10+ hybrid (look saturation); HLG, HDR10+ metadata-only (neutral) |
| **L3** | Per-shot signed offsets on L1 min, avg, and max | Under `--look auto` or `l3`, carries measured L1 min and max past the generator's clamps and raises avg to `max(avg, 595 + 0.51 × avg)` (within -2048..2047). Neutral (zero offsets) under `--look off` and on other inputs. | On (CM v4.0) | HDR10, HDR10+ hybrid (active); HLG, HDR10+ metadata-only (neutral) |
| **L4** | Temporal filtering and shot anchoring for L1 stability | Not written. Deferred because no open renderer reads L4 to validate it. `--mdfix` drops authored L4 and reports it. | Not written | None (kept on MEL passthrough) |
| **L5** | Active-area (letterbox / pillarbox) crop offsets in pixels | One stream-level union from seven crop probes across the middle 70% of the video. Full-frame video and HDR10+ metadata-only runs get zero offsets. Not per-scene. | On | HDR10, HDR10+ hybrid, HLG (measured); HDR10+ metadata-only (zero) |
| **L6** | Static mastering-display luminance and MaxCLL / MaxFALL | Read via MediaInfo. Missing or zero MaxCLL/MaxFALL are filled from analyzer measurements when all frames are analyzed (MaxCLL also needs full resolution). Warns and falls back to 1000 / 0.005 nits and 1000 / 400 when absent (usual for HLG). | On | HDR10, HDR10+, HLG |
| **L8** | CM v4.0 target-display trims (slope, offset, power, chroma, saturation) | Written per shot by `--look auto` or a look file for preset targets at 100 nits (index 1) and 600 nits (index 27): power (gamma lift) and saturation gain weighted by scene brightness, with other fields neutral. Mid contrast, highlight clipping, and 1000-nit trims are not written. | On (CM v4.0) | HDR10, HDR10+ hybrid |
| **L9** | Mastering-display color primaries (P3-D65, BT.709, BT.2020) | Auto-detected via MediaInfo (mastering metadata before container primaries), with a warned BT.2020 fallback and `--source-primaries` override. | On (CM v4.0) | HDR10, HDR10+, HLG |
| **L10** | Custom target-display definitions for non-preset L8 trims | Not written. Generated L8 trims target preset displays only (100 and 600 nits), which need no L10 block. `--verify` still checks L10 blocks on passed-through RPUs. | Not written | None (kept on MEL passthrough) |
| **L11** | Content type (`movies`, `game`, `sport`, etc.) and reference-mode flag | Set from `--content-type` (`movies` by default) and `--reference-mode` (`false` by default). | On (CM v4.0) | HDR10, HDR10+, HLG |
| **L254** | CM v4.0 marker (DM mode and version index) | Added by `dovi_tool` and `dovi_rpu_builder` for CM v4.0 (DM mode 0, version index 2). Tells displays to run CM v4.0 mapping. Omitted under `--cm-version v29`. | On (CM v4.0) | HDR10, HDR10+, HLG |

### The look (`mkvdovi --look`)

For HDR10 and HDR10+ inputs with measured shots, `mkvdovi --look <auto|l3|off|FILE>` defaults to `auto`. The owner picked this built-in formula in a blinded comparison of five RPU versions on an LG OLED C9 across three scenes of one HDR10 episode, after the plain conversion looked too dark.

- **L3:** Recovers measured L1 minimum and maximum past `dovi_tool`'s clamps, and raises dark-shot averages to `max(avg, 595 + 0.51 × avg)` (fitted to one retail CM v4.0 title's shipped metadata).
- **L8 (100- and 600-nit targets):** Applies a gamma lift (trim power) that raises mid-tones while leaving black and highlights in place, plus a small saturation gain. The C9 ignored 1000-nit L8 trims, so none are written.
- **L2 saturation:** Copies each target's saturation gain into the 100- and 600-nit L2 trims, keeping all other L2 fields neutral. CM v2.9-only displays get the saturation, though not the gamma lift.
- **Dark-scene lift:** Each shot's middle-frame light level (from sidecar v9) is smoothed across a seven-shot window (three neighbors on each side) so a scene keeps one look across cuts. A dark weight runs from 1 at 6 nits and below to 0 at 30 nits and above. At 600 nits, gamma lifts by `+0.10` in dark shots (`0` in bright shots) and saturation adds `+0.04` (dark) to `+0.06` (bright). At 100 nits, gamma lifts by `+0.10` (bright) to `+0.18` (dark) and saturation adds `+0.06`.
- **Other modes:** `--look l3` writes L3 alone with no L8 or L2 trims. `--look off` writes neutral L3 and neutral L2 trims (earlier releases' output). Passing a file path loads a version 1 JSON look file overriding the dark-weight thresholds and per-target gamma and saturation. An invalid or unreadable file warns and falls back to `auto`.

The look is CM v4.0 only. `--cm-version v29` and `--legacy-madvr-l1` disable the default look (and refuse an explicit look other than `off` at startup). HLG, Dolby Vision inputs (including `--mdfix`), and HDR10+ metadata-only runs get no look. `auto` and look files need sidecar v9 per-frame light levels (`hdr_analyzer_mvp` with `l1-sidecar-luminance`). Older measurements are re-analyzed, and an analyzer without light levels turns the default into `l3` with a warning.

When you pass `--verify`, `mkvdovi` checks every frame's L3, L8, and L2 against the planned look (or checks for no L8 and neutral L3 and L2 under `--look off`). Each conversion with a look writes a `<output stem>.look.json` record beside the output (or into `$MKVDOVI_RECORD_DIR`) holding the per-shot measurements, weights, and trim codes.

### Playback manifests

`mkvdovi manifest` runs the same `--look` phase (default `auto` for HDR10) and writes the per-shot L3, L8, and L2 trims into an optional `look` key in manifest version 1. A player using a current `dovi_rpu_builder` can apply those trims during live HDR10 to Dolby Vision 8.1 conversion, matching a remuxed conversion's RPUs. Players that predate the key (including the NuvioTV fork's current `dovi_rpu_builder` 0.8.0 pin) ignore it and keep writing L1 only until updated. HLG manifests and `manifest --rpu` imports carry no look. A labelled Dolby Vision Profile 8.1 or Profile 7 file with CM v2.9 RPUs gets the look manifest of its HDR10 base layer. Other Dolby Vision files, and Dolby Vision runs without a look, are refused; a final refusal exits with status 65.

For full details, see [docs/LOOK.md](docs/LOOK.md), [docs/PLAYBACK_MANIFEST.md](docs/PLAYBACK_MANIFEST.md), [docs/RPU_BUILDER.md](docs/RPU_BUILDER.md), and [docs/CLI_REFERENCE.md](docs/CLI_REFERENCE.md).

## Speed and accuracy

| Metric | Measured result | Source |
|---|---|---|
| 4K HDR10 GPU analysis | 325 to 570 fps (RTX 4070) | Full wall-clock run ([docs/PERFORMANCE.md](docs/PERFORMANCE.md)) |
| 4K HLG GPU analysis | About 490 fps (RTX 4070) | Full wall-clock run ([docs/PERFORMANCE.md](docs/PERFORMANCE.md)) |
| 4K HDR10 analysis on a rented GPU | 314 fps (A10 at Modal) | GPU run of one 57-minute episode, without the upload ([docs/PERFORMANCE.md](docs/PERFORMANCE.md)) |
| Synthetic peak accuracy | Within 0.25 of one 12-bit PQ code | Known-peak lossless clips ([docs/VALIDATION.md](docs/VALIDATION.md)) |
| Reference metadata (max-RGB peaks) | 12.8 codes high on average | Compared with Dolby reference metadata ([docs/VALIDATION.md](docs/VALIDATION.md)) |
| HDR10+ metadata alone (`--hdr10plus-l1 hdr10plus`) | 1-code median error (max 17) | Compared with Dolby v4 analyzer ([docs/VALIDATION.md](docs/VALIDATION.md)) |
| Scene detection | 13 of 14 cuts on Title A (24 emitted); 1 of 34 on near-static asset | ±1 frame on Title A ([docs/VALIDATION.md](docs/VALIDATION.md)) |

CPU and CUDA analysis produce bit-identical L1 metadata ([docs/CUDA_PIPELINE.md](docs/CUDA_PIPELINE.md)). That agreement confirms the two paths match, not that the measurements are exact. Conversions through Modal gave byte-identical Dolby Vision metadata to CPU-only ones on one HLG and one HDR10 clip. On two grainy real-content test clips, the default `max` peak estimator reads +74 and +93 PQ codes high against reference metadata. An opt-in estimator (`--peak-estimator`, see [docs/CLI_REFERENCE.md](docs/CLI_REFERENCE.md)) narrows that gap while work continues. Full reference comparisons and remaining gaps live in [docs/VALIDATION.md](docs/VALIDATION.md) and [docs/CM_ANALYZE_PARITY.md](docs/CM_ANALYZE_PARITY.md).

## Known limitations

- **Profile 7 FEL is not supported:** `mkvdovi` refuses FEL files and leaves them untouched. A lossless base-layer design is planned in [docs/FEL_PLAN.md](docs/FEL_PLAN.md), and `mkvdovi inspect` still identifies FEL.
- **Film grain sensitivity:** The default `max` peak estimator reacts to bright grain spikes. An opt-in estimator (`--peak-estimator`) is available, but not yet accurate enough to be the default.
- **NVIDIA-only GPU acceleration:** Hardware decode and GPU analysis use CUDA only. VAAPI and VideoToolbox fall back to CPU analysis. The rented GPUs at Modal are NVIDIA GPUs too.
- **Renting a GPU means uploading the movie:** The whole file goes to your own Modal cloud account. Modal needs a payment method on file there.
- **HLG Profile 8.4 player support:** Apple TV and LG TVs play Profile 8.4. Many other players ignore the RPU and play the HLG base layer.
- **Limited TV playback testing:** Physical display playback has been checked on one TV so far (an LG OLED C9 for HLG). Other displays and formats rely on measurement validation.
- **Independent measurement engine:** Output is format-compatible with Dolby Vision CM v4.0, built from this project's own measurements rather than Dolby's algorithm. Profile 5 output and XML export are not supported.

<details>
<summary>HLG Profile 8.4 measurement and composer details</summary>

HLG L1 is capped at the RPU's declared source range of about 1000 nits. Peaks are max-RGB of the full 8.4 decode (luma and chroma curves). By default, the RPU carries a composer fitted to the BT.2100 HLG-to-PQ conversion ([docs/HLG_COMPOSER.md](docs/HLG_COMPOSER.md)). `--hlg-composer preset` writes the `dolby_vision` crate's preset instead, which tints neutral greys slightly blue.

</details>

## Documentation

All guides below ship inside every release archive next to this README and are browsable [online](https://github.com/tinof/hdr-analyze/tree/main/docs).

| Document | What is in it |
|---|---|
| [Installation](docs/INSTALLATION.md) | Release archives, external tools, source builds, and CUDA setup |
| [Rented GPU (Modal)](docs/MODAL.md) | Setup, cost, time and privacy of measuring on a rented GPU |
| [CLI reference](docs/CLI_REFERENCE.md) | Every flag for `mkvdovi`, `hdr_analyzer_mvp`, and `verifier` |
| [Format compatibility](docs/FORMAT_COMPATIBILITY.md) | Supported inputs, HDR10+ mapping, `--verify`, and sidecar schemas |
| [Playback manifest](docs/PLAYBACK_MANIFEST.md) | Sidecar `.dvmanifest.json` format for players that skip remuxing |
| [Validation](docs/VALIDATION.md) | Accuracy benchmarks against synthetic clips and reference metadata |
| [Performance](docs/PERFORMANCE.md) | Throughput measurements and how to reproduce them |
| [CUDA pipeline](docs/CUDA_PIPELINE.md) | How GPU decode and analysis reach 325 to 570 fps |
| [Parity gaps](docs/CM_ANALYZE_PARITY.md) | Open measurement gaps compared to reference analyzers |
| [Technical reference](docs/TECHNICAL_REFERENCE.md) | Analyzer math, scene detection, and internal formats |
| [FEL plan](docs/FEL_PLAN.md) | Design plan for Profile 7 FEL without re-encoding |
| [Provenance](docs/PROVENANCE.md) | Independent clean-room origins and reference sources |
| [Roadmap](ROADMAP.md) & [Changelog](CHANGELOG.md) | Planned work and release history |

## Contributing

Issues and pull requests are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md). This is a personal open-source project shared under the MIT license with no support commitment. Run the CI checks locally before opening a PR:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Acknowledgements

quietvoid wrote [`dovi_tool`](https://github.com/quietvoid/dovi_tool), [`hdr10plus_tool`](https://github.com/quietvoid/hdr10plus_tool), and the MIT-licensed `madvr_parse` library. Video decoding uses [FFmpeg](https://ffmpeg.org/) via `ffmpeg-next`, and MKV packaging uses [MKVToolNix](https://mkvtoolnix.download/).

## License and notice

MIT. HDR-Analyze is an independent project, not affiliated with or endorsed by Dolby Laboratories; Dolby Vision is a Dolby trademark ([provenance](docs/PROVENANCE.md)). Current version: 0.9.0.
