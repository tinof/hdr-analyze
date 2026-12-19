# Workflow contract

What `/ship:land`, `/ship:roadmap-next` and `/ship:roadmap-init` need to know about this repository. The schema,
with every key and section, is `~/.claude/skills/ship/reference/contract.md`. Keep every `##` heading
exactly as written: the skills look sections up by name. A missing section, or one whose body is `none`,
turns that part off. A diff that touches this file is always Tier 2.

## Settings

```
contract:       1.2
repo:           tinof/hdr-analyze
base:           main
merge:          squash
branch:         <type>/<id>-<slug>
roadmap:        ROADMAP.md
roadmap-log:    docs/ROADMAP_LOG.md
roadmap-memory: on
push-roadmap:   yes
docs-prefix:    "docs(roadmap): "
gate:           cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && scripts/ci/test-gate.sh
gate-focused:   scripts/ci/test-gate.sh target/test-gate-focused.log <pattern>
gate-fallback:  none
gate-skip:      '*.md' 'docs/**'
ci:             pr-checks
logic:          '*.rs' '*.cu' '*.c' 'Cargo.toml' '*/Cargo.toml' '*.sh' '*.js' '*.py'
tests:          '*/tests/**' '*/tests.rs' '*_tests.rs'
self-check:     skill:pre-pr-review
review-surfaces: exec github
```

- With `merge: squash` the PR body becomes the commit body: keep it plain prose.

## Gates

