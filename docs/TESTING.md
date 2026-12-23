# Testing

How tests are written, reviewed and gated in this repository. The rules are written for agents and humans alike. Test commands and gates per path are in `CLAUDE.md` ("Testing quirks", "CI behavior that affects edits") and [CI.md](CI.md); the skip conditions per test are in section 6. The audit that produced this file is roadmap item E14.

## 1. Principles

1. **Coverage measures execution, not verification.** A line that ran was not necessarily checked. Use coverage (`cargo llvm-cov`, local only) to find code no test touches. Never treat it as a quality score.
2. **Every test must be able to fail.** Before you write or accept a test, name the production change that would make it fail. If you cannot name one, the test is suspect. `cargo-mutants` makes those changes for you (section 3).
3. **A skipped test is not a passing test.** Many tests here print `Skipping` and return when a tool, a sibling analyzer or media is missing. Under `cargo test` such a test passes. A test run counts only when `scripts/ci/check-test-skips.sh` passes on its log. A mutation run counts only when its baseline log passes the same check.
4. **Tests encode requirements, not accidents.** A test that pins whatever the code does now may pin a bug. When the intended behaviour is unclear, ask the owner.
5. **The author does not grade its own work.** The pre-PR panel (`.claude/workflows/pre-pr-panel.js`) reviews tests in a fresh context. A separate test author is being piloted on P13 (E14).
6. **CI is the oracle.** Local hooks can be edited. A required GitHub check cannot be bypassed from a coding session. PR CI and `release.yml` run the same tools and the same skip check (`.github/actions/setup-test-tools`).

## 2. Writing tests

- Assert on values the code under test produces. Never compare a literal with itself. Never let "does not panic" or `is_ok()` be the only assertion: when a function returns advisories or an error reason, check them.
- **Test both sides of every decision.** A function that refuses, accepts, classifies or chooses a path gets two kinds of test: one where it must trigger and one where it must not. Add the boundary cases: the tolerance edge, the empty input, the untagged field.
- Take the expected value from an independent source: a hand-written table, a spec value, an external tool such as `dovi_tool info`, or a reference implementation in the test. Never compute it with the function under test or a copy of its formula.
- Prefer a structured value over the text of a log line, when both exist.
- Mock only at external boundaries. Here those are external tools on `PATH` (a PATH sandbox, as in `mkvdovi/tests/pq_input_contract.rs`; unit tests of pipeline steps use the fake-tool shims in `mkvdovi/src/pipeline/tests.rs`), the filesystem and the clock. Do not fake a Dolby Vision or HEVC input with a mock. Build a small fixture with `ffmpeg`/`dovi_tool`, or mark the test env-gated.
- Never delete, skip or loosen an existing test to make a change pass. If a test seems wrong, say so and change it in a separate, labelled commit.
- **A bug fix starts with a failing test.** The test must fail on the parent commit and pass after the fix. State that in the PR body.
- Use property tests (`proptest`) where an invariant holds for all inputs: parsers, serialisation round trips, encode and decode. Commit `proptest-regressions/`.
- Analyzer numerics (`analysis/`, `kernels.cu`) are guarded by `scripts/gpu-parity.sh` (CPU = CUDA bit for bit, on a local GPU or on Modal) and the L1 regression gate (`scripts/ci/l1-regression-gate.sh`), plus synthetic ground truth. A spec-blind test author has nothing to assert there.

## 3. Mutation testing

`cargo-mutants` changes the code one mutation at a time (flip a condition, return a default, delete a statement) and runs the tests. A mutant that no test catches is a **survivor**. Read the survivors, not the score.

```bash
cargo install --locked cargo-mutants
# Before any run: the suite passes with every skip accounted for on this host. pipefail makes
# a failing cargo test fail the line; without it the pipeline returns tee's status.
set -o pipefail
cargo test --workspace -- --nocapture --skip cuda_output_matches_cpu --skip nvdec_cpu_analysis_matches_software_decode 2>&1 | tee baseline.log \
  && scripts/ci/check-test-skips.sh baseline.log 'built without HDR10_PLUS|does not accept dhdr10-info'
# One module; mkvdovi and dovi84_composer need --test-workspace=true, so that the analyzer
# binary is built next to the mkvdovi tests in the mutant copy and mkvdovi's tests run.
mkdir -p <dir>/verify
cargo mutants -f 'mkvdovi/src/verify.rs' --test-workspace=true -j 3 --timeout 600 \
  -o <dir>/verify -- -- --nocapture --skip cuda_output_matches_cpu --skip nvdec_cpu_analysis_matches_software_decode
# Changes on a branch only (--nocapture, so the mutant logs show skips):
mkdir -p <dir>/in-diff
cargo mutants --in-diff <(git diff origin/main...HEAD) --test-workspace=true -j 3 --timeout 600 \
  -o <dir>/in-diff -- -- --nocapture --skip cuda_output_matches_cpu --skip nvdec_cpu_analysis_matches_software_decode
```

