# AGENTS.md

Shared project guidance lives in [CLAUDE.md](./CLAUDE.md). This file records Codex
entry points and review rules. Codex GitHub review reads the review rules directly,
and the pre-PR check uses the base branch's copy.

## Codex workflows

Use the global `$roadmap` skills with the shared [workflow contract](.claude/workflow.md).
The native [pre-PR check](.agents/skills/pre-pr-review/SKILL.md) supplies builder feedback.
The ship plugin's default routing selects the independent reviewer; the contract keeps the Claude batch policy.

For local build, commit readiness and release checks, use the repository skills under
[.agents/skills](.agents/skills). Install the NVIDIA Compute Sanitizer and Nsight Systems skills
locally when working on a CUDA host that needs them.

Review and trust the repository's hooks in Codex `/hooks` to enable Rust and CUDA feedback.
The hook checks files changed during the turn, reports diagnostics and leaves source files alone.
It uses offline Cargo and can report missing dependencies or CUDA tools. Run the workflow gates
for release or acceptance evidence.

## Code Review Rules

- **Cross-binary contracts change on both sides in the same PR.** These are the L1 sidecar
  (`hdr_analyzer_mvp/src/l1_sidecar.rs` version and fields, read by mkvdovi through
  `metadata::L1_SIDECAR_MAX_VERSION` and by `tools/l1_diff`), the analyzer's `--version` `+cuda`
  probe, the `Composer::luminance_mapping` names, and the analyzer `--help` options that mkvdovi
  probes (`external::analyzer_lists_option`), and the AU table (`hdr_analyzer_mvp/src/au_table.rs`,
  version 1, token `au-table-v1`; schema in `docs/PLAYBACK_MANIFEST.md`), and the PQ histogram dump
  (`hdr_analyzer_mvp/src/pq_hist_dump.rs`, `pqhist` version 1, read by `tools/display_sim/src/hist.rs`;
  schema in `docs/FORMAT_COMPATIBILITY.md`). A change on one side only is P1. Safe path: change
  the writer and every reader in the same PR; for the sidecar, also bump its version.
- **CPU and CUDA analysis stay bit-identical, and resumed runs never reuse stale output.**
  `hdr_analyzer_mvp/src/analysis/kernels.cu` and its Rust mirror keep the same f32 operation
  order, the `_rn` intrinsics and the buffer layouts (`SUMS_WORD`, the `DOVI_*` offsets) on both
  sides. A new mkvdovi flag that changes any artifact goes into `pipeline::resume_settings`.
  Either miss is P1. Safe path: change both sides in the same commit and run
  `scripts/gpu-parity.sh`, on a local NVIDIA GPU or on Modal (CI has no GPU).
- **mkvdovi copies the video stream bit-exactly and never re-encodes; out-of-range metadata gets
  a visible warning or a refusal, never a silent clamp.** Every ffmpeg call on the video stream
  keeps `-c:v copy`; unsupported inputs are refused before any temp work, as
  `metadata::check_pq_range_contract`, `metadata::check_hlg_colour_contract` and
  `FEL_UNSUPPORTED_MESSAGE` do. A change that moves L1 on purpose commits the references
  refreshed by `scripts/ci/l1-regression-gate.sh --update` in the same PR, and the PR says why L1
  moved. An encoder, a clamp without a warning, or an unexplained L1 move is P1. Safe path: refuse
  or warn, never alter the picture or the measurement silently.
- CI already checks formatting, clippy, unexpected test skips and the L1 regression gate. Do not
  report those.