- `clippy-cuda`: `cargo clippy -p hdr_analyzer_mvp --all-targets --features cuda -- -D warnings`; paths `'Cargo.toml'` `'Cargo.lock'` `'hdr_analyzer_mvp/Cargo.toml'` `'dovi84_composer/Cargo.toml'` `'.cargo/config.toml'` `'rust-toolchain.toml'` `'hdr_analyzer_mvp/src/analysis/'` `'hdr_analyzer_mvp/src/ffmpeg_io.rs'` `'hdr_analyzer_mvp/src/ffmpeg_io/'` `'hdr_analyzer_mvp/src/pipeline.rs'` `'hdr_analyzer_mvp/src/pipeline/'` `'hdr_analyzer_mvp/src/cli.rs'` `'hdr_analyzer_mvp/src/cli/'` `'hdr_analyzer_mvp/src/crop.rs'` `'hdr_analyzer_mvp/src/crop/'` `'hdr_analyzer_mvp/src/pq_hist_dump.rs'` `'hdr_analyzer_mvp/src/pq_hist_dump/'` `'dovi84_composer/src/'` `'scripts/cuda-parity.sh'` `'scripts/gpu-parity.sh'` `'tools/modal_gpu/parity.py'` `'hdr_analyzer_mvp/tests/cuda_parity.rs'` `'hdr_analyzer_mvp/tests/pq_hist_dump.rs'`; where `local`.
- `cuda-parity`: `scripts/gpu-parity.sh`; paths `'Cargo.toml'` `'Cargo.lock'` `'hdr_analyzer_mvp/Cargo.toml'` `'dovi84_composer/Cargo.toml'` `'.cargo/config.toml'` `'rust-toolchain.toml'` `'hdr_analyzer_mvp/src/analysis/'` `'hdr_analyzer_mvp/src/ffmpeg_io.rs'` `'hdr_analyzer_mvp/src/ffmpeg_io/'` `'hdr_analyzer_mvp/src/pipeline.rs'` `'hdr_analyzer_mvp/src/pipeline/'` `'hdr_analyzer_mvp/src/cli.rs'` `'hdr_analyzer_mvp/src/cli/'` `'hdr_analyzer_mvp/src/crop.rs'` `'hdr_analyzer_mvp/src/crop/'` `'hdr_analyzer_mvp/src/pq_hist_dump.rs'` `'hdr_analyzer_mvp/src/pq_hist_dump/'` `'dovi84_composer/src/'` `'scripts/cuda-parity.sh'` `'scripts/gpu-parity.sh'` `'tools/modal_gpu/parity.py'` `'hdr_analyzer_mvp/tests/cuda_parity.rs'` `'hdr_analyzer_mvp/tests/pq_hist_dump.rs'`; where `probe:gpu`.
- `l1-regression`: `scripts/ci/l1-regression-gate.sh`; paths `'Cargo.toml'` `'Cargo.lock'` `'hdr_analyzer_mvp/Cargo.toml'` `'dovi84_composer/Cargo.toml'` `'.cargo/config.toml'` `'rust-toolchain.toml'` `'hdr_analyzer_mvp/src/'` `'dovi84_composer/src/'` `'tools/l1_diff/'` `'scripts/ci/l1-regression-gate.sh'` `'scripts/corpus/make_highlight_pair.py'`; where `local`.
- `tool:compare_baseline`: `cargo fmt --manifest-path tools/compare_baseline/Cargo.toml -- --check && cargo clippy --manifest-path tools/compare_baseline/Cargo.toml --all-targets -- -D warnings && cargo test --manifest-path tools/compare_baseline/Cargo.toml`; paths `'tools/compare_baseline/*.rs'` `'tools/compare_baseline/*Cargo.toml'` `'tools/compare_baseline/*Cargo.lock'`; where `local`.
- `tool:display_sim`: `scripts/build-libplacebo.sh >/dev/null && cargo fmt --manifest-path tools/display_sim/Cargo.toml -- --check && cargo clippy --locked --manifest-path tools/display_sim/Cargo.toml --all-targets -- -D warnings && cargo test --locked --manifest-path tools/display_sim/Cargo.toml`; paths `'tools/display_sim/*.rs'` `'tools/display_sim/*.c'` `'tools/display_sim/*Cargo.toml'` `'tools/display_sim/*Cargo.lock'` `'scripts/build-libplacebo.sh'`; where `local`.
- `tool:fit_hlg_composer`: `cargo fmt --manifest-path tools/fit_hlg_composer/Cargo.toml -- --check && cargo clippy --manifest-path tools/fit_hlg_composer/Cargo.toml --all-targets -- -D warnings && cargo test --manifest-path tools/fit_hlg_composer/Cargo.toml`; paths `'tools/fit_hlg_composer/*.rs'` `'tools/fit_hlg_composer/*Cargo.toml'` `'tools/fit_hlg_composer/*Cargo.lock'`; where `local`.
- `tool:l1_diff`: `cargo fmt --manifest-path tools/l1_diff/Cargo.toml -- --check && cargo clippy --manifest-path tools/l1_diff/Cargo.toml --all-targets -- -D warnings && cargo test --manifest-path tools/l1_diff/Cargo.toml`; paths `'tools/l1_diff/*.rs'` `'tools/l1_diff/*Cargo.toml'` `'tools/l1_diff/*Cargo.lock'`; where `local`.
- `tool:rpu_builder_check`: `cargo fmt --manifest-path tools/rpu_builder_check/Cargo.toml -- --check && cargo clippy --manifest-path tools/rpu_builder_check/Cargo.toml --all-targets -- -D warnings && cargo test --manifest-path tools/rpu_builder_check/Cargo.toml`; paths `'tools/rpu_builder_check/*.rs'` `'tools/rpu_builder_check/*Cargo.toml'` `'tools/rpu_builder_check/*Cargo.lock'` `'dovi_rpu_builder/'`; where `local`.
- `tool:modal_gpu`: `python3 -m unittest discover -s tools/modal_gpu/tests -p '*_tests.py'`; paths `'tools/modal_gpu/'` `'scripts/gpu-parity.sh'`; where `local`.
- `gemini-harness`: `.claude/workflows/tests/pre-pr-gemini-test.sh`; paths `'.claude/workflows/pre-pr-gemini.*'` `'.claude/workflows/tests/'` `'.agents/agents/pre-pr-reviewer.md'`; where `probe:setsid or ci`.
- `pre-pr-record`: `.claude/skills/pre-pr-review/tests/clear-record-test.sh`; paths `'.claude/skills/pre-pr-review/clear-record.sh'` `'.claude/skills/pre-pr-review/tests/'`; where `local`.
- `reviewer-yield`: `.claude/skills/pre-pr-review/tests/reviewer-yield-test.sh`; paths `'.claude/skills/pre-pr-review/reviewer-yield.sh'` `'.claude/skills/pre-pr-review/tests/'`; where `local`.
- `rust-check-hook`: `.claude/hooks/tests/rust-check-hold-test.sh && python3 .codex/hooks/test_rust_feedback.py`; paths `'.claude/hooks/' '.codex/hooks/' '.codex/hooks.json'`; where `local`.
- `panel-trigger`: `.claude/workflows/tests/pre-pr-panel-trigger-test.sh`; paths `'.claude/workflows/pre-pr-panel.js'` `'.claude/workflows/tests/pre-pr-panel-trigger-test.sh'`; where `local`.