- Run modules one after another. One run at `-j 3` with `CARGO_BUILD_JOBS=4` fits a 16-core, 10 GB host.
- The run's baseline ignores `--test-workspace`: it builds and tests only the mutated package, so for mkvdovi its log shows the "not built next to mkvdovi" skips. The mutants run the whole workspace. Check a few mutant logs (`<output dir>/mutants.out/log/*.log`, e.g. `<dir>/verify/mutants.out/log/*.log`) with `check-test-skips.sh` instead. A skip there means the run is invalid, and every survivor it reports is suspect.
- Pass `--timeout 600`. The automatic timeout comes from that short package-only baseline (20 s). A workspace run takes 20–30 s per mutant, so survivors show up as timeouts. On `verify.rs`, 20 of 26 "timeouts" were survivors.
- Cost on the WSL CUDA host: about 10 s of wall time per mutant at `-j 3` (`verify.rs`: 119 mutants in 15 min).

### Triage: every survivor goes into exactly one bucket

| Bucket | Meaning | Action |
|---|---|---|
| Missing test | Real behaviour that no test checks | Write a targeted test. Re-run the mutant and confirm it is caught. |
| Equivalent | The change cannot alter behaviour | Record it and move on. |
| Actual bug | The mutated code is more correct, or the survivor exposes wrong logic | Stop. Report to the owner before you write any test. |
| Dead code | Unreachable or unused | Propose removal. |
| Characterization | The test pins current behaviour on purpose (for example the E13 safety-net tests) | Keep it until the refactor that needs it is done. Then turn it into a requirement test or delete it. |

Several survivors in one function are a strong sign of a bug. One operator survivor in a utility function is usually low priority. Stop after three rounds of mutation-driven test writing per module. Hand the remaining survivors to the owner.

## 4. Test-smell review

A reviewer that did not write the tests looks for:

- assertions that would pass if the implementation were deleted, or that only check "no panic";
- expected values computed by the code under test;
- decisions tested on one side only;
- tests that skip on a host where they should run;
- tolerances too loose to catch a plausible bug;
- duplicate tests that pin the same fact;
- text assertions where a structured value exists.

## 5. Definition of done

- [ ] The tests pass, and the log passes `check-test-skips.sh` (with `pipefail` when the log goes through `tee`). State the command and its result.
- [ ] Every new or changed test has a named production change that makes it fail.
- [ ] Every new decision is tested on both sides.
- [ ] A bug fix has a test that fails on the parent commit.
- [ ] No test was deleted, skipped or loosened without the owner's approval.
- [ ] For changed logic in mkvdovi, verifier or dovi84_composer: a `cargo mutants --in-diff` run, with every survivor triaged.

Deferred: a PreToolUse hook that blocks test edits during implementation. It matters only if test authoring moves to a separate session; revisit after the P13 pilot (E14).

## 6. Environment-dependent tests

These tests print `Skipping` and return when their tools or media are missing. Do not assume all workspace tests are hermetic on a clean machine. CI installs the tools (`.github/actions/setup-test-tools`) and fails on any skip outside the allow-list of `scripts/ci/check-test-skips.sh`.

