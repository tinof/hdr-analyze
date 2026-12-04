#!/usr/bin/env bash
# L1 regression gate: analyze the synthetic corpus clips and score the result against the
# committed references in tools/l1_diff/corpus with tools/l1_diff. The cases (ROADMAP WS0):
#   pq, hlg     make_corpus.py's main clip: grain, a specular block, a ramp, a fade, a flash
#   aspect      a 2.39:1 to 1.85:1 letterbox change (PQ), with crop detection on
#   highlight   the WS8.1 grainy highlights of scripts/corpus/make_highlight_pair.py on grainy
#               grey (PQ): patches from 2x2 to 32x32, on and off the 2x2 grid, flashes, a move
#
#   scripts/ci/l1-regression-gate.sh            check, exit 1 on any breach
#   scripts/ci/l1-regression-gate.sh --update   rewrite the references from this build
#
# The references are the analyzer's own output, so this detects change, not error against
# ground truth (hdr_analyzer_mvp/tests/synthetic_accuracy.rs covers that). When a change is
# meant to move L1, run --update and review the reference diff in the pull request.
#
# ANALYZER and L1_DIFF select prebuilt binaries; by default both are built in the dev profile.
set -euo pipefail

cd "$(dirname "$0")/../.."
corpus=tools/l1_diff/corpus

update=0
case "${1:-}" in
    "") ;;
    --update) update=1 ;;
    *) echo "usage: $0 [--update]" >&2; exit 2 ;;
esac

# A missing tool must fail the gate, never skip it.
for tool in ffmpeg python3 jq; do
    command -v "$tool" >/dev/null || { echo "error: $tool not found" >&2; exit 2; }
done
# Not a pipe into `grep -q`: it closes the pipe early and pipefail reports ffmpeg's SIGPIPE.
encoders=$(ffmpeg -hide_banner -encoders 2>/dev/null)
grep -qw ffv1 <<< "$encoders" || { echo "error: ffmpeg has no ffv1 encoder" >&2; exit 2; }

if [[ -z "${ANALYZER:-}" ]]; then
    cargo build -p hdr_analyzer_mvp
    ANALYZER=target/debug/hdr_analyzer_mvp
fi
if [[ -z "${L1_DIFF:-}" ]]; then
    cargo build --manifest-path tools/l1_diff/Cargo.toml
    L1_DIFF=tools/l1_diff/target/debug/l1_diff
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Limits in 12-bit PQ codes. An unchanged analyzer scores 0. The error limits leave room for
# one rounding flip of a whole-code value on another CPU; the bias limits catch a shift of
# one code over the shortest shot (29 of 242 frames: bias 0.12; the other clips' shots are
# longer).
limits=(
    --max-peak-bias 0.1 --max-peak-error 0.5
    --max-min-bias 0.1 --max-min-error 1
    --max-avg-bias 0.1 --max-avg-error 1
    --max-scene-mismatches 0
)

# The colour tags go on the input as well. With output-only tags a current FFmpeg converts the
# untagged input and changes chroma samples; FFmpeg 6.1 does not. The round trip below proves
# the clip holds the generator's samples whichever FFmpeg encoded it.
status=0
run_case() {
    local name=$1 transfer=$2 source=$3 scenes=$4 trc
    case $transfer in
        pq) trc=smpte2084 ;;
        hlg) trc=arib-std-b67 ;;
    esac
    local clip=$work/$name.mkv bin=$work/$name.bin
    local tags=(-color_primaries bt2020 -color_trc "$trc" -colorspace bt2020nc -color_range tv)
    ffmpeg -hide_banner -loglevel error -y \
        -f rawvideo -pix_fmt yuv420p10le -video_size 320x180 -framerate 24 "${tags[@]}" \
        -i "$source" -c:v ffv1 "${tags[@]}" "$clip"
    ffmpeg -hide_banner -loglevel error -y -i "$clip" -f rawvideo -pix_fmt yuv420p10le \
        "$work/decoded.yuv"
    cmp -s "$source" "$work/decoded.yuv" \
        || { echo "error: the $name clip is not a lossless copy of the corpus" >&2; exit 2; }

    "$ANALYZER" "$clip" -o "$bin" --transfer "$transfer" --downscale 1 --disable-optimizer \
        > "$work/$name.log" 2>&1 \
        || { cat "$work/$name.log" >&2; echo "error: analyzer failed on $name" >&2; exit 2; }

    if (( update )); then
        "$L1_DIFF" --ours "$bin" --export-reference "$corpus/$name.reference.csv"
        # The scene reference is the clip's construction, not the analyzer's output.
        cp "$scenes" "$corpus/$name.scenes.txt"
        return
    fi

    echo "::group::l1_diff $name"
    "$L1_DIFF" --ours "$bin" --reference "$corpus/$name.reference.csv" \
        --scenes "$corpus/$name.scenes.txt" "${limits[@]}" || status=1
    echo "::endgroup::"
}

make_case() {
    python3 "$corpus/make_corpus.py" --case "$1" > "$work/$1.yuv"
    python3 "$corpus/make_corpus.py" --case "$1" --scenes > "$work/$1.scenes.txt"
}

make_case main
run_case pq pq "$work/main.yuv" "$work/main.scenes.txt"
run_case hlg hlg "$work/main.yuv" "$work/main.scenes.txt"

make_case aspect
run_case aspect pq "$work/aspect.yuv" "$work/aspect.scenes.txt"

# Regular files, not pipes: the encode and the round trip read the source twice.
make_case highlight-clean
make_case highlight-grainy
python3 scripts/corpus/make_highlight_pair.py --width 320 --height 180 --x0 100 --y0 60 \
    --clean "$work/highlight-clean.yuv" --grainy "$work/highlight-grainy.yuv" \
    --out-clean "$work/highlight-clean-painted.yuv" --out-grainy "$work/highlight.yuv" \
    --truth "$work/highlight.truth.json"
run_case highlight pq "$work/highlight.yuv" "$work/highlight-grainy.scenes.txt"

if (( update )); then
    echo "References rewritten. Review: git diff -- $corpus"
elif (( status )); then
    echo "L1 regression gate FAILED. If the change is intended, run $0 --update and commit the references." >&2
else
    echo "L1 regression gate passed."
fi
exit "$status"
