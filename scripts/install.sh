#!/usr/bin/env bash
# HDR-Analyze Suite Installer for Unix-like systems (Linux/macOS)
# Usage: curl -fsSL https://github.com/tinof/hdr-analyze/releases/latest/download/install.sh | bash

set -euo pipefail

REPO="tinof/hdr-analyze"
INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/bin}"

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

info() { echo -e "${BLUE}[INFO]${NC} $1"; }
success() { echo -e "${GREEN}[OK]${NC} $1"; }
warn() { echo -e "${YELLOW}[WARN]${NC} $1"; }
error() { echo -e "${RED}[ERROR]${NC} $1" >&2; exit 1; }

# Detect platform
detect_platform() {
    local os arch target

    os="$(uname -s)"
    arch="$(uname -m)"

    case "$os" in
        Linux*)  os="unknown-linux-gnu" ;;
        Darwin*) os="apple-darwin" ;;
        *)       error "Unsupported OS: $os" ;;
    esac

    case "$arch" in
        x86_64|amd64) arch="x86_64" ;;
        aarch64|arm64) arch="aarch64" ;;
        *)            error "Unsupported architecture: $arch" ;;
    esac

    # A shell under Rosetta calls an Apple Silicon Mac x86_64.
    if [[ "$os" == "apple-darwin" && "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" == 1 ]]; then
        arch="aarch64"
    fi

    target="${arch}-${os}"
    if [[ "$target" == "x86_64-apple-darwin" ]]; then
        error "Releases after v0.9.0 have no Intel Mac build. Build from source, or download v0.9.0: https://github.com/${REPO}/blob/main/docs/INSTALLATION.md"
    fi
    echo "$target"
}

# Get latest release version
get_latest_version() {
    local version
    version=$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" | grep '"tag_name":' | sed -E 's/.*"([^"]+)".*/\1/')
    if [[ -z "$version" ]]; then
        error "Failed to fetch latest version"
    fi
    echo "$version"
}

# Download and extract
download_and_install() {
    local version="$1"
    local target="$2"
    local archive_name="hdr-analyze-${version}-${target}.tar.gz"
    local download_url="https://github.com/${REPO}/releases/download/${version}/${archive_name}"
    local temp_dir

    temp_dir=$(mktemp -d)
    trap "rm -rf '$temp_dir'" EXIT

    info "Downloading ${archive_name}..."
    if ! curl -fsSL "$download_url" -o "${temp_dir}/${archive_name}"; then
        error "Failed to download from: $download_url"
    fi

    info "Extracting archive..."
    tar -xzf "${temp_dir}/${archive_name}" -C "$temp_dir"

    # Create install directory if needed
    mkdir -p "$INSTALL_DIR"

    # Find and install binaries
    local bin_dir="${temp_dir}/hdr-analyze-${version}-${target}/bin"
    if [[ ! -d "$bin_dir" ]]; then
        error "Binary directory not found in archive"
    fi

    info "Installing to ${INSTALL_DIR}..."
    # The Linux analyzer loads its FFmpeg libraries from ../lib/hdr-analyze, seen from its own
    # folder. The folder belongs to this program, so an update replaces it whole, and only after
    # the copy is complete: a full disk or Ctrl-C leaves the installed version working.
    local lib_source="${bin_dir}/../lib/hdr-analyze"
    if [[ -d "$lib_source" ]]; then
        local lib_dir="${INSTALL_DIR}/../lib/hdr-analyze"
        mkdir -p "${INSTALL_DIR}/../lib"
        rm -rf "${lib_dir}.new"
        cp -R "$lib_source" "${lib_dir}.new"
        rm -rf "$lib_dir"
        mv "${lib_dir}.new" "$lib_dir"
        success "Installed: FFmpeg libraries for the analyzer, in $(cd "$lib_dir" && pwd -P)"
    fi
    for binary in hdr_analyzer_mvp mkvdovi verifier mkvdovi_hifi_workflow.sh; do
        if [[ -f "${bin_dir}/${binary}" ]]; then
            # cp would write through a symbolic link, into the source build it points to; mv
            # replaces the link.
            cp "${bin_dir}/${binary}" "${INSTALL_DIR}/${binary}.new"
            chmod +x "${INSTALL_DIR}/${binary}.new"
            mv -f "${INSTALL_DIR}/${binary}.new" "${INSTALL_DIR}/${binary}"
            success "Installed: ${binary}"
        fi
    done
}

# Say now, not in the middle of a conversion, that the analyzer does not run on this system.
check_analyzer() {
    local output
    if ! output=$("${INSTALL_DIR}/hdr_analyzer_mvp" --version 2>&1); then
        warn "hdr_analyzer_mvp cannot start on this system:"
        echo "  ${output}"
        if [[ "$(uname -s)" == Darwin ]]; then
            echo "  It needs Homebrew's FFmpeg: brew install ffmpeg"
        else
            echo "  Build it from source: https://github.com/${REPO}/blob/main/docs/INSTALLATION.md#build-from-source"
        fi
        echo ""
    fi
}

# Check if install dir is in PATH
check_path() {
    if [[ ":$PATH:" != *":$INSTALL_DIR:"* ]]; then
        warn "$INSTALL_DIR is not in your PATH"
        echo ""
        echo "Add it to your shell profile:"
        echo ""
        echo "  # For bash (~/.bashrc):"
        echo "  export PATH=\"\$PATH:$INSTALL_DIR\""
        echo ""
        echo "  # For zsh (~/.zshrc):"
        echo "  export PATH=\"\$PATH:$INSTALL_DIR\""
        echo ""
    fi
}

# Main
main() {
    echo ""
    echo "  HDR-Analyze Suite Installer"
    echo "  ==========================="
    echo ""

    # Check for curl
    if ! command -v curl &> /dev/null; then
        error "curl is required but not installed"
    fi

    local target version
    target=$(detect_platform)
    info "Detected platform: $target"

    version=$(get_latest_version)
    info "Latest version: $version"

    download_and_install "$version" "$target"

    echo ""
    success "Installation complete!"
    echo ""

    check_analyzer
    check_path

    echo "Verify installation:"
    echo "  hdr_analyzer_mvp --help"
    echo "  mkvdovi --help"
    echo "  verifier --help"
    echo ""
}

main "$@"
