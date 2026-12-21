# Installation

HDR-Analyze ships three binaries: `hdr_analyzer_mvp` (analysis), `mkvdovi` (conversion) and
`verifier` (measurement file checks). You can install release archives or build from source.

## Release binaries

### Install scripts

Linux and macOS:

```bash
curl -fsSL https://github.com/tinof/hdr-analyze/releases/latest/download/install.sh | bash
```

Windows: use the [manual download](#manual-download) and keep the FFmpeg DLLs next to the `.exe` files.

The scripts download the latest release archive for your platform and copy the binaries into an
install directory. On Linux, `install.sh` also puts the FFmpeg libraries of `hdr_analyzer_mvp` in
`lib/hdr-analyze`, next to the install directory (`~/.local/lib/hdr-analyze` by default). It ends with
a warning when the analyzer cannot start on your system. Set `INSTALL_DIR` to change the directory.
The defaults are:

| Platform | Default install directory |
|----------|---------------------------|
| Linux, macOS | `$HOME/.local/bin` |
| Windows | `%LOCALAPPDATA%\Programs\hdr-analyze` |

If the directory is not on `PATH`, the script prints the line to add to your shell profile.

A PowerShell script exists for Windows:

```powershell
irm https://github.com/tinof/hdr-analyze/releases/latest/download/install.ps1 | iex
```

The script published with 0.3.0 copies only the three `.exe` files and leaves the FFmpeg DLLs
behind, so `hdr_analyzer_mvp.exe` cannot start unless FFmpeg shared libraries are already on
`PATH`. The 0.4.0 script also copies the DLLs, but it has not been tested on Windows yet. Until it
has, the zip is the recommended way to install on Windows.

### Manual download

Download an archive from the [releases page](https://github.com/tinof/hdr-analyze/releases):

| Platform | Archive |
|----------|---------|
| Linux x64 | `hdr-analyze-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `hdr-analyze-<version>-aarch64-unknown-linux-gnu.tar.gz` (from v0.6.0) |
| macOS Intel | `hdr-analyze-v0.9.0-x86_64-apple-darwin.tar.gz`, the last one; build later versions from source |
| macOS Apple Silicon | `hdr-analyze-<version>-aarch64-apple-darwin.tar.gz` |
| Windows x64 | `hdr-analyze-<version>-x86_64-pc-windows-msvc.zip` |

Each archive contains:

```
hdr-analyze-<version>-<target>/
├── bin/
│   ├── hdr_analyzer_mvp
│   ├── mkvdovi
│   ├── verifier
│   ├── mkvdovi_hifi_workflow.sh          (Linux, macOS)
│   └── FFmpeg LGPL DLLs + FFMPEG-LICENSE.txt   (Windows)
├── lib/hdr-analyze/                   (Linux, from v0.10.1: FFmpeg LGPL libraries + FFMPEG-LICENSE.txt)
├── docs/                              (the documentation linked from README.md)
├── assets/                            (the image embedded in README.md)
├── README.md
├── CHANGELOG.md
├── CONTRIBUTING.md
├── ROADMAP.md
└── LICENSE
```

Extract it and put `bin/` on your `PATH`, or copy its contents to a directory that is already on
`PATH`. On Linux, keep `bin/` and `lib/` together: `hdr_analyzer_mvp` looks for its FFmpeg libraries
in `../lib/hdr-analyze`, seen from its own directory. A symbolic link to the binary works too.

### Linux versions

| Release | `hdr_analyzer_mvp` starts on |
|---------|------------------------------|
| v0.10.1 and later | Any distribution with glibc 2.35 or newer, such as Ubuntu 22.04, Debian 12 and Fedora 36. Each release is tested on Ubuntu 24.04 and Debian 12 |
| v0.10.0 and earlier | Only where FFmpeg 6 libraries are installed, as on Ubuntu 24.04. Elsewhere it stops with `libavutil.so.58: cannot open shared object file` |

The libraries in the archive are for the analyzer only. `mkvdovi` still runs the `ffmpeg` command from
your system. They come unchanged from [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds), the
LGPL shared build.

Every release also carries `SHA256SUMS` and a GitHub build provenance attestation (from v0.6.0).
To check a download:

```bash
sha256sum -c SHA256SUMS --ignore-missing
gh attestation verify hdr-analyze-<version>-<target>.tar.gz -R tinof/hdr-analyze
```

### What release archives do not include

- GPU analysis on macOS and Linux ARM64. The Linux x64 and Windows x64 archives are built with the
  `cuda` feature: their `hdr_analyzer_mvp --version` ends in `(+cuda)`, and with `--hwaccel cuda`
  (which `mkvdovi` passes when it finds an NVIDIA GPU) they analyze on the GPU. They need only the
  NVIDIA driver, R560 or newer (CUDA 12.6): the analysis kernel is embedded as PTX. Without a
  driver, or with an older one, they analyze on the CPU. The other archives analyze on the CPU only.
- The runtime tools listed in the next section.

Without an NVIDIA GPU you can rent one for the measuring pass only: [MODAL.md](MODAL.md).
An HDR10 episode that `rtx-vsr-modal` made with TrueHDR gets its Dolby Vision the same way,
locally after the download: `uv run tools/modal_gpu/mkvdovi_modal.py <file> --peak-estimator percentile`.

## Runtime tools

`mkvdovi` calls external tools. At startup it checks that `ffmpeg`, `mkvmerge`, `dovi_tool`, and
either `mediainfo` or `ffprobe` are on `PATH`, and it stops if one is missing.

| Tool | Needed for | Project page |
|------|------------|--------------|
| `ffmpeg` | HEVC stream extraction (stream copy). `mkvdovi` does not encode video, so no encoder (libx265, NVENC) is needed in the `ffmpeg` build | [ffmpeg.org](https://ffmpeg.org/) |
| `mkvmerge` | Final MKV packaging (part of MKVToolNix) | [mkvtoolnix.download](https://mkvtoolnix.download/) |
| `dovi_tool` | RPU generation, injection and inspection | [github.com/quietvoid/dovi_tool](https://github.com/quietvoid/dovi_tool) |
| `mediainfo` | Recommended. Source of MaxCLL, MaxFALL and mastering-display luminance for L6, and of mastering primaries for L9 | [mediaarea.net](https://mediaarea.net/en/MediaInfo) |
| `ffprobe` | Accepted by the startup check in place of MediaInfo, and used for transfer detection. Also required for `inspect` and `--verify`, and used on every conversion to check the output's video timestamps against the source's, so keep it on `PATH` even when MediaInfo is installed | Ships with FFmpeg |
| `hdr10plus_tool` | HDR10+ input only | [github.com/quietvoid/hdr10plus_tool](https://github.com/quietvoid/hdr10plus_tool) |

Notes:

- Install MediaInfo for normal conversions. With only `ffprobe`, the startup check passes, but
  `mkvdovi` cannot read the source mastering metadata. L6 then uses default values and L9 assumes
  BT.2020 primaries, each with a warning. `--source-primaries` overrides L9.
- Without `ffprobe` on `PATH` the startup check still passes with MediaInfo alone, but no run can
  read the source's video frame times: each conversion muxes with the stream's own timing, warns,
  skips the timing check and keeps the source. The same holds for a non-Matroska input.
- `dovi_tool` 2.3.2 is the minimum version. `--dovi-inject external` relies on its fix for
  duplicated end padding in `inject-rpu`; the default writes the RPU inside `mkvdovi`, byte for
  byte as 2.3.4's `inject-rpu` does, and needs `dovi_tool` for everything else. The startup check
  does not verify this version, so check it yourself with `dovi_tool --version`.
- `dovi_tool` 2.3.4 or newer lets `mkvdovi` pass the MKV to `dovi_tool` directly and skip a
  full-size HEVC extraction (`--dovi-input auto`, the default). With an older `dovi_tool`,
  `mkvdovi` extracts the stream with `ffmpeg` instead.
- `hdr10plus_tool` is not part of the startup check. If it is missing, an HDR10+ file fails. It
  does not fall back to HDR10 processing.
- HDR10+ conversions also run `hdr_analyzer_mvp`, which ships with `mkvdovi`. Keep the two at the
  same version: without a current analyzer, L1 comes from the HDR10+ metadata alone, with a warning.
- On Windows, the DLLs in the zip cover the analyzer only. `mkvdovi` still needs `ffmpeg.exe` on
  `PATH`.
- On macOS, `brew install ffmpeg` provides `ffmpeg` and `ffprobe`. For the other tools, follow the
  install instructions on each project page.

## Build from source

### Requirements

- Rust stable from [rustup.rs](https://rustup.rs/). `rust-toolchain.toml` selects the stable
  channel with `clippy` and `rustfmt`, so rustup installs the right toolchain on the first build.
- FFmpeg development libraries for `ffmpeg-next`. Any FFmpeg from 3.4 through 9.x works. Only
  `libavcodec`, `libavformat`, `libavutil` and `libswscale` are needed. The avfilter, avdevice and
  swresample development packages are not.
- `clang`/`libclang` and `pkg-config`, used by bindgen when it generates the FFmpeg bindings.
- A C toolchain: Xcode Command Line Tools on macOS, `build-essential` on Debian and Ubuntu, MSVC on
  Windows.

### Per-platform setup

These match what CI runs in `.github/actions/setup-ffmpeg`.

Debian and Ubuntu:

```bash
sudo apt install build-essential pkg-config libclang-dev \
  libavcodec-dev libavformat-dev libavutil-dev libswscale-dev
export BINDGEN_EXTRA_CLANG_ARGS="-I/usr/include/$(gcc -dumpmachine)"
```

macOS (Homebrew):

```bash
brew install ffmpeg pkg-config
export BINDGEN_EXTRA_CLANG_ARGS="-I$(brew --prefix)/include"
```

Windows: download an LGPL shared FFmpeg build (CI uses
[BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds), asset `win64-lgpl-shared`). Set
`FFMPEG_DIR` to the extracted folder and `LIBCLANG_PATH` to the LLVM `bin` directory, and keep the
FFmpeg `bin` directory on `PATH` when you run the binaries. vcpkg also works, but it compiles
FFmpeg from source.

### Build

```bash
git clone https://github.com/tinof/hdr-analyze.git
cd hdr-analyze
cargo build --release --workspace
```

The binaries are written to `target/release/`. The release profile uses fat LTO and one codegen
unit, so the link step is slow.

### Linux ARM64

`.cargo/config.toml` sets `-C target-cpu=native` for every target. On `aarch64-unknown-linux-gnu`
it also uses `clang` as the linker with `lld`, so install both:

```bash
sudo apt install clang lld
```

Because of `target-cpu=native`, a binary built on one machine may not run on a CPU with fewer
instruction set extensions. Build on the machine that runs it.

## CUDA analysis build

GPU analysis runs on NVIDIA GPUs on Linux and Windows. Build the analyzer with the `cuda` feature
after the workspace build:

```bash
cargo build --release --workspace
cargo build --release -p hdr_analyzer_mvp --features cuda
```

The order matters. A plain workspace build writes an analyzer without the `cuda` feature to the
same path in `target/release/`, so building the workspace last replaces the CUDA analyzer.

Runtime requirements:

- The NVIDIA driver, R560 or newer (CUDA 12.6; `libcuda.so.1` on Linux, `nvcuda.dll` on Windows).
- Nothing else: no NVRTC, `nvcc` or CUDA toolkit. The analysis kernel is embedded as PTX
  (`hdr_analyzer_mvp/src/analysis/kernels.ptx`), and the driver compiles it for the GPU.

If the driver is missing or older, `--hwaccel cuda` falls back to CPU analysis with a message.

Check the build:

```bash
target/release/hdr_analyzer_mvp --version
# hdr_analyzer_mvp <version> (+cuda)
```

`mkvdovi` looks for the analyzer in this order: next to the `mkvdovi` executable, then
`target/release/hdr_analyzer_mvp` relative to the current directory, then `PATH`. It enables GPU
analysis only when that analyzer reports `(+cuda)` in `--version` and an NVIDIA GPU is detected.
If you install `mkvdovi` into a directory, put the CUDA analyzer in the same directory.

## Updating

Install script users: run the same one-liner again. It downloads the latest release and
overwrites the installed binaries.

Source users: pull, then rebuild with the same feature flags you used before.

```bash
git pull
./scripts/dev-refresh.sh
```

`scripts/dev-refresh.sh` runs the workspace release build and then, when `nvidia-smi` is present,
rebuilds `hdr_analyzer_mvp` with `--features cuda`, so the CUDA analyzer is not overwritten. It
prints the version of each binary at the end. Without an NVIDIA GPU it is the same as
`cargo build --release --workspace`.

### Development hosts

The main development host is an Oracle ARM/Ampere box, which has no GPU: GPU checks run on Modal
(`scripts/gpu-parity.sh`, [CUDA_PIPELINE.md](CUDA_PIPELINE.md#automated-parity-gate)). Until
December 2026 it was an x86_64 WSL2 box with an RTX 4070. On both hosts,
`~/.local/bin/{mkvdovi,hdr_analyzer_mvp,verifier}` are symlinks into `target/release/`, so the
system-wide commands always run the latest build. Before and after a refresh, check that
`ls -la ~/.local/bin | grep -E 'mkvdovi|hdr_analyzer|verifier'` still shows
`-> …/target/release/` symlinks and not copies.

- **A host needs a refresh after merges made elsewhere.** Comparing `mkvdovi --version` with the
  *local* workspace version is not enough. On 2026-10-13 the checkout on the Oracle host was 30
  commits behind, so a refresh built 0.5.1 while `origin` was at 0.6.0-rc.1, and a 0.4.0 build had
  stayed installed before that.
- **Oracle ARM: run the fat-LTO build as a transient user unit**, because it outlives a tool call:
  `systemd-run --user --unit=hdr-dev-refresh --collect --setenv=PATH="$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin" --working-directory="$PWD" bash -c './scripts/dev-refresh.sh > <log> 2>&1'`,
  then poll `systemctl --user is-active hdr-dev-refresh` and the log.
- **An OS FFmpeg upgrade leaves a stale build cache.** `ffmpeg-sys-next`/`ffmpeg-next` detect the
  FFmpeg version in their build scripts, which do not rerun when the system headers change. After
  the Oracle host moved from FFmpeg 6 to 8 (2026-10-13), the cached `ffmpeg_6_1` cfg made
  `ffmpeg-next` call `avcodec_close` (removed in FFmpeg 8): `hdr_analyzer_mvp` failed to link with
  `undefined symbol: avcodec_close`, and the old binary failed to start (`libavutil.so.58` not
  found). Fix: `cargo clean --release -p ffmpeg-sys-next -p ffmpeg-next` (and the same without
  `--release` for test builds), then rebuild. Check with
  `grep 'rustc-cfg=feature="ffmpeg_' target/release/build/ffmpeg-next-*/output`.
- **On the Oracle ARM host only root can run `cc`/`gcc`.** The `ffmpeg-sys-next` build script
  compiles a version probe with the `cc` crate, so it needs `CC=clang` there (otherwise `build.rs`
  panics with `PermissionDenied`). The build script reruns whenever `CC` changes, so set it the
  same way for every cargo run on that host: `~/.cargo/config.toml` there has `[env] CC = "clang"`
  (since 2026-10-13), which covers shells, hooks and systemd units. Do not move that into the
  repo's `.cargo/config.toml`: CI and the Windows build must keep their own compiler.
- **`tools/display_sim` needs libplacebo 7.387.0.** `scripts/build-libplacebo.sh` clones and builds
  it (static, no GPU backends) into `~/.cache/hdr-analyze/libplacebo-v7.387.0`, where the tool's
  `build.rs` looks; `LIBPLACEBO_PREFIX` moves it. It needs git, python3 with `venv` (or uv),
  pkg-config and a C/C++ compiler, and runs meson and ninja from its own venv. Tested on the WSL2
  host only; on the Oracle ARM host meson must use clang (`CC=clang CXX=clang++`, as for cargo
  above). The analyzer and mkvdovi do not need it. Its second binary, `display_preview`, also
  links FFmpeg through `ffmpeg-next`, so the crate now needs the same FFmpeg dev libraries,
  libclang and `BINDGEN_EXTRA_CLANG_ARGS` as the workspace (above); its tests run the `ffmpeg`
  CLI with libx265 and `ffprobe`.

## Checking the install

```bash
mkvdovi --version
hdr_analyzer_mvp --version
dovi_tool --version
```

`mkvdovi` and `hdr_analyzer_mvp` should print the same version. `hdr_analyzer_mvp` prints
`(+cuda)` after the version only for a CUDA build. `dovi_tool` should be 2.3.2 or newer.
