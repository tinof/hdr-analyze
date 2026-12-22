#!/usr/bin/env bash
# Tests for ../../gen-kernels-ptx.sh --check: verifies that the committed kernel passes,
# a kernel that does not compile exits 1 with "compile failed", and a kernel that compiles
# to different PTX exits 1 with "is stale". Each case runs in a fresh temp copy so the
# repository is never modified. When NVRTC is missing the script under test exits 2, which
# fails every case rather than skipping.
#
# Usage: scripts/ci/tests/gen-kernels-ptx-test.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/gen-kernels-ptx-test.XXXXXX")
trap 'rm -rf "$work"' EXIT
fails=0

setup_tree() {
    local dir=$1
    mkdir -p "$dir/scripts/ci" "$dir/hdr_analyzer_mvp/src/analysis"
    cp "$repo/scripts/gen-kernels-ptx.sh" "$dir/scripts/gen-kernels-ptx.sh"
    chmod +x "$dir/scripts/gen-kernels-ptx.sh"
    cp "$repo/scripts/ci/nvrtc_ptx.py" "$dir/scripts/ci/nvrtc_ptx.py"
    cp "$repo/hdr_analyzer_mvp/src/analysis/kernels.cu" "$dir/hdr_analyzer_mvp/src/analysis/kernels.cu"
    cp "$repo/hdr_analyzer_mvp/src/analysis/kernels.ptx" "$dir/hdr_analyzer_mvp/src/analysis/kernels.ptx"
}

# run_case <name> <tree> <want_rc> <want_pattern>
run_case() {
    local name=$1 tree=$2 want_rc=$3 want_pattern=$4 log="$work/log" rc
    "$tree/scripts/gen-kernels-ptx.sh" --check > "$log" 2>&1
    rc=$?
    if [[ $rc -eq $want_rc ]] && { [[ -z $want_pattern ]] || grep -Fq "$want_pattern" "$log"; }; then
        echo "ok   $name"
    else
        if [[ $rc -ne $want_rc ]]; then
            echo "FAIL $name: exit $rc, want $want_rc"
        else
            echo "FAIL $name: exit $rc, output missing '$want_pattern'"
        fi
        sed 's/^/  /' "$log"
        fails=$((fails + 1))
    fi
}

setup_tree "$work/current"
run_case 'committed kernel is current' "$work/current" 0 ''

setup_tree "$work/broken"
printf '\nthis is not valid cuda syntax;\n' >> "$work/broken/hdr_analyzer_mvp/src/analysis/kernels.cu"
run_case 'broken kernel fails to compile' "$work/broken" 1 'compile failed'

setup_tree "$work/stale"
printf '\nextern "C" __global__ void gen_kernels_ptx_test_probe(int *out) { *out = 1; }\n' >> "$work/stale/hdr_analyzer_mvp/src/analysis/kernels.cu"
run_case 'modified kernel is stale' "$work/stale" 1 'is stale'

((fails == 0)) || { echo "$fails case(s) failed"; exit 1; }
echo "all cases passed"
