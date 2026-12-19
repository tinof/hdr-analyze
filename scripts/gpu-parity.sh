#!/usr/bin/env bash
# The CPU vs CUDA parity gate from any host: scripts/cuda-parity.sh on this host's NVIDIA GPU
# when it has one, else the same script on a Modal GPU (tools/modal_gpu/parity.py, ROADMAP E19.6),
# which needs uv and a Modal token (`uvx modal token new`) and costs GPU time on that account.
#
# Usage:
#   scripts/gpu-parity.sh [--pq <file>] [--hlg <file>]
# --pq / --hlg work only with a local GPU: the Modal run uploads no media.
#
# Exit 2: the gate could not run. Any other nonzero status: parity failed.
set -euo pipefail
cd "$(dirname "$0")/.."

if nvidia-smi -L >/dev/null 2>&1 || /usr/lib/wsl/lib/nvidia-smi -L >/dev/null 2>&1; then
    exec scripts/cuda-parity.sh "$@"
fi
command -v uv >/dev/null 2>&1 || {
    echo "no NVIDIA GPU here, and uv is missing: the Modal run needs it (docs.astral.sh/uv)" >&2
    exit 2
}
# uv exits 1 when it cannot install the script's dependencies, which would read as a failed gate.
uv run --no-project tools/modal_gpu/parity.py --help >/dev/null || exit 2
exec uv run --no-project tools/modal_gpu/parity.py "$@"
