#!/usr/bin/env bash
# Ship the LGPL FFmpeg libraries that the Linux analyzer loads inside a release archive, so it
# starts on any distribution instead of only on those with the FFmpeg version it was built with.
#
# Usage: bundle-linux-ffmpeg.sh <ffmpeg-dir> <staging-dir>
# <ffmpeg-dir> is the FFMPEG_DIR of .github/actions/setup-ffmpeg (a BtbN shared build) and
# <staging-dir> holds bin/hdr_analyzer_mvp, linked against it. Needs patchelf.
set -euo pipefail

src=${1:?usage: $0 <ffmpeg-dir> <staging-dir>}
staging=${2:?usage: $0 <ffmpeg-dir> <staging-dir>}
analyzer=$staging/bin/hdr_analyzer_mvp
lib=$staging/lib/hdr-analyze

mkdir -p "$lib"
# avcodec/avformat/avutil/swscale are linked directly; swresample is a load-time dependency of
# avcodec. One file per library, under the name the loader asks for; the bytes are BtbN's.
for name in avcodec avformat avutil swscale swresample; do
    file=$(readlink -f "$src/lib/lib$name.so")
    install -m 755 "$file" "$lib/$(patchelf --print-soname "$file")"
done
install -m 644 "$src/LICENSE.txt" "$lib/FFMPEG-LICENSE.txt"

# DT_RPATH, not the default DT_RUNPATH: only RPATH also covers the libraries that libavcodec and
# libavformat load themselves, and an LD_LIBRARY_PATH cannot put another build in front of it.
# shellcheck disable=SC2016 # $ORIGIN is for the loader: the directory of the real executable
patchelf --force-rpath --set-rpath '$ORIGIN/../lib/hdr-analyze' "$analyzer"

# Every FFmpeg library must come from the bundle. A build that linked the runner's own FFmpeg
# (a stale cargo cache) starts here and fails on the user's machine.
want=$(realpath "$lib")
resolved=$(env -u LD_LIBRARY_PATH ldd "$analyzer")
echo "$resolved"
if grep -q 'not found' <<< "$resolved"; then
    echo "::error::$analyzer misses a library" >&2
    exit 1
fi
count=0
while read -r soname _ path _; do
    [[ $soname == lib@(av|sw)* ]] || continue
    [[ $(realpath "$path") == "$want"/* ]] || { echo "::error::$soname comes from $path, not from the bundle" >&2; exit 1; }
    count=$((count + 1))
done <<< "$resolved"
((count == 5)) || { echo "::error::$count FFmpeg libraries resolved, expected 5" >&2; exit 1; }
env -u LD_LIBRARY_PATH "$analyzer" --version