## Tier 2 paths

```
Cargo.toml
Cargo.lock
hdr_analyzer_mvp/Cargo.toml
dovi84_composer/Cargo.toml
.cargo/config.toml
rust-toolchain.toml
hdr_analyzer_mvp/src/**
dovi84_composer/src/**
tools/l1_diff/**
tools/display_sim/**
scripts/build-libplacebo.sh
scripts/ci/l1-regression-gate.sh
scripts/corpus/make_highlight_pair.py
scripts/cuda-parity.sh
scripts/gpu-parity.sh
tools/modal_gpu/parity.py
hdr_analyzer_mvp/tests/cuda_parity.rs
mkvdovi/src/metadata.rs
mkvdovi/src/metadata/**
mkvdovi/src/pipeline.rs
mkvdovi/src/pipeline/**
mkvdovi/src/external.rs
mkvdovi/src/external/**
mkvdovi/src/resume.rs
mkvdovi/src/resume/**
mkvdovi/src/inject.rs
mkvdovi/src/inject/**
mkvdovi/src/look/**
dovi_rpu_builder/src/**
```

The build inputs can change measured output without a code change. The analyzer, the composer, `l1_diff` and
the two gate scripts decide the L1 output, CPU/CUDA bit identity and how L1 is scored; the L1 gate paints
its highlight case with `scripts/corpus/make_highlight_pair.py`, so a change there moves its references. The mkvdovi modules
hold the cross-binary contracts (L1 sidecar, `--help` probes, `+cuda` probe) and the `resume_settings`
fingerprint. The `look/` modules set the per-shot trims for conversions and playback manifests.
`inject` (the in-process RPU injector, owner decision 2026-11-27) writes the delivered bitstream in place of `dovi_tool inject-rpu`; `dovi_rpu_builder` defines mkvdovi's `extra.json` (which resume compares) and the RPUs the NuvioTV
fork delivers. `tools/display_sim` reads the analyzer's PQ histogram dump (`pq_hist_dump`) and reports through
the libplacebo that `scripts/build-libplacebo.sh` pins. The set is the `highRisk` set of
`.claude/workflows/pre-pr-panel.js`; `l1_sidecar` and `pq_hist_dump` are inside `hdr_analyzer_mvp/src/**`.

## Routing

| Built by | Tier 1 (default) | Tier 2 (high risk) |
|---|---|---|
| claude | codex | codex |
| gemini | codex | codex + claude |
| codex | claude | claude |
| human | codex | codex + claude |

## Testing rules

- A skipped test is not a passing test. Many tests print `Skipping` and return when a tool, a sibling
  analyzer or media is missing; a run counts only when `scripts/ci/check-test-skips.sh` passes on its log.
  `scripts/ci/test-gate.sh` and CI apply that check.
