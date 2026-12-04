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
- **Fast NVIDIA GPU analysis:** Runs at 325 to 570 fps on 4K video with an RTX 4070. Linux x64 and Windows x64 release builds include GPU support and need only an NVIDIA driver (R560 or newer).
- **Works everywhere on CPU:** Runs on Linux, macOS (Apple Silicon and Intel), and Windows with no GPU required, and falls back to CPU automatically.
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

`mkvdovi` copies your compressed HEVC video stream with `ffmpeg` while `hdr_analyzer_mvp` measures frame brightness and scene cuts. `dovi_tool` builds the dynamic metadata (RPU), `mkvdovi` injects it into the copied stream in process, and `mkvmerge` packages the final MKV.

```mermaid
flowchart LR
    SRC["Input MKV (HDR10, HDR10+, HLG)"]:::source
    ANA["Analyze brightness & scenes (CPU or NVIDIA CUDA)"]:::meta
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

## Speed and accuracy

| Metric | Measured result | Source |
|---|---|---|
| 4K HDR10 GPU analysis | 325 to 570 fps (RTX 4070) | Full wall-clock run ([docs/PERFORMANCE.md](docs/PERFORMANCE.md)) |
| 4K HLG GPU analysis | About 490 fps (RTX 4070) | Full wall-clock run ([docs/PERFORMANCE.md](docs/PERFORMANCE.md)) |
| Synthetic peak accuracy | Within 0.25 of one 12-bit PQ code | Known-peak lossless clips ([docs/VALIDATION.md](docs/VALIDATION.md)) |
| Reference metadata (max-RGB peaks) | 12.8 codes high on average | Compared with Dolby reference metadata ([docs/VALIDATION.md](docs/VALIDATION.md)) |
| HDR10+ metadata alone (`--hdr10plus-l1 hdr10plus`) | 1-code median error (max 17) | Compared with Dolby v4 analyzer ([docs/VALIDATION.md](docs/VALIDATION.md)) |
| Scene detection | 13 of 14 cuts on Title A (24 emitted); 1 of 34 on near-static asset | ±1 frame on Title A ([docs/VALIDATION.md](docs/VALIDATION.md)) |

CPU and CUDA analysis produce bit-identical L1 metadata ([docs/CUDA_PIPELINE.md](docs/CUDA_PIPELINE.md)). That agreement confirms the two paths match, not that the measurements are exact. On two grainy real-content test clips, the default `max` peak estimator reads +74 and +93 PQ codes high against reference metadata. An opt-in estimator (`--peak-estimator`, see [docs/CLI_REFERENCE.md](docs/CLI_REFERENCE.md)) narrows that gap while work continues. Full reference comparisons and remaining gaps live in [docs/VALIDATION.md](docs/VALIDATION.md) and [docs/CM_ANALYZE_PARITY.md](docs/CM_ANALYZE_PARITY.md).

## Known limitations

- **Profile 7 FEL is not supported:** `mkvdovi` refuses FEL files and leaves them untouched. A lossless base-layer design is planned in [docs/FEL_PLAN.md](docs/FEL_PLAN.md), and `mkvdovi inspect` still identifies FEL.
- **Film grain sensitivity:** The default `max` peak estimator reacts to bright grain spikes. An opt-in estimator (`--peak-estimator`) is available, but not yet accurate enough to be the default.
- **NVIDIA-only GPU acceleration:** Hardware decode and GPU analysis use CUDA only. VAAPI and VideoToolbox fall back to CPU analysis.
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