- `mkvdovi` integration tests skip when `dovi_tool` is not in `PATH`, and when the sample media file is absent (`../tests/hdr-media/...mkv`).
- `mkvdovi/tests/hlg_profile84.rs` skips unless ffmpeg (with libx265), ffprobe, mkvmerge and dovi_tool are available, plus (except the colour-refusal tests) an `hdr_analyzer_mvp` built next to mkvdovi whose `--help` no longer lists the removed `--hlg-peak-nits` and contains every `Composer::luminance_mapping()` name.
- `pipeline::tests::hdr10plus_with_no_dynamic_metadata_leaves_the_hybrid_for_hdr10_analysis` skips without hdr10plus_tool; it runs the real tool on a stream with no HDR10+ metadata.
- `mkvdovi/tests/hdr10plus_hybrid.rs` skips without ffmpeg with libx265, ffprobe, mkvmerge, dovi_tool, hdr10plus_tool or a sibling analyzer. A sibling analyzer that writes a pre-v6 sidecar fails it, so build the analyzer first (`scripts/ci/test-gate.sh` does; `cargo test -p mkvdovi` does not). MediaInfo classifying its clip as anything but HDR10+ is a failure, not a skip.
- `mkvdovi/tests/hdr10plus_coverage.rs` (P9.4 HDR10+ payload coverage) skips on the same tools and sibling analyzer as `hdr10plus_hybrid.rs`. `pipeline::tests::unextracted_hdr10plus_coverage_refuses_an_explicit_hybrid` skips without hdr10plus_tool.
- The P5.1 `--skip-reorder` fallback tests in `mkvdovi/src/pipeline/tests.rs` that run the real tool (`seal_hdr10plus_stream`) skip without hdr10plus_tool or ffmpeg with libx265.
- `mkvdovi/tests/source_rpu_abort.rs` skips without ffmpeg with libx265, ffprobe, mkvmerge or `which`; it shims `dovi_tool` and `mediainfo` on a sandboxed `PATH`.
- `mkvdovi/tests/open_gop_start.rs` skips on the same tools, without a sibling analyzer, or when that analyzer writes a pre-v5 sidecar.
- The clip tests of `mkvdovi/src/pipeline/timing/tests.rs` (`clips`) skip without ffmpeg with libx265, ffprobe or mkvmerge.
- `mkvdovi/tests/mux_timing.rs` (E7.3 video timestamps) skips without ffmpeg with libx265, ffprobe, mkvmerge, mkvextract, mediainfo or dovi_tool, or without a current `hdr_analyzer_mvp` built next to mkvdovi.
- `mkvdovi/tests/rpu_count.rs` (E7.2 output RPU count) skips without ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool, or without a current `hdr_analyzer_mvp` built next to mkvdovi. Its failing cases put a `dovi_tool` shim ahead of the real one on `PATH` (unix only).
- The in-process RPU injection (E20.1): `mkvdovi/src/inject/tests/equivalence.rs` compares it with `dovi_tool inject-rpu` on x265 streams and skips without ffmpeg with libx265, mkvmerge, dovi_tool or hdr10plus_tool. The other tests in `inject/tests.rs` need no media tool (the pipe tests run `sh`): they read the committed clip, `RPU.bin` and dovi_tool's injection of it in `mkvdovi/tests/fixtures/inject/` (regenerated only by its `make_fixtures.sh`). `pipeline/tests/injection.rs` uses the fake-tool shims and skips like the other shim tests. `real_stream_matches_reference` is `#[ignore]`d: it compares a real stream (`MKVDOVI_INJECT_SOURCE`, a `.hevc` or a container read through ffmpeg) with dovi_tool's `BL_RPU.hevc` (`MKVDOVI_INJECT_REFERENCE`) for one `RPU.bin` (`MKVDOVI_INJECT_RPU`): `cargo test --release -p mkvdovi --bin mkvdovi real_stream_matches_reference -- --ignored --nocapture`.
- `mkvdovi/tests/inject_equivalence.rs` (E20.1 both `--dovi-inject` modes end to end) skips on the same tools and sibling analyzer as `rpu_count.rs`, and its HDR10+ case also without hdr10plus_tool.
- `mkvdovi/tests/peak_estimator.rs` (WS1.7 `--peak-estimator` measures and re-analyzes) skips on the same tools and sibling analyzer as `rpu_count.rs`.
- `mkvdovi/tests/measure_flags.rs` (E19.1 and E19.2 `--require-gpu`, `--require-measurements`, `--measure-only`) skips without ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool, or without an `hdr_analyzer_mvp` built next to mkvdovi that names `au-table-v1`. It needs no GPU. The three tests that use a stand-in analyzer are unix only.
- `mkvdovi/tests/mdfix_source_l6.rs` (P12.1 `--mdfix` mastering display from the source L6) skips on the same tools and sibling analyzer as `rpu_count.rs`. One test runs `--mdfix` with the installed MediaInfo. The other, unix only, uses a `mediainfo` shim that drops the mastering-display fields: MediaInfo 26.12 fills them from the RPU, 26.01 does not. Both expect the same L6 and source range.
- `mkvdovi/tests/look.rs` (WS4.3 `--look`) skips on the same tools and sibling analyzer as `rpu_count.rs`. `pipeline::tests::hdr10plus_with_no_dynamic_metadata_keeps_the_looks_need_for_light_levels` skips without hdr10plus_tool.
- `mkvdovi/tests/look_advisor.rs` (WS4.4 look advisor script) skips on the same tools and sibling analyzer as `rpu_count.rs`; it is unix only. It needs python3 and an ffmpeg with the zscale, tonemap, drawtext and tile filters, and fails without them. Its `claude` is a `PATH` shim, so no test makes a paid call. `mkvdovi/tests/look.rs` and `mkvdovi/tests/playback_manifest.rs` check that a missing or invalid look file stops the run before any work.
- `mkvdovi/tests/look_advisor_numbers.rs` (WS4.30 measured levels and studio trims in the advisor's prompt) skips and fails on the same conditions as `look_advisor.rs`, and is unix only too.
  It reads the trims of its own graded clips with the real `dovi_tool`; the failure cases put a `dovi_tool` shim on `PATH`. Its `claude` is the shim of `look_advisor.rs`.
- `mkvdovi/tests/look_convert.rs` (WS4.10 `convert-with-look.py`) skips and fails on the same conditions as `look_advisor.rs`, and is unix only too. It runs the real mkvdovi and advisor.
  Its `claude` is the same `PATH` shim, from `mkvdovi/tests/support/advisor.rs`. The terminal question is tested on a pseudo-terminal.
- `mkvdovi/tests/p8_record.rs` (P6.3 Profile 8 record check) skips on the same tools and sibling analyzer as `rpu_count.rs`.
- `mkvdovi/tests/playback_manifest_dv.rs` (WS4.9 manifests of Dolby Vision files) skips without ffmpeg with libx265, ffprobe, mkvmerge, mediainfo or dovi_tool, or without an `hdr_analyzer_mvp` built next to mkvdovi that names `au-table-v1`, as `playback_manifest.rs` does.
- `mkvdovi/tests/manifest_light.rs` (WS4.27 `manifest --light`) skips as `playback_manifest_dv.rs` does. One of its tests is unix only. `light_live.rs` (WS4.28, `--live-dir` for Dolby Vision films) skips the same way. Both make their films with `tests/support/graded.rs`.
- The clip-based unit tests in `mkvdovi/src/metadata/tests.rs` (format detection, static metadata; `missing_clip_tools`) skip without ffmpeg with libx265 or, per test, mediainfo/ffprobe, mkvmerge and dovi_tool (Profile 8.1). `hdr10plus_clip_is_hdr10plus` also skips when libx265 writes no HDR10+ SEI (a build without HDR10_PLUS, for example Ubuntu's). `corpus_cuts_are_classified_like_their_manifests` runs only with `MKVDOVI_CORPUS_DIR` set.
- `hdr_analyzer_mvp/tests/real_content_consistency.rs` skips without its media, and its reference-bias check without `HDR_ANALYZE_REFERENCE_CSV`/`HDR_ANALYZE_SHOTLIST`.
- `hdr_analyzer_mvp/tests/cuda_parity.rs` skips without `HDR_ANALYZE_CUDA_PARITY_REQUIRED` and the clips that `scripts/cuda-parity.sh` generates. The script compares CPU and CUDA `.bin` bytes, the sidecar crop/scenes/frames and the `--dump-pq-hist` bytes, and asserts `gpu: true`. Every run of an MKV clip also checks its `--live-log` against its own sidecar and AU table (`tests/support/live_log.rs`, shared with `live_run.rs`). The CUDA side runs with `--require-gpu`, and a 64x64 HEVC stream, too small for NVDEC, must be refused under it. The HLG clip runs once per composer in `HDR_ANALYZE_CUDA_PARITY_HLG_COMPOSERS` (the script sets `preset,bt2100`; unset = all), each asserting its `luminance_mapping`, and the PQ clip also runs with `--hlg-composer bt2100`, which must not change its `.bin`. Before the clips the script runs the in-crate GPU test `analysis::gpu::tests::reduced_set_on_the_gpu_matches_the_cpu_on_odd_crops` (`--peak-estimator st2094-10` on odd crops, which crop detection never yields), then `analysis::gpu::tests::every_chroma_pair_gets_the_same_hue_bin_on_the_gpu_and_the_cpu` (every 10-bit chroma pair), and fails unless each passed exactly once. `nvdec_cpu_analysis_matches_software_decode` in the same file (ROADMAP E12.2) also needs `HDR_ANALYZE_CUDA_PARITY_LETTERBOX` and an NVDEC host, and skips without the clips: it compares `--hwaccel cuda` with CPU analysis against `--hwaccel none` (byte-identical `.bin` and sidecar, every frame repacked from NVDEC). The script runs it on the `+cuda` build (median3 only) and in a second pass on a build without `cuda` (every case). `scripts/ci/test-gate.sh`, CI and release skip both tests by name. For old-vs-new build comparisons the manual check in `docs/CUDA_PIPELINE.md` still applies.
- `hdr_analyzer_mvp/tests/highlight_pair.rs` (WS8.1 generator `scripts/corpus/make_highlight_pair.py`) needs python3 and fails without it. `highlight_pair_carries_grain_and_matches_the_standard` skips without ffmpeg with FFV1; `generator_refuses_short_inputs_and_negative_offsets` needs python3 only.
- `hdr_analyzer_mvp/tests/live_run.rs` (P15.7 `--live-log`, `--read-url`) skips without ffmpeg with libx265 or mkvmerge; its write-failure test exists on Linux only (`/dev/full`). Its server is `tests/support/range_server.rs`, which `src/media_source_tests.rs` includes too.
- `mkvdovi/tests/live_manifest.rs` and `manifest_address.rs` (P15.8 `--live-dir`, `--read-url`) skip as `playback_manifest.rs` does. Their server is `tests/support/film_server.rs`, which `src/metadata/address_tests.rs` includes too; that unit test skips without ffmpeg or ffprobe.
- `hdr_analyzer_mvp/tests/pq_hist_dump.rs` (WS7.1 `--dump-pq-hist`) skips without ffmpeg with FFV1; `pq_hist_an_open_gop_cut_records_its_leading_pictures` also skips without libx265 or mkvmerge.
- `hdr_analyzer_mvp/tests/light.rs` (WS4.26 `--light`) skips without ffmpeg with libx265, mkvmerge or dovi_tool. The unit tests of `hdr_analyzer_mvp/src/light/order.rs` and `decode.rs` skip without ffmpeg with libx265 or mkvmerge. One test in `decode.rs` checks the memory of its own process and exists on Linux only. The accuracy on real films is scored outside the repository, on 12 development cuts and one whole film against a full decode.
- `tools/display_sim` (outside the workspace) never skips: its build fails without libplacebo 7.387.0, which `scripts/build-libplacebo.sh` builds. Its gate (`tool:display_sim`) runs that script first. The expected values of its curve tests come from libplacebo's `src/tone_mapping.c` compiled on its own (the C harness in `~/mkvdovi-work/ws7-1-2026-11-18/oracle/`), its gate tests from the numbers printed in `docs/ROADMAP_LOG.md` "WS7 (Open)". Its `proxy-v1` trim preview tests (`src/preview/proxy_tests.rs`, `tests/preview/trims.rs`) use values derived by hand from the formula in `docs/DISPLAY_PREVIEW_PLAN.md`. Its `display_preview` tests (`tools/display_sim/tests/preview/`) need the `ffmpeg` CLI with libx265 and `ffprobe` and fail without them: each test encodes a lossless 10-bit clip with B-frames and builds its playback manifests in Rust from `ffprobe`'s packet list, with no mkvdovi or corpus.
- Tests and CLI integration use `assert_cmd` + `predicates`.

## 7. Regression baselines and the real-content corpus

- **L1 regression gate** (CI job `l1-regression`): `scripts/ci/l1-regression-gate.sh` scores the analyzer on four synthetic cases from `tools/l1_diff/corpus/make_corpus.py` (`--case`): the six-shot clip as PQ and as HLG, an aspect-ratio change (2.39:1 then 1.85:1 letterbox) and grainy highlights painted by `scripts/corpus/make_highlight_pair.py`. It scores them against the committed `*.reference.csv` / `*.scenes.txt` with `l1_diff --max-*` limits. A change that moves L1 on purpose needs `--update` and the reference diff in the PR.
- `scripts/rpu-baseline.sh capture|compare` does the equivalent for the final RPU of real media. Baselines live outside the repo, for example `~/mkvdovi-work/rpu-baseline/<version>/`.
- **Real-content corpus** (local only, never in the repository): 45 development cuts under `~/mkvdovi-work/corpus/dev` (HDR10, HDR10+, HLG, Profile 7 MEL / 8.1 with retail L1, synthetic grain and highlight pairs) and 29 unanalyzed holdout cuts under `~/mkvdovi-work/corpus/qual/holdout`. Each development cut has `input.mkv`, `manifest.json`, `truth/` (retail L1, RPU, HDR10+ JSON, shot list; `truth/rejected/` holds metadata found not to describe the picture) and an accepted `baseline/`. The scoring script, its docs and all results belong on the local-only branch `feat/dev-corpus` (`docs/VALIDATION.md` §10 there). The corpus build, that branch and its pre-push guard were lost with the old development host. ROADMAP E19.9 and E19.10 rebuild them. Until then nothing refuses a push of the branch or of the script's name, so do not name the script in files on `main`. Media files and their file names stay local; titles may be named. Dolby tool output only scores, never tunes; holdout cuts are not analyzed during development ([PROVENANCE.md](PROVENANCE.md)). Inventory and findings: [ROADMAP_LOG.md](ROADMAP_LOG.md) (2026-10-05).