- A bug fix starts with a test that fails on the parent commit and passes after the fix. The PR body says so.
- Never delete, skip or loosen an existing test to make a change pass.
- Mock only at external boundaries: tools on `PATH` (a PATH sandbox, as in `mkvdovi/tests/pq_input_contract.rs`;
  the fake-tool shims in `mkvdovi/src/pipeline/tests.rs`), the filesystem and the clock. Do not fake a Dolby
  Vision or HEVC input; build a small fixture with `ffmpeg`/`dovi_tool`, or mark the test env-gated.
- Test both sides of every decision, and take expected values from an independent source, never from the
  function under test.
- Analyzer numerics (`analysis/`, `kernels.cu`) are guarded by `scripts/cuda-parity.sh` and the L1
  regression gate. A change that moves L1 on purpose commits the references refreshed by
  `scripts/ci/l1-regression-gate.sh --update` in the same PR, and the PR body says why L1 moved.
- CI has no GPU. The CUDA path is only tested by `scripts/gpu-parity.sh`, which runs
  `scripts/cuda-parity.sh` on a local NVIDIA GPU or on Modal (about 15 minutes and an estimated $0.26 a
  run, on the owner's account). Run it to settle a finding that only it can settle; without probe `gpu`
  that finding is NEEDS-HUMAN.
- Full rules: `docs/TESTING.md`; skips per test: CLAUDE.md "Testing quirks".

## Size limits

- `rust`: files '*.rs'; exclude 'build.rs' '*/build.rs'; file 800; function 150 by `clippy::too_many_lines`; item E13.
- `claude-md`: files 'CLAUDE.md'; file 24000 bytes; item E18.
- `agents-md`: files 'AGENTS.md'; file 8000 bytes; item E18.
- `roadmap`: files 'ROADMAP.md'; file 68000 bytes; item E18.

## Probes

- `gpu: nvidia-smi -L || /usr/lib/wsl/lib/nvidia-smi -L || { uvx modal token info >/dev/null 2>&1 && echo "Modal token ok"; }`
  passes when this host can run `scripts/gpu-parity.sh`: a visible NVIDIA GPU, or uv and a working Modal
  token (the Oracle ARM host, the main development host since 2026-12-19). It starts no paid work.
- `corpus: test -d ~/mkvdovi-work/corpus/dev` passes when the local development corpus is present.
- `setsid: command -v setsid && test -d /proc/self` passes where `setsid` and `/proc` exist (Linux).
  macOS has neither, so the Gemini pass script (`pre-pr-gemini.sh`, which finds its processes through
  `/proc`) cannot run there.

## Tags

- `gpu`: needs probe `gpu`
- `corpus`: needs probe `corpus`

## Readiness rules

- A change to any `cuda-parity` path under `## Gates` (the analysis and decode path, `dovi84_composer/src/`,
  `scripts/cuda-parity.sh`, its Modal runner, `hdr_analyzer_mvp/tests/cuda_parity.rs` and the build inputs)
  needs `scripts/gpu-parity.sh` (probe `gpu`).
- A step whose gate is scored on real content needs the development corpus (probe `corpus`).

## Material

- `~/mkvdovi-work/corpus/dev`: the 45 development cuts (`input.mkv`, `manifest.json`, `truth/`,
  `baseline/`). The holdout cuts under `~/mkvdovi-work/corpus/qual/holdout` are never analyzed during
  development.
- `~/mkvdovi-work/rpu-baseline/`: RPU baselines for `scripts/rpu-baseline.sh compare`.

## Branching

- Types: `feat/`, `fix/`, `docs/`, `chore/`, `test/`, `refactor/` (check `gh pr list -R tinof/hdr-analyze
  --state merged --limit 10`). Older fix branches use `fix-…`; CI also runs on pushes to `fix-*`, but every
  PR to `main` gets CI either way.
- Sharing rule: two steps may share a branch when they are in the same crate, need the same gates and change
  no L1.
- Exceptions: a step that moves L1 always has its own branch. A module-size split (E13) is a pure move in its
  own commit and needs no other branch open in the files it moves.

## Release

- Release doc: `docs/RELEASING.md`; classify `Release: minor | patch | none` by its **Versions** table, and
  check its **When to release** triggers.
- Changelog heading for unreleased work: `## [Unreleased]` in `CHANGELOG.md`.
- The **Release plan** table in `ROADMAP.md` names which steps ship in which release.

## Unattended

none

## Codex notes

- Codex's sandbox has no GPU and no access to `~/mkvdovi-work`; CUDA parity and corpus checks are decided by
  the session's probes.
- Media file names stay local; titles may be named. Holdout cuts are never analyzed during development
  (`docs/PROVENANCE.md`).

## Reminders

none

## Notes

**Hard steps** (`/ship:roadmap-next` step 9.1, and the Fable reviewer of the pre-PR panel). Besides the
general criteria (a design decision with a real trade-off, a change that must stay consistent across two or
more components, an unknown root cause, about 300 changed logic lines or more), a step is hard in this
repository when it holds:
- numeric work mirrored on CPU and CUDA: `hdr_analyzer_mvp/src/analysis/` with `kernels.cu`, or
  `dovi84_composer/src/`. The f32 operation order must match on both sides, and `scripts/cuda-parity.sh`
  proves it;
- two or more sides of a cross-binary contract (`CLAUDE.md` "Cross-binary contracts", and the PQ histogram
  dump of `docs/FORMAT_COMPATIBILITY.md`): the analyzer side (`l1_sidecar`, `cli`, `au_table`,
  `pq_hist_dump`), the mkvdovi side that reads it (`metadata`, `external`, `pipeline/measure`,
  `pipeline/manifest`), `tools/l1_diff`, and `tools/display_sim`.
`.claude/workflows/pre-pr-panel.js` reads these two from the paths (`numeric`, `contractSides`); change both
together. A builder agent (`opus-professor`, `fable-builder`) works under a hold file,
`<git dir>/claude-builder.<run>.hold`, which `.claude/hooks/rust-check.sh` honors.

`/ship:roadmap-batch` (contract 1.2, owner decisions 2026-11-15). `self-review` is left out on purpose, so
a batch runs in routed mode: Claude builds, and each PR gets `/ship:land`'s review by the routing row before it
merges (the plugin's review stand-in while Codex is disabled). Batch builds only steps tagged `[batch]` in `ROADMAP.md`. It does
not read the Release plan or the E13 sequencing rule, so a step that either one holds back stays untagged.
`## Unattended` is `none`: the repository deploys no service, and the pure moves E13.18 and E13.19 keep the
normal review, because the line-exact move proof lives outside the repository (`/pre-pr-review`, "Pure move").

`## Routing` is the plugin's default table without Gemini (owner decision 2026-10-24). Gemini (agy) had one
confirmed finding, a docs P1 on PR #70, in about 25 review runs, and the Gemini 4 models did not change that:
on the 14 cases of `.claude/review-eval/cases.json` (24 known defects, 2026-11-14) Hydrogen high reported 1
as P0/P1 and 2 as minor notes, Argon medium none, Argon high 2 minor in 10 cases, Carbon medium (diff only)
2 minor in 10 cases, and Hydrogen xhigh 2 P0/P1 and 1 minor in 12 cases. Gemini
stays parked; the owner decides when a new result justifies the default rows. While Codex is disabled, the
plugin reads every `codex` cell as its review stand-in (`review-rules.md`, "Review stand-in"), which
the plugin picks by repository visibility (owner decision 2026-12-11). On 10 of the 14 cases the
public-repository stand-in caught 6 of the 20 known defects (2026-11-26); its pr43 catch did not
repeat in two later runs. While Codex is
disabled, Tier 2 of a Claude-built change has one family left, the stand-in, and runs as one pass recorded
as Tier 1 (`review-rules.md`, worked table); `review-surfaces` has no effect. When Codex is enabled again,
Tier 2 of a Claude-built change has one family, Codex, on both surfaces (below): the round stays Tier 2 as
`tier2Mode: single-family`, and both surfaces must complete. A diff that touches
this file is reviewed under the base's routing and surfaces, and still shows the owner its diff before
the merge. The standalone
`/pre-pr-review` Gemini pass is not part of `/ship:land` and runs only with `--gemini`; the `gemini-harness` entry stays
in `## Gates`, which `/ship:land` still runs when its paths change.

`review-surfaces: exec github` (contract 1.1, ship plugin 1.3.0; in effect only while Codex is enabled): the `codex` reviewer is the local cold
`codex exec` pass and Codex's GitHub review (`chatgpt-codex-connector[bot]`, connected for this repo at
chatgpt.com/settings/code-review on 2026-10-24). Automatic review did not fire on #70 or #71, so `/ship:land`
waits a minute and then posts one `@codex review` per reviewed head. The GitHub review is not cold: it
reads the PR text and `AGENTS.md`. It needs a check suite on the head for its push time; the CI
`changes` job gives every PR one. A fix diff (step 9) is re-reviewed on exec only.

`## Gates` and `## Tier 2 paths` copy the path rules of `.claude/workflows/pre-pr-panel.js` (the gate set
near the top, `highRisk` below it). Keep the two in sync: a path added on one side goes to the other in the
same PR. `/pre-pr-review` standalone still computes its gates from the workflow; `/ship:land` reads them here.

The `## Code Review Rules` section of `AGENTS.md` is the one source of repo review rules for Codex: its
GitHub review reads it natively, and the `/pre-pr-review` Codex pass takes it from the base. The `contracts`
lens in `.claude/workflows/pre-pr-panel.js` covers the same contracts for the Claude panel and stays as it
is. The review eval that was to decide whether `/ship:land`'s exec prompt also carries these rules
(`.claude/review-eval/cases.json`) was stopped at 13 of 56 runs on 2026-10-25 to save Codex quota, so
the exec prompt stays without them (`--no-rules`); the status and how to resume are in
`~/mkvdovi-work/review-eval/2026-10-24/STATUS.md`. When a rule changes, check the lens in the same PR.

`gate` runs on every PR that is not docs-only (`gate-skip`). The workflow ran fmt, clippy and the tests only
when a workspace Rust or Cargo path changed, so a PR that touches only scripts or `.claude/` now runs the
full cargo gate too. `scripts/ci/test-gate.sh` is the `test` block of `/pre-pr-review` step 5 with the skip
check of `scripts/ci/check-test-skips.sh`.

`cuda-parity` is not in CI (no GPU runner). It runs from any host with probe `gpu`: a local NVIDIA GPU, or
Modal (E19.6, owner 2026-12-19). Exit 2 means it could not run: it stays pending, the PR gets
`review:needs-human`, and the owner decides. `clippy-cuda`, `l1-regression`, `tool:l1_diff`,
`tool:display_sim` and `gemini-harness` also run in CI; they run locally so that a failure stops `/ship:land` before the push. `gemini-harness` is `probe:setsid or ci`: on macOS, which has no `setsid`, `/ship:land` leaves it to CI. In CI the
Rust jobs skip on a PR that changes only `gate-skip` paths, and `gemini-harness` runs only when its paths change.
`pre-pr-record` (the test of `/pre-pr-review`'s record cleanup), `reviewer-yield` (the test of its
reviewer-yield observer), `rust-check-hook` (the Stop hook's builder-hold test) and `panel-trigger` (the
panel's Fable decision and gate list, through its `gatesOnly` mode under node) run only locally, not in CI.

`gate-focused` runs `scripts/ci/test-gate.sh` with a test filter: it builds the analyzer next to mkvdovi and
applies the same skip check, so a focused test that prints `Skipping` fails instead of passing silently. Do not
narrow it with `-p <crate>`: `cargo test -p mkvdovi` would not rebuild the sibling analyzer.

The roadmap item names its media and evidence paths; `test -e` each one before a step starts. Measurements
and long evidence go to `docs/ROADMAP_LOG.md`, not into the item. `push-roadmap: yes`: where the pre-commit
hooks are installed, their push stage skips the tests for a Markdown-only push.
