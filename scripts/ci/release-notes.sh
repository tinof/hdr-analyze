#!/usr/bin/env bash
# Print the GitHub release title or notes for a tag from CHANGELOG.md.
#
# Usage:
#   scripts/ci/release-notes.sh [--title] vX.Y.Z[-rc.N]
#
# Modes:
#   default   Print Markdown release notes: Highlights and Upgrade notes from CHANGELOG.md first,
#             then a compact Download/Install section, then the detailed changes.
#   --title   Print the GitHub release title: "$TAG - <headline>" when the tag's CHANGELOG section
#             has a `<!-- release-headline: ... -->` comment, else "HDR-Analyze Suite $TAG".
#
# Environment:
#   GITHUB_REPOSITORY  default tinof/hdr-analyze
#   RUSTC_VERSION      optional, appended as a footer line in notes mode
set -euo pipefail

mode=notes
if [[ ${1:-} == --title ]]; then
    mode=title
    shift
fi

tag=${1:?usage: $0 [--title] vX.Y.Z[-rc.N]}
cd "$(dirname "$0")/../.."

if [[ ! $tag =~ ^v([0-9]+\.[0-9]+\.[0-9]+)(-rc\.[0-9]+)?$ ]]; then
    echo "error: tag '$tag' is not vX.Y.Z or vX.Y.Z-rc.N" >&2
    exit 1
fi
base=${BASH_REMATCH[1]}
repo=${GITHUB_REPOSITORY:-tinof/hdr-analyze}

# Extract the section for this base version, rewriting relative doc links to tagged GitHub URLs.
raw_section=$(awk -v hdr="## [$base]" '
    index($0, hdr) == 1 { on = 1; next }
    on && /^## \[/ { exit }
    on { print }' CHANGELOG.md)
if [[ -z ${raw_section//[[:space:]]/} ]]; then
    echo "error: CHANGELOG.md has no section '## [$base]'" >&2
    exit 1
fi

headline=$(printf '%s\n' "$raw_section" | sed -n 's/^[[:space:]]*<!--[[:space:]]*release-headline:[[:space:]]*\(.*[^[:space:]]\)[[:space:]]*-->[[:space:]]*$/\1/p' | head -n 1)

if [[ $mode == title ]]; then
    if [[ -n $headline ]]; then
        printf '%s - %s\n' "$tag" "$headline"
    else
        printf 'HDR-Analyze Suite %s\n' "$tag"
    fi
    exit 0
fi

# Strip the headline comment and rewrite relative links to tagged GitHub blob URLs.
section=$(printf '%s\n' "$raw_section" |
    sed -E '/^[[:space:]]*<!--[[:space:]]*release-headline:.*-->[[:space:]]*$/d' |
    sed -E "s#\]\((docs/|scripts/|tools/|[A-Za-z_]+\.md)#](https://github.com/$repo/blob/$tag/\1#g")

# Split the section into summary (intro, Highlights, Upgrade notes) and detailed subsections
# (Added, Changed, Fixed, Removed, Developer and internal, etc.).
summary=$(printf '%s\n' "$section" | awk '
    BEGIN { keep = 1 }
    /^### / {
        if ($0 == "### Highlights" || $0 == "### Upgrade notes") {
            keep = 1
        } else {
            keep = 0
        }
    }
    keep { print }')

details=$(printf '%s\n' "$section" | awk '
    BEGIN { keep = 0 }
    /^### / {
        if ($0 == "### Highlights" || $0 == "### Upgrade notes") {
            keep = 0
        } else {
            keep = 1
        }
    }
    keep { print }')

if [[ $tag == *-* ]]; then
    cat <<EOF
> **Pre-release.** This is a release candidate for v$base. \`install.sh\` keeps installing the
> latest stable release; download the archive below to try this one.

EOF
fi

if [[ -n $headline ]]; then
    printf '## HDR-Analyze %s - %s\n' "$tag" "$headline"
else
    printf '## HDR-Analyze Suite %s\n' "$tag"
fi

if [[ -n ${summary//[[:space:]]/} ]]; then
    printf '%s\n' "$summary"
fi

cat <<EOF

### Download and install

Linux and macOS (installs the latest stable release):

\`\`\`bash
curl -fsSL https://github.com/$repo/releases/latest/download/install.sh | bash
\`\`\`

Windows: extract the zip below and keep the bundled FFmpeg DLLs next to the \`.exe\` files. \`install.ps1\` is attached but not yet tested on Windows.

| Platform | Archive | GPU analysis |
|----------|---------|--------------|
| Windows (x64) | \`hdr-analyze-$tag-x86_64-pc-windows-msvc.zip\` | NVIDIA CUDA (R560+ driver) or CPU |
| macOS (Apple Silicon) | \`hdr-analyze-$tag-aarch64-apple-darwin.tar.gz\` | CPU |
| macOS (Intel) | \`hdr-analyze-$tag-x86_64-apple-darwin.tar.gz\` | CPU |
| Linux (x64) | \`hdr-analyze-$tag-x86_64-unknown-linux-gnu.tar.gz\` | NVIDIA CUDA (R560+ driver) or CPU |
| Linux (ARM64) | \`hdr-analyze-$tag-aarch64-unknown-linux-gnu.tar.gz\` | CPU |

Requires \`ffmpeg\`, \`mkvmerge\`, \`dovi_tool\` 2.3.2+ (2.3.4+ recommended), and \`mediainfo\` or \`ffprobe\` on \`PATH\` (\`hdr10plus_tool\` for HDR10+).

<details>
<summary>Included tools, checksum verification, and upgrade checklist</summary>

| Tool | Role |
|------|------|
| \`mkvdovi\` | Converts HDR10/HDR10+ to Profile 8.1 and HLG to Profile 8.4 (CM v4.0), inspects RPUs, writes playback manifests |
| \`hdr_analyzer_mvp\` | Analyzes HDR10 and HLG frames and generates L1 measurements (CPU or NVIDIA CUDA) |
| \`verifier\` | Verifies madVR measurement files |

- **Verify a download:** \`sha256sum -c SHA256SUMS --ignore-missing\`, and verify GitHub Actions provenance with \`gh attestation verify <archive> -R $repo\`.
- **GPU fallback:** Linux x64 and Windows x64 archives ship with CUDA support compiled in (driver R560 or newer, no CUDA toolkit required) and fall back to CPU automatically when no NVIDIA GPU is available.
- **Replace all three binaries together:** \`mkvdovi\` checks the analyzer's version, \`--help\` capabilities, and L1 sidecar format.
- **Finish running conversions before upgrading:** a \`mkvdovi_temp_*\` directory from another version (0.4.0 or later) starts fresh instead of resuming. A directory from an older version is resumed with a warning: delete it or pass \`--no-resume\`.

</details>
EOF

if [[ -n ${details//[[:space:]]/} ]]; then
    printf '\n## Detailed changes in %s\n\n%s\n' "$base" "$details"
fi

if [[ -n ${RUSTC_VERSION:-} ]]; then
    printf '\n---\n\nBuilt with `%s`.\n' "$RUSTC_VERSION"
fi
